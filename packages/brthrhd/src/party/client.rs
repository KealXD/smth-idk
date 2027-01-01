//! The connection to the party server. Everything the launcher shows is in [`View`], and what happens comes as [`Event`]s.

use super::activity::{Games, Happened};
use super::types::{Badge, Invite, Party, Person, Playing};
use super::view::{Event, Leaving, Notice, Packet, Status, View};
use super::{mojang, tunnel, upnp};
use crate::cosmetics::{Selection, Wardrobe, is_custom_cape};
use crate::settings::{Settings, WorldAccess};
use futures_util::{SinkExt, StreamExt};
use oneclient_auth::{AccountKind, AuthService, MinecraftAccount};
use parking_lot::Mutex;
use reqwest::Method;
use reqwest_websocket::{Message, Upgrade, WebSocket};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, broadcast, watch};
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

const TIMEOUT: Duration = Duration::from_secs(20);
/// Capes can have several megabytes
const IMAGE_TIMEOUT: Duration = Duration::from_secs(120);
const PING: Duration = Duration::from_secs(30);
/// A pass for the game is good for 48 hours
const NEW_TICKET: Duration = Duration::from_secs(12 * 3600);
/// What others wear is asked for again after this
const FRESH: Duration = Duration::from_secs(60);
/// The server's word for a sign-in that ran out
const EXPIRED: u16 = 4001;

/// Why something didn't work, in the server's own words where it has some
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

impl Refusal {
    fn new(message: impl Into<String>) -> Self {
        Self { code: String::new(), message: message.into() }
    }
}

pub type Done<T = ()> = Result<T, Refusal>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Session {
    base: String,
    token: String,
}

#[derive(Default)]
struct Inner {
    settings: Settings,
    /// The Microsoft account's, and whose it is
    certificate: Option<(uuid::Uuid, mojang::Certificate)>,
    games: Games,
    /// The world that's open for others: its instance's name and port
    world: Option<(String, u16)>,
    /// The router's port for it
    outside: Option<u16>,
    mapping: Option<CancellationToken>,
    session: Option<Session>,
    allow_offline: bool,
    leaving: Option<Leaving>,
    /// What the server knows of where we are
    told: Option<Value>,
    uploaded: HashSet<String>,
    /// Friends' worlds we listen for on this computer
    doors: HashMap<String, u16>,
    asked_for: HashMap<String, Instant>,
    badge_change: u64,
}

struct Want {
    on: bool,
    /// Counts what makes a new connection necessary
    turn: u64,
}

struct Shared {
    auth: Arc<AuthService>,
    http: reqwest::Client,
    sockets: reqwest::Client,
    wardrobe: Option<Wardrobe>,
    view: watch::Sender<View>,
    events: broadcast::Sender<Event>,
    want: watch::Sender<Want>,
    moved: Notify,
    inner: Mutex<Inner>,
}

/// Cheap to clone; all clones are the same connection
#[derive(Clone)]
pub struct Client(Arc<Shared>);

enum End {
    /// Whether trying again could help
    Failed { why: String, again: bool },
    Expired,
}

impl End {
    fn again(why: impl Into<String>) -> Self {
        Self::Failed { why: why.into(), again: true }
    }

    fn for_good(why: impl Into<String>) -> Self {
        Self::Failed { why: why.into(), again: false }
    }
}

fn encoded(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>().replace('+', "%20")
}

impl Client {
    pub fn new(auth: Arc<AuthService>, http: reqwest::Client, settings: Settings) -> Result<Self, reqwest::Error> {
        let sockets = super::socket_client()?;
        let on = settings.party.auto_connect;
        Ok(Self(Arc::new(Shared {
            auth,
            http,
            sockets,
            wardrobe: Wardrobe::open(),
            view: watch::Sender::default(),
            events: broadcast::channel(256).0,
            want: watch::Sender::new(Want { on, turn: 0 }),
            moved: Notify::new(),
            inner: Mutex::new(Inner { settings, ..Inner::default() }),
        })))
    }

    /// Keeps the connection for as long as it's wanted. Runs until the launcher ends.
    pub async fn run(self) {
        let mut want = self.0.want.subscribe();
        let mut failures = 0;
        loop {
            let on = want.borrow_and_update().on;
            if !on {
                self.sign_out(Status::Off);
                if want.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let end = tokio::select! {
                end = self.connection(&mut failures) => end,
                _ = want.changed() => {
                    failures = 0;
                    self.sign_out(Status::Connecting);
                    continue;
                }
            };
            let wait = match end {
                End::Expired => {
                    self.sign_out(Status::Connecting);
                    Duration::from_millis(500)
                }
                End::Failed { why, again } => {
                    tracing::warn!("party server: {why}");
                    self.sign_out(Status::Failed(why));
                    if again {
                        let wait = Duration::from_secs(2 << failures.min(4)).min(Duration::from_secs(30));
                        failures += 1;
                        wait
                    } else {
                        Duration::MAX
                    }
                }
            };
            tokio::select! {
                () = async { if wait == Duration::MAX { std::future::pending().await } else { sleep(wait).await } } => {}
                _ = want.changed() => {
                    failures = 0;
                }
            }
        }
    }

    #[must_use]
    pub fn view(&self) -> watch::Receiver<View> {
        self.0.view.subscribe()
    }

    /// The view as it is now
    pub fn read<T>(&self, get: impl FnOnce(&View) -> T) -> T {
        get(&self.0.view.borrow())
    }

    #[must_use]
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.0.events.subscribe()
    }

    pub fn connect(&self) {
        self.0.want.send_modify(|w| {
            w.on = true;
            w.turn += 1;
        });
    }

    pub fn disconnect(&self) {
        self.0.want.send_modify(|w| w.on = false);
    }

    /// Another account is the one to play with
    pub fn account_changed(&self) {
        self.tell(Event::GameTicket(None));
        self.0.want.send_if_modified(|w| {
            w.turn += 1;
            w.on
        });
    }

    fn tell(&self, event: impl Into<Event>) {
        // nobody listening is fine
        let _ = self.0.events.send(event.into());
    }

    fn tell_all(&self, events: Vec<Event>) {
        for event in events {
            self.tell(event);
        }
    }

    fn change<T>(&self, change: impl FnOnce(&mut View) -> T) -> T {
        let mut result = None;
        self.0.view.send_if_modified(|view| {
            let before = view.clone();
            result = Some(change(view));
            *view != before
        });
        result.expect("it was changed")
    }

    fn sign_out(&self, status: Status) {
        {
            let mut inner = self.0.inner.lock();
            inner.session = None;
            inner.told = None;
            inner.leaving = None;
        }
        self.change(|view| view.sign_out(status));
    }

    // ------------------------------------------------------------------ settings and games

    pub fn set_settings(&self, new: &Settings) {
        let old = std::mem::replace(&mut self.0.inner.lock().settings, new.clone());
        if old.party.server_url() != new.party.server_url() {
            self.0.want.send_if_modified(|w| {
                w.turn += 1;
                w.on
            });
        }
        if old.party.world_access != new.party.world_access && new.party.world_access == WorldAccess::Nobody {
            self.close_world();
        }
        if old.party.direct_worlds != new.party.direct_worlds {
            self.map_port();
        }
        if old.party != new.party {
            self.0.moved.notify_one();
        }
        let (a, b) = (&old.cosmetics, &new.cosmetics);
        if a.worn != b.worn || a.smear_style != b.smear_style || a.smear_fast_only != b.smear_fast_only {
            let client = self.clone();
            tokio::spawn(async move { client.push_cosmetics().await });
        }
    }

    pub fn game_started(&self, instance: i64, playing: Playing) {
        self.0.inner.lock().games.started(instance, playing);
        self.0.moved.notify_one();
    }

    pub fn game_stopped(&self, instance: i64) {
        let happened = self.0.inner.lock().games.stopped(instance);
        self.happened(instance, happened);
    }

    /// A line of a game's log
    pub fn game_said(&self, instance: i64, line: &str) {
        let happened = self.0.inner.lock().games.line(instance, line);
        self.happened(instance, happened);
    }

    #[must_use]
    pub fn running_games(&self) -> Vec<i64> {
        self.0.inner.lock().games.ids().collect()
    }

    fn happened(&self, instance: i64, happened: Option<Happened>) {
        match happened {
            None => return,
            Some(Happened::Changed) => {}
            Some(Happened::JoinedServer(address)) => self.tell(Event::JoinedServer { instance, address }),
            Some(Happened::LanOpened { port, .. }) => self.open_world(port),
            Some(Happened::LanClosed) => self.close_world(),
        }
        self.0.moved.notify_one();
    }

    fn open_world(&self, port: u16) {
        let (name, only_party, was_open) = {
            let mut inner = self.0.inner.lock();
            let access = inner.settings.party.world_access;
            if access == WorldAccess::Nobody {
                return;
            }
            let name = inner.games.current().map(|a| a.playing.name.clone()).filter(|n| !n.is_empty());
            let name = name.unwrap_or_else(|| "LAN world".into());
            let was_open = inner.world.replace((name.clone(), port)).is_some();
            (name, access == WorldAccess::Party, was_open)
        };
        self.change(|view| view.hosting = Some(name));
        self.map_port();
        if !was_open && self.read(View::is_connected) {
            self.tell(Notice::WorldOpen(only_party));
        }
    }

    fn close_world(&self) {
        self.0.inner.lock().world = None;
        self.change(|view| view.hosting = None);
        self.map_port();
        self.0.moved.notify_one();
    }

    /// Has the router let friends in, or stops it, by the settings and whether a world is open
    fn map_port(&self) {
        let port = {
            let mut inner = self.0.inner.lock();
            if let Some(old) = inner.mapping.take() {
                old.cancel();
            }
            inner.outside = None;
            let Some((_, port)) = inner.world.as_ref().filter(|_| inner.settings.party.direct_worlds) else {
                return;
            };
            *port
        };
        let cancel = CancellationToken::new();
        self.0.inner.lock().mapping = Some(cancel.clone());
        let client = self.clone();
        tokio::spawn(async move {
            let mut mapping = match upnp::Mapping::new(port).await {
                Ok(mapping) => mapping,
                Err(why) => {
                    if !cancel.is_cancelled() {
                        client.tell(Notice::NoDirect(why));
                    }
                    return;
                }
            };
            while !cancel.is_cancelled() {
                client.0.inner.lock().outside = Some(mapping.outside);
                client.0.moved.notify_one();
                tokio::select! {
                    () = cancel.cancelled() => break,
                    () = sleep(upnp::RENEW) => if let Err(why) = mapping.renew().await {
                        tracing::warn!("the router doesn't keep the port open: {why}");
                    },
                }
            }
            mapping.remove().await;
        });
    }

    /// Where we are, for friends and the party
    fn presence(&self) -> Value {
        let inner = self.0.inner.lock();
        let settings = &inner.settings.party;
        let activity = inner.games.current();
        let mut location = json!({});
        let kind = match activity {
            None => "launcher",
            Some(a) if a.lan_port.is_some() && inner.world.is_some() => "hosted_world",
            Some(a) => match &a.server {
                Some(server) => {
                    if settings.share_server {
                        location["server"] = json!(server);
                        location["display"] = json!(server.split(':').next());
                    }
                    "server"
                }
                None if a.singleplayer || a.via_tunnel => "singleplayer",
                None => "menu",
            },
        };
        location["kind"] = json!(kind);
        let mut body = json!({"location": location, "share_server": settings.share_server});
        if let Some(activity) = activity {
            body["instance"] = json!(activity.playing);
        }
        if let Some((name, port)) = &inner.world {
            // friends on the same network can go straight there; the server only tells those who are
            body["world"] = json!({"name": name, "lan_port": port, "access": settings.world_access.key(), "lan": upnp::lan_addresses()});
            if let Some(outside) = inner.outside {
                body["world"]["public_port"] = json!(outside);
            }
        }
        body
    }

    async fn send_presence(&self) {
        let body = self.presence();
        if self.0.inner.lock().told.as_ref() == Some(&body) {
            return;
        }
        if self.ask::<Value>(Method::PUT, "/v1/presence", Some(body.clone())).await.is_ok() {
            self.0.inner.lock().told = Some(body);
        }
    }

    // ------------------------------------------------------------------ the connection

    async fn connection(&self, failures: &mut u32) -> End {
        let base = self.0.inner.lock().settings.party.server_url().to_owned();
        let base = if base.contains("://") { base } else { format!("https://{base}") };
        let account = match self.0.auth.default_account_for_launch().await {
            Ok(Some(account)) => account,
            Ok(None) => return End::for_good("Pick an account to use parties."),
            Err(err) => return End::for_good(err.to_string()),
        };
        self.change(|view| view.status = Status::Connecting);

        let (token, me) = match self.sign_in(&base, &account).await {
            Ok(signed_in) => signed_in,
            Err(end) => return end,
        };
        self.change(|view| view.me = me);
        self.0.inner.lock().session = Some(Session { base: base.clone(), token: token.clone() });

        let open = self.0.sockets.get(format!("{base}/v1/ws")).bearer_auth(token).upgrade().send();
        let socket = match open.await {
            Ok(answer) => answer.into_websocket().await,
            Err(err) => Err(err),
        };
        match socket {
            Ok(socket) => self.stay(socket, failures).await,
            Err(err) => {
                tracing::debug!("no live connection: {err}");
                End::again("Lost connection to the party server.")
            }
        }
    }

    async fn sign_in(&self, base: &str, account: &MinecraftAccount) -> Result<(String, Person), End> {
        #[derive(Deserialize)]
        struct Provider {
            id: String,
            /// How it wants the account proved, if not by asking the account's own service
            proof: Option<String>,
        }
        #[derive(Deserialize)]
        struct Info {
            service: Option<String>,
            version: Option<u32>,
            #[serde(default)]
            name: String,
            #[serde(default)]
            providers: Vec<Provider>,
            #[serde(default)]
            allow_offline: bool,
        }
        #[derive(Deserialize)]
        struct Challenge {
            challenge_id: String,
            server_id: String,
        }
        #[derive(Deserialize)]
        struct SignedIn {
            token: String,
            player: Person,
        }

        let none = &Session { base: base.to_owned(), token: String::new() };
        let info: Info = self
            .call(none, Method::GET, "/v1/info", None)
            .await
            .map_err(|err| End::again(format!("Party server unreachable: {err}")))?;
        if info.service.as_deref() != Some("brthrhd-party") || info.version < Some(2) {
            return Err(End::for_good("That party server is too old for this launcher. Use the default server (leave the address empty)."));
        }
        self.change(|view| view.server_name = info.name);
        self.0.inner.lock().allow_offline = info.allow_offline;

        let (provider, name, joins): (_, _, &[&str]) = match account.kind {
            AccountKind::Offline if info.allow_offline => {
                let body = json!({"username": account.username});
                let signed_in: SignedIn = self
                    .call(none, Method::POST, "/v1/auth/offline", Some(body))
                    .await
                    .map_err(|err| End::for_good(err.message))?;
                return Ok((signed_in.token, signed_in.player));
            }
            AccountKind::Offline => {
                return Err(End::for_good(
                    "Parties need an Ely.by or Microsoft account. Offline accounts can't be verified, so they can't join parties.",
                ));
            }
            // what the game uses through authlib-injector, and the older way in case that doesn't work
            AccountKind::Elyby => (
                "elyby",
                "Ely.by",
                &["https://account.ely.by/api/authlib-injector/sessionserver/session/minecraft/join", "https://authserver.ely.by/session/join"],
            ),
            AccountKind::Microsoft => ("msa", "Microsoft", &["https://sessionserver.mojang.com/session/minecraft/join"]),
        };
        let Some(accepted) = info.providers.iter().find(|p| p.id == provider) else {
            return Err(End::for_good(format!("This party server doesn't accept {name} accounts.")));
        };
        let by_certificate = accepted.proof.as_deref() == Some(mojang::KIND);

        // The account proves itself the way it does to a Minecraft server: it tells its own service that it joins, and the
        // party server asks there. Where the server can't ask Mojang, it gets what Mojang signed instead. The token stays here.
        let mut account = account.clone();
        let mut renewed = false;
        let (challenge, proof) = loop {
            let challenge: Challenge = self
                .call(none, Method::POST, "/v1/auth/challenge", Some(json!({"provider": provider})))
                .await
                .map_err(|err| End::again(format!("Party server error: {err}")))?;
            let proved = if by_certificate {
                self.prove(&account, base, &challenge.server_id).await.map(Some)
            } else {
                self.join(joins, &account, &challenge.server_id).await.map(|()| None)
            };
            let status = match proved {
                Ok(proof) => break (challenge, proof),
                Err(status) => status,
            };
            if renewed || !matches!(status, 401 | 403) {
                let why = format!("Your account could not be verified (HTTP {status}). Try signing in to it again in Settings > Accounts.");
                return Err(End::Failed { why, again: status == 0 || status >= 500 });
            }
            // the token may be stale even though it doesn't look it
            renewed = true;
            account = self
                .0
                .auth
                .refresh_account(account.id)
                .await
                .map_err(|err| End::for_good(format!("Your account needs to be signed in again: {err}")))?;
        };
        let body = json!({"challenge_id": challenge.challenge_id, "username": account.username, "proof": proof});
        let signed_in: SignedIn = self
            .call(none, Method::POST, "/v1/auth/verify", Some(body))
            .await
            .map_err(|err| End::Failed { again: matches!(err.code.as_str(), "" | "internal"), why: err.message })?;
        Ok((signed_in.token, signed_in.player))
    }

    /// What shows the server whose Microsoft account this is; the HTTP status if Mojang wouldn't help
    async fn prove(&self, account: &MinecraftAccount, base: &str, server_id: &str) -> Result<Value, u16> {
        // it lasts two days, and Mojang doesn't like to be asked for it often
        let kept = self.0.inner.lock().certificate.clone().filter(|(id, c)| *id == account.id && c.is_good());
        let certificate = if let Some((_, certificate)) = kept {
            certificate
        } else {
            let new = mojang::certificate(&self.0.http, &account.access_token).await?;
            self.0.inner.lock().certificate = Some((account.id, new.clone()));
            new
        };
        mojang::proof(&self.0.http, &certificate, account.id, base, server_id).await
    }

    /// The HTTP status that none of the addresses got past; 0 without an answer
    async fn join(&self, urls: &[&str], account: &MinecraftAccount, server_id: &str) -> Result<(), u16> {
        let body = json!({"accessToken": account.access_token, "selectedProfile": account.id.simple().to_string(), "serverId": server_id});
        let mut last = 0;
        for url in urls {
            match self.0.http.post(*url).timeout(Duration::from_secs(15)).json(&body).send().await {
                Ok(answer) if answer.status().is_success() => return Ok(()),
                Ok(answer) => last = answer.status().as_u16(),
                Err(err) => tracing::debug!("session join: {}", oneclient_net::error_chain(&err)),
            }
        }
        Err(last)
    }

    async fn stay(&self, mut socket: WebSocket, failures: &mut u32) -> End {
        let mut ping = tokio::time::interval(PING);
        let mut ticket = tokio::time::interval(NEW_TICKET);
        ticket.reset();
        let mut heard = Instant::now();
        loop {
            tokio::select! {
                _ = ping.tick() => {
                    if heard.elapsed() > 3 * PING || socket.send(Message::Text("ping".into())).await.is_err() {
                        return End::again("Lost connection to the party server.");
                    }
                }
                _ = ticket.tick() => self.in_background(|client| async move { client.new_ticket().await }),
                () = self.0.moved.notified() => self.in_background(|client| async move {
                    // it often takes a few steps
                    sleep(Duration::from_millis(400)).await;
                    client.send_presence().await;
                }),
                message = socket.next() => {
                    heard = Instant::now();
                    match message {
                        Some(Ok(Message::Text(text))) => {
                            if self.got(&text) {
                                *failures = 0;
                            }
                        }
                        Some(Ok(Message::Close { code, .. })) if u16::from(code) == EXPIRED => return End::Expired,
                        Some(Ok(Message::Close { .. }) | Err(_)) | None => return End::again("Lost connection to the party server."),
                        Some(Ok(_)) => {}
                    }
                }
            }
        }
    }

    fn in_background<F: Future<Output = ()> + Send + 'static>(&self, work: impl FnOnce(Self) -> F) {
        tokio::spawn(work(self.clone()));
    }

    /// Whether it was the server's greeting
    fn got(&self, text: &str) -> bool {
        if text == "pong" {
            return false;
        }
        let packet = match serde_json::from_str::<Packet>(text) {
            Ok(packet) => packet,
            Err(err) => {
                tracing::warn!("a message from the party server that can't be read: {err}");
                return false;
            }
        };
        if let Packet::WorldConnect { conn, secret, .. } = &packet {
            self.let_in(conn, secret);
        }
        let hello = matches!(packet, Packet::Hello { .. });
        let events = {
            let mut inner = self.0.inner.lock();
            self.change(|view| view.apply(packet, &mut inner.leaving))
        };
        self.tell_all(events);
        if hello {
            self.tell_badge();
            self.0.moved.notify_one();
            self.in_background(|client| async move { client.push_cosmetics().await });
            self.in_background(|client| async move { client.new_ticket().await });
        }
        hello
    }

    // ------------------------------------------------------------------ asking the server

    async fn call<T: DeserializeOwned>(&self, session: &Session, method: Method, path: &str, body: Option<Value>) -> Done<T> {
        let mut request = self.0.http.request(method, format!("{}{path}", session.base)).timeout(TIMEOUT);
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.finish(session, request).await
    }

    async fn finish<T: DeserializeOwned>(&self, session: &Session, mut request: reqwest::RequestBuilder) -> Done<T> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Refused {
            error: String,
            message: String,
        }
        request = request.header("Accept", "application/json");
        if !session.token.is_empty() {
            request = request.bearer_auth(&session.token);
        }
        let no_answer = |err: reqwest::Error| Refusal::new(oneclient_net::error_chain(&err.without_url()));
        let answer = request.send().await.map_err(no_answer)?;
        let status = answer.status();
        let text = answer.text().await.map_err(no_answer)?;
        if status.is_success() {
            // most say nothing when it went well
            let text = if text.trim().is_empty() { "null" } else { &text };
            return serde_json::from_str(text).map_err(|err| Refusal::new(format!("The party server's answer can't be read: {err}")));
        }
        let refused: Refused = serde_json::from_str(&text).unwrap_or_default();
        let message = if refused.message.is_empty() { format!("HTTP error {}", status.as_u16()) } else { refused.message };
        Err(Refusal { code: refused.error, message })
    }

    fn session(&self) -> Done<Session> {
        let session = self.0.inner.lock().session.clone();
        session.ok_or_else(|| Refusal::new("You're not connected to the party server."))
    }

    async fn ask<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<Value>) -> Done<T> {
        let session = self.session()?;
        let answer = self.call(&session, method, path, body).await;
        if let Err(refusal) = &answer {
            self.0.inner.lock().leaving = None;
            if refusal.code == "unauthorized" && self.session().as_ref() == Ok(&session) {
                self.connect();
            }
        }
        answer
    }

    async fn order(&self, method: Method, path: &str, body: Option<Value>) -> Done {
        self.ask::<serde::de::IgnoredAny>(method, path, body).await.map(|_| ())
    }

    // ------------------------------------------------------------------ friends

    pub async fn add_friend(&self, name: &str) -> Done {
        #[derive(Deserialize)]
        struct Asked {
            status: String,
            player: Person,
        }
        let asked: Asked = self.ask(Method::POST, "/v1/friends/requests", Some(json!({"name": name.trim()}))).await?;
        self.tell(if asked.status == "accepted" { Notice::FriendAdded(asked.player) } else { Notice::RequestSent(asked.player) });
        Ok(())
    }

    pub async fn accept_friend(&self, id: &str) -> Done {
        self.order(Method::POST, &format!("/v1/friends/requests/{}/accept", encoded(id)), None).await
    }

    /// Also takes back a request of your own
    pub async fn decline_friend(&self, id: &str) -> Done {
        self.order(Method::DELETE, &format!("/v1/friends/requests/{}", encoded(id)), None).await
    }

    pub async fn remove_friend(&self, id: &str) -> Done {
        self.order(Method::DELETE, &format!("/v1/friends/{}", encoded(id)), None).await
    }

    pub async fn send_message(&self, friend: &str, text: &str) -> Done {
        #[derive(Deserialize)]
        struct Sent {
            message: super::types::DirectMessage,
        }
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        let path = format!("/v1/friends/{}/messages", encoded(friend));
        let sent: Sent = self.ask(Method::POST, &path, Some(json!({"text": text}))).await?;
        self.change(|view| view.threads.entry(friend.to_owned()).or_default().add(sent.message));
        Ok(())
    }

    /// The newest messages with a friend, or those before the oldest one here
    pub async fn load_messages(&self, friend: &str, older: bool) -> Done {
        #[derive(Deserialize)]
        struct Page {
            messages: Vec<super::types::DirectMessage>,
            #[serde(default)]
            more: bool,
        }
        let first = self.read(|v| v.threads.get(friend).and_then(|t| t.messages.first()).map(|m| m.id));
        let before = first.filter(|_| older).map(|id| format!("?before={id}")).unwrap_or_default();
        let page: Page = self.ask(Method::GET, &format!("/v1/friends/{}/messages{before}", encoded(friend)), None).await?;
        self.change(|view| {
            let thread = view.threads.entry(friend.to_owned()).or_default();
            // the newest page says nothing about what comes before older ones that are here
            let oldest = page.messages.first().map(|m| m.id);
            if older || thread.messages.is_empty() || oldest <= thread.messages.first().map(|m| m.id) {
                thread.more = page.more;
            }
            page.messages.into_iter().for_each(|m| thread.add(m));
        });
        Ok(())
    }

    pub async fn mark_read(&self, friend: &str) -> Done {
        if self.read(|v| v.friends.list.iter().any(|f| f.id == friend && f.unread > 0)) {
            self.change(|view| view.set_unread(friend, 0));
            self.order(Method::POST, &format!("/v1/friends/{}/messages/read", encoded(friend)), None).await?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------ parties

    pub async fn create_party(&self) -> Done {
        let party: Party = self.ask(Method::POST, "/v1/party", None).await?;
        self.change(|view| view.set_party(Some(party), false));
        self.tell(Notice::PartyCreated);
        Ok(())
    }

    pub async fn invite(&self, id: &str) -> Done {
        let invite: Invite = self.ask(Method::POST, "/v1/party/invites", Some(json!({"player": id}))).await?;
        if self.read(|v| v.party.is_none()) {
            // inviting someone makes one
            let party: Option<Party> = self.ask(Method::GET, "/v1/party", None).await?;
            self.change(|view| view.set_party(party, false));
        }
        self.tell(Notice::InviteSent(invite.recipient.clone()));
        self.change(|view| view.set_sent(invite));
        Ok(())
    }

    pub async fn accept_invite(&self, id: &str) -> Done {
        let leave = self.read(|v| v.party.is_some());
        if leave {
            self.0.inner.lock().leaving = Some(Leaving::Left);
        }
        let path = format!("/v1/party/invites/{}/accept", encoded(id));
        let party: Party = self.ask(Method::POST, &path, Some(json!({"leave_current": leave}))).await?;
        self.0.inner.lock().leaving = None;
        let leader = party.leading().map(|l| l.name.clone()).unwrap_or_default();
        self.change(|view| {
            view.invites.retain(|i| i.id != id);
            view.set_party(Some(party), false)
        });
        self.tell(Notice::YouJoined(leader));
        Ok(())
    }

    pub async fn decline_invite(&self, id: &str) -> Done {
        self.order(Method::POST, &format!("/v1/party/invites/{}/decline", encoded(id)), None).await?;
        self.change(|view| view.invites.retain(|i| i.id != id));
        Ok(())
    }

    pub async fn cancel_invite(&self, id: &str) -> Done {
        let to = self.read(|v| v.sent_invites.iter().find(|i| i.id == id).map(|i| i.recipient.clone()));
        self.order(Method::DELETE, &format!("/v1/party/invites/{}", encoded(id)), None).await?;
        self.change(|view| view.sent_invites.retain(|i| i.id != id));
        if let Some(to) = to {
            self.tell(Notice::InviteCancelled(to));
        }
        Ok(())
    }

    pub async fn leave_party(&self) -> Done {
        self.0.inner.lock().leaving = Some(Leaving::Left);
        self.order(Method::POST, "/v1/party/leave", None).await
    }

    pub async fn disband_party(&self) -> Done {
        self.0.inner.lock().leaving = Some(Leaving::Disbanded);
        self.order(Method::DELETE, "/v1/party", None).await
    }

    pub async fn kick(&self, id: &str) -> Done {
        let who = self.read(|v| v.person(id).cloned());
        self.order(Method::DELETE, &format!("/v1/party/members/{}", encoded(id)), None).await?;
        if let Some(who) = who {
            self.tell(Notice::Removed(who));
        }
        Ok(())
    }

    pub async fn make_leader(&self, id: &str) -> Done {
        self.order(Method::POST, "/v1/party/leader", Some(json!({"player": id}))).await
    }

    pub async fn only_leader_invites(&self, only: bool) -> Done {
        let body = json!({"invite_policy": if only { "leader" } else { "members" }});
        let party: Party = self.ask(Method::PATCH, "/v1/party/settings", Some(body)).await?;
        self.change(|view| view.set_party(Some(party), false));
        Ok(())
    }

    pub async fn say(&self, text: &str) -> Done {
        if text.trim().is_empty() {
            return Ok(());
        }
        self.order(Method::POST, "/v1/party/chat", Some(json!({"text": text.trim()}))).await
    }

    /// Asks the party to come along
    pub async fn announce_launch(&self, playing: &Playing, server: Option<&str>) -> Done {
        self.order(Method::POST, "/v1/party/launch", Some(json!({"instance": playing, "server": server}))).await?;
        self.tell(Notice::LaunchSent);
        Ok(())
    }

    // ------------------------------------------------------------------ worlds

    fn relay(session: &Session, conn: &str, role: &str, secret: &str) -> String {
        format!("{}/v1/relay/{}?role={role}&secret={}", session.base, encoded(conn), encoded(secret))
    }

    fn let_in(&self, conn: &str, secret: &str) {
        let port = self.0.inner.lock().world.as_ref().map(|(_, port)| *port);
        let (Some(port), Ok(session)) = (port, self.session()) else {
            tracing::warn!("a guest for a world that isn't open");
            return;
        };
        let relay = Self::relay(&session, conn, "host", secret);
        self.in_background(|client| async move {
            if let Err(why) = tunnel::host(&client.0.sockets, &relay, port).await {
                client.tell(Notice::Tunnel(why));
            }
        });
    }

    /// An address on this computer that leads into a friend's world, for the game to connect to
    pub async fn door_to(&self, host: &str) -> Done<String> {
        if let Some(port) = self.0.inner.lock().doors.get(host) {
            return Ok(format!("127.0.0.1:{port}"));
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|err| Refusal::new(err.to_string()))?;
        let port = listener.local_addr().map_err(|err| Refusal::new(err.to_string()))?.port();
        self.0.inner.lock().doors.insert(host.to_owned(), port);
        let host = host.to_owned();
        self.in_background(|client| async move {
            while let Ok((game, _)) = listener.accept().await {
                let host = host.clone();
                client.in_background(|client| async move {
                    if let Err(why) = client.go_to(&host, game).await {
                        client.tell(Notice::Tunnel(why.message));
                    }
                });
            }
        });
        Ok(format!("127.0.0.1:{port}"))
    }

    async fn go_to(&self, host: &str, game: TcpStream) -> Done {
        #[derive(Deserialize)]
        struct Way {
            host: String,
            port: u16,
        }
        #[derive(Deserialize)]
        struct Connect {
            conn: String,
            secret: String,
            #[serde(default)]
            direct: Vec<Way>,
        }
        let session = self.session()?;
        let connect: Connect = self.ask(Method::POST, &format!("/v1/worlds/{}/connect", encoded(host)), None).await?;
        let direct: Vec<_> = connect.direct.into_iter().filter(|w| w.port > 0).map(|w| (w.host, w.port)).collect();
        let relay = Self::relay(&session, &connect.conn, "guest", &connect.secret);
        tunnel::guest(&self.0.sockets, &relay, &direct, game).await.map_err(Refusal::new)
    }

    // ------------------------------------------------------------------ cosmetics and badges

    /// Whether the server knows for sure who we are. In game players are known by their account, so only then others get
    /// to see what we wear.
    #[must_use]
    pub fn is_certain(&self) -> bool {
        self.0.inner.lock().allow_offline || self.read(|v| v.me.verified)
    }

    async fn push_cosmetics(&self) {
        let Ok(session) = self.session() else { return };
        if !self.is_certain() {
            return;
        }
        let (worn, mut body) = {
            let cosmetics = &self.0.inner.lock().settings.cosmetics;
            let mut body = json!(cosmetics.worn);
            // your trail looks to everyone the way you chose
            body["smear"] = json!(cosmetics.smear_style.key());
            body["smear_fast"] = json!(cosmetics.smear_fast_only);
            (cosmetics.worn.clone(), body)
        };
        // the picture goes first: nobody can wear what the server doesn't have
        if is_custom_cape(&worn.cape) && !self.0.inner.lock().uploaded.contains(&worn.cape) {
            match self.upload_cape(&session, &worn.cape).await {
                Ok(()) => {
                    self.0.inner.lock().uploaded.insert(worn.cape.clone());
                }
                Err(err) => {
                    tracing::warn!("couldn't upload the cape: {err}");
                    // the rest is no worse for it
                    body["cape"] = json!("");
                }
            }
        }
        if let Err(err) = self.order(Method::PUT, "/v1/cosmetics/me", Some(body)).await {
            tracing::warn!("couldn't tell what you wear: {err}");
        }
    }

    async fn upload_cape(&self, session: &Session, id: &str) -> Done {
        #[derive(Deserialize)]
        struct Uploaded {
            id: String,
        }
        let png = self.0.wardrobe.as_ref().and_then(|w| w.cape_png(id)).ok_or_else(|| Refusal::new("it's gone"))?;
        let request = self
            .0
            .http
            .put(format!("{}/v1/cosmetics/capes", session.base))
            .timeout(IMAGE_TIMEOUT)
            .header("Content-Type", "image/png")
            .body(png);
        let uploaded: Uploaded = self.finish(session, request).await?;
        if uploaded.id == id { Ok(()) } else { Err(Refusal::new("the server knows it as another one")) }
    }

    /// Finds out what these players wear, by their ids in game. It turns up in the view.
    pub async fn look_at(&self, players: Vec<String>) {
        let base = {
            let inner = self.0.inner.lock();
            inner.session.as_ref().map(|s| s.base.clone()).unwrap_or_else(|| inner.settings.party.server_url().to_owned())
        };
        let wanted: Vec<String> = {
            let mut inner = self.0.inner.lock();
            let now = Instant::now();
            let new = |id: &String| id.len() == 32 && inner.asked_for.get(id).is_none_or(|at| now - *at > FRESH);
            let wanted: Vec<_> = players.into_iter().filter(new).take(50).collect();
            inner.asked_for.extend(wanted.iter().map(|id| (id.clone(), now)));
            wanted
        };
        if wanted.is_empty() {
            return;
        }
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            cosmetics: HashMap<String, Selection>,
        }
        let none = Session { base, token: String::new() };
        let answer: Answer = match self.call(&none, Method::GET, &format!("/v1/cosmetics?uuids={}", wanted.join(",")), None).await {
            Ok(answer) => answer,
            Err(err) => {
                tracing::debug!("couldn't ask what others wear: {err}");
                return;
            }
        };
        let mut wearing = answer.cosmetics;
        for worn in wearing.values() {
            self.fetch_cape(&none, &worn.cape).await;
        }
        self.change(|view| {
            for id in wanted {
                match wearing.remove(&id) {
                    Some(worn) => view.wearing.insert(id, worn),
                    None => view.wearing.remove(&id),
                };
            }
        });
    }

    /// Someone's drawn cape
    async fn fetch_cape(&self, session: &Session, id: &str) {
        let Some(wardrobe) = self.0.wardrobe.as_ref().filter(|w| is_custom_cape(id) && w.cape_png(id).is_none()) else {
            return;
        };
        let get = async {
            let answer = self.0.http.get(format!("{}/v1/cosmetics/capes/{id}.png", session.base)).timeout(IMAGE_TIMEOUT).send();
            answer.await?.error_for_status()?.bytes().await
        };
        match get.await {
            Ok(png) if wardrobe.save_remote_cape(id, &png) => {}
            Ok(_) => tracing::warn!("a cape from the server isn't what it says"),
            Err(err) => tracing::debug!("couldn't get a cape: {err}"),
        }
    }

    async fn new_ticket(&self) {
        #[derive(Deserialize)]
        struct Ticket {
            ticket: String,
        }
        if !self.is_certain() {
            self.tell(Event::GameTicket(None));
            return;
        }
        match self.ask::<Ticket>(Method::POST, "/v1/game/ticket", None).await {
            Ok(ticket) => self.tell(Event::GameTicket(Some(ticket.ticket))),
            Err(err) => tracing::warn!("no pass for the game: {err}"),
        }
    }

    fn tell_badge(&self) {
        let certain = self.is_certain();
        let event = self.read(|view| {
            view.badge.as_ref().map(|badge| Event::Badge {
                account: view.me.game_id(),
                // others only see it when it's certain who you are
                picture: if certain { badge.picture().to_owned() } else { String::new() },
                nametag: badge.nametag.clone(),
            })
        });
        if let Some(event) = event {
            self.tell(event);
        }
    }

    pub async fn set_badge(&self, v: bool, stars: bool, nametag: &str) -> Done {
        let change = {
            let mut inner = self.0.inner.lock();
            inner.badge_change += 1;
            inner.badge_change
        };
        let body = json!({"style": if v { "v" } else { "star" }, "stars": stars, "nametag": nametag});
        self.badge_from(Method::PUT, "/v1/badge", body, || self.0.inner.lock().badge_change == change).await
    }

    pub async fn activate_premium(&self, code: &str) -> Done {
        self.badge_from(Method::POST, "/v1/badge/activate", json!({"code": code.trim()}), || true).await
    }

    async fn badge_from(&self, method: Method, path: &str, body: Value, still: impl Fn() -> bool) -> Done {
        #[derive(Deserialize)]
        struct Answer {
            badge: Badge,
        }
        let session = self.session()?;
        let answer: Answer = self.ask(method, path, Some(body)).await?;
        // not when a newer change is on its way, or it's another account by now
        if still() && self.session().as_ref() == Ok(&session) {
            self.change(|view| view.badge = Some(answer.badge));
            self.tell_badge();
        }
        Ok(())
    }

    /// Takes back what the router was asked for
    pub async fn shut_down(&self) {
        self.disconnect();
        let mapping = self.0.inner.lock().mapping.take();
        if let Some(mapping) = mapping {
            mapping.cancel();
            sleep(Duration::from_millis(300)).await;
        }
    }
}

/// Whether there is a party server at this address, and what it's called
pub async fn check_server(http: &reqwest::Client, address: &str) -> Result<String, String> {
    let address = address.trim().trim_end_matches('/');
    let url = if address.contains("://") { address.to_owned() } else { format!("https://{address}") };
    let get = async { http.get(format!("{url}/v1/info")).timeout(Duration::from_secs(10)).send().await?.error_for_status()?.text().await };
    let text = get.await.map_err(|err: reqwest::Error| oneclient_net::error_chain(&err.without_url()))?;
    let info: Value = serde_json::from_str(&text).unwrap_or_default();
    if info["service"] != "brthrhd-party" {
        return Err("Not a party server: that address answers, but it isn't a BRTHRHD party server.".into());
    }
    if info["version"].as_u64() < Some(2) {
        return Err("This party server is too old for this launcher.".into());
    }
    Ok(info["name"].as_str().unwrap_or_default().to_owned())
}

#[cfg(test)]
mod tests;
