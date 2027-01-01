//! Against the real server's code: `scripts/test-party.sh` starts it here, with offline accounts allowed

use super::*;
use oneclient_auth::{CredentialsStore, offline_account};
use oneclient_events::EventBus;
use oneclient_net::{NetConfig, RequestClient};
use std::collections::BTreeSet;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

struct Player {
    client: Client,
    events: broadcast::Receiver<Event>,
    name: String,
}

impl Player {
    async fn new(server: &str, name: &str) -> Self {
        let mut store = CredentialsStore::default();
        let mut microsoft = offline_account(format!("{name}M"));
        microsoft.kind = AccountKind::Microsoft;
        let account = offline_account(name.to_owned());
        store.default_user = Some(account.id);
        store.users.extend([(microsoft.id, microsoft), (account.id, account)]);
        let net = RequestClient::new(NetConfig::default()).unwrap();
        let http = net.http().clone();
        let auth = Arc::new(AuthService::with_store(store, net, EventBus::channel().0));
        let mut settings = Settings::default();
        settings.party.server = Some(server.to_owned());
        let client = Client::new(auth, http, settings).unwrap();
        let events = client.events();
        tokio::spawn(client.clone().run());
        let player = Self { client, events, name: name.to_owned() };
        player.until("it's connected", View::is_connected).await;
        player
    }

    async fn until(&self, what: &str, mut is: impl FnMut(&View) -> bool) {
        let mut view = self.client.view();
        let waited = timeout(Duration::from_secs(10), view.wait_for(|v| is(v))).await;
        assert!(waited.is_ok(), "{}: never {what}: {:#?}", self.name, self.client.view().borrow());
    }

    async fn next<T>(&mut self, what: &str, get: impl Fn(&Event) -> Option<T>) -> T {
        let wait = async {
            loop {
                if let Some(found) = get(&self.events.recv().await.unwrap()) {
                    return found;
                }
            }
        };
        timeout(Duration::from_secs(10), wait).await.unwrap_or_else(|_| panic!("{}: never {what}", self.name))
    }

    fn id(&self) -> String {
        self.client.read(|v| v.me.id.clone())
    }
}

fn unique(name: &str) -> String {
    format!("{name}{:06}", rand::random_range(0..1_000_000))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a party server, see scripts/test-party.sh"]
async fn three_players() {
    let server = std::env::var("PARTY_TEST_URL").expect("PARTY_TEST_URL");
    let (a, b, c) = (unique("Ann"), unique("Bob"), unique("Cat"));
    let (mut ann, mut bob, mut cat) = tokio::join!(Player::new(&server, &a), Player::new(&server, &b), Player::new(&server, &c));

    // friends
    assert!(ann.client.add_friend("nobody_at_all").await.unwrap_err().message.len() > 5);
    ann.client.add_friend(&b).await.unwrap();
    let request = bob.next("asked", |e| if let Event::Notice(Notice::FriendRequest(p)) = e { Some(p.clone()) } else { None }).await;
    assert_eq!(request.name, a);
    bob.until("shows it", |v| v.friends.incoming.len() == 1).await;
    bob.client.accept_friend(&request.id).await.unwrap();
    ann.until("has a friend", |v| v.friends.list.len() == 1 && v.friends.outgoing.is_empty()).await;

    // messages
    for text in ["one", " two ", "three"] {
        ann.client.send_message(&bob.id(), text).await.unwrap();
    }
    ann.client.send_message(&bob.id(), "  ").await.unwrap();
    let from = bob.next("got the last one", |e| if let Event::Message { from, message } = e { (message.text == "three").then(|| from.clone()) } else { None }).await;
    assert_eq!(from.name, a);
    let texts = |p: &Player, id: &str| p.client.read(|v| v.threads[id].messages.iter().map(|m| m.text.clone()).collect::<Vec<_>>());
    assert_eq!(texts(&bob, &ann.id()), ["one", "two", "three"]);
    assert_eq!(texts(&ann, &bob.id()), ["one", "two", "three"]);
    assert_eq!(bob.client.read(View::unread), 3);
    bob.client.mark_read(&ann.id()).await.unwrap();
    bob.client.load_messages(&ann.id(), true).await.unwrap();
    assert_eq!((bob.client.read(View::unread), texts(&bob, &ann.id()).len()), (0, 3));

    // where they are
    ann.client.game_started(1, Playing { name: "Pack".into(), mc_version: "1.21.1".into(), loader: "Fabric".into() });
    ann.client.game_said(1, "[12:00:01] [Render thread/INFO]: Connecting to mc.example.net, 25577");
    bob.until("sees the server", |v| v.friends.list[0].server() == Some("mc.example.net:25577")).await;
    bob.client.read(|v| assert_eq!((v.friends.list[0].server_name(), v.friends.list[0].playing().describe().as_str()), (Some("mc.example.net"), "Pack (1.21.1 Fabric)")));
    let mut hidden = Settings::default();
    hidden.party.server = Some(server.clone());
    hidden.party.share_server = false;
    ann.client.set_settings(&hidden);
    bob.until("doesn't see it any more", |v| v.friends.list[0].is_playing() && v.friends.list[0].server().is_none()).await;

    // a party, made by inviting
    ann.client.invite(&bob.id()).await.unwrap();
    let invite = bob.next("invited", |e| if let Event::Notice(Notice::Invited(i)) = e { Some(i.clone()) } else { None }).await;
    assert_eq!(invite.sender.name, a);
    bob.client.accept_invite(&invite.id).await.unwrap();
    ann.next("sees bob join", |e| matches!(e, Event::Notice(Notice::JoinedParty(p)) if p.name == b).then_some(())).await;
    assert!(ann.client.read(View::is_leader) && !bob.client.read(View::is_leader));
    ann.client.add_friend(&c).await.unwrap();
    cat.next("asked", |e| matches!(e, Event::Notice(Notice::FriendRequest(_))).then_some(())).await;
    cat.client.accept_friend(&ann.id()).await.unwrap();
    ann.until("has two friends", |v| v.friends.list.len() == 2).await;
    ann.client.invite(&cat.id()).await.unwrap();
    let invite = cat.next("invited", |e| if let Event::Notice(Notice::Invited(i)) = e { Some(i.id.clone()) } else { None }).await;
    cat.client.decline_invite(&invite).await.unwrap();
    ann.next("hears no", |e| matches!(e, Event::Notice(Notice::InviteDeclined(p)) if p.name == c).then_some(())).await;
    ann.client.invite(&cat.id()).await.unwrap();
    let invite = cat.next("invited again", |e| if let Event::Notice(Notice::Invited(i)) = e { Some(i.id.clone()) } else { None }).await;
    cat.client.accept_invite(&invite).await.unwrap();
    bob.client.say("hello all").await.unwrap();
    let line = cat.next("hears bob", |e| if let Event::Chat(line) = e { Some(line.clone()) } else { None }).await;
    assert_eq!((line.from.name.as_str(), line.text.as_str()), (b.as_str(), "hello all"));

    // off to play
    ann.client.announce_launch(&Playing { name: "Pack".into(), ..Playing::default() }, Some("mc.example.net")).await.unwrap();
    let launch = bob.next("asked along", |e| if let Event::Launch(l) = e { Some(l.clone()) } else { None }).await;
    assert_eq!((launch.by.name.as_str(), launch.server.as_deref(), launch.playing.name.as_str()), (a.as_str(), Some("mc.example.net"), "Pack"));

    // into ann's world
    let world = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = world.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut game, _) = world.accept().await.unwrap();
        let mut said = [0; 5];
        game.read_exact(&mut said).await.unwrap();
        game.write_all(&[&said[..], b" yourself"].concat()).await.unwrap();
        sleep(Duration::from_secs(5)).await;
    });
    ann.client.game_said(1, "[12:00:01] [Server thread/INFO]: Starting integrated minecraft server version 1.21.1");
    ann.client.game_said(1, &format!("[12:00:01] [Render thread/INFO]: Started serving on {port}"));
    let id = ann.id();
    bob.until("sees the world", |v| v.person(&id).and_then(Person::world) == Some("Pack")).await;
    let door = bob.client.door_to(&id).await.unwrap();
    assert_eq!(bob.client.door_to(&id).await.unwrap(), door);
    let mut game = TcpStream::connect(&door).await.unwrap();
    game.write_all(b"hello").await.unwrap();
    let mut answer = [0; 14];
    timeout(Duration::from_secs(20), game.read_exact(&mut answer)).await.unwrap().unwrap();
    assert_eq!(&answer, b"hello yourself");
    ann.next("hears who comes", |e| matches!(e, Event::Notice(Notice::JoiningWorld(p)) if p.name == b).then_some(())).await;
    ann.client.game_stopped(1);
    bob.until("sees it's over", |v| v.person(&id).is_some_and(|p| p.world().is_none() && !p.is_playing())).await;

    // the end of it
    ann.client.make_leader(&bob.id()).await.unwrap();
    bob.next("leads", |e| matches!(e, Event::Notice(Notice::YouLead)).then_some(())).await;
    bob.client.kick(&cat.id()).await.unwrap();
    cat.next("is out", |e| matches!(e, Event::Notice(Notice::Kicked)).then_some(())).await;
    bob.client.only_leader_invites(true).await.unwrap();
    ann.until("can't invite", |v| v.party.as_ref().is_some_and(|p| !p.can_invite(&id))).await;
    bob.client.disband_party().await.unwrap();
    bob.next("ended it", |e| matches!(e, Event::Notice(Notice::Disbanded(true))).then_some(())).await;
    ann.next("hears it", |e| matches!(e, Event::Notice(Notice::Disbanded(false))).then_some(())).await;
    assert!(ann.client.read(|v| v.party.is_none()));
    bob.client.remove_friend(&id).await.unwrap();
    ann.until("has one friend less", |v| v.friends.list.len() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a party server, see scripts/test-party.sh"]
async fn badges_and_cosmetics() {
    let server = std::env::var("PARTY_TEST_URL").expect("PARTY_TEST_URL");
    let (a, b) = (unique("Dan"), unique("Eva"));
    let mut dan = Player::new(&server, &a).await;
    let eva = Player::new(&server, &b).await;
    let ticket = dan.next("a pass for the game", |e| if let Event::GameTicket(t) = e { Some(t.clone()) } else { None }).await;
    assert!(ticket.is_some_and(|t| t.len() > 16));
    assert_eq!(dan.client.read(|v| v.badge.as_ref().map(|b| b.premium)), Some(false));
    assert!(dan.client.set_badge(true, true, "").await.is_err(), "that's for premium");
    assert!(dan.client.activate_premium("BRTHRHD-NOPE").await.is_err());
    dan.client.activate_premium(" BRTHRHD-TEST-TEST-TEST-TEST ").await.unwrap();
    let event = dan.next("told the badge", |e| if let Event::Badge { picture, .. } = e { (picture != "star").then(|| picture.clone()) } else { None }).await;
    assert_eq!(event, "v_stars");
    dan.client.set_badge(true, false, "rainbow").await.unwrap();
    dan.client.read(|v| assert_eq!((v.badge.as_ref().unwrap().picture(), v.badge.as_ref().unwrap().nametag.as_str()), ("v", "rainbow")));

    let head = crate::cosmetics::items(crate::cosmetics::Slot::Head).next().unwrap().id.clone();
    let mut settings = Settings::default();
    settings.party.server = Some(server.clone());
    settings.cosmetics.worn.head = head.clone();
    dan.client.set_settings(&settings);
    let id = dan.client.read(|v| v.me.game_id());
    for _ in 0..20 {
        sleep(Duration::from_millis(200)).await;
        eva.client.0.inner.lock().asked_for.clear();
        eva.client.look_at(vec![id.clone(), "short".into()]).await;
        if eva.client.read(|v| v.wearing.get(&id).is_some_and(|w| w.head == head)) {
            break;
        }
    }
    let wearing: BTreeSet<_> = eva.client.read(|v| v.wearing.keys().cloned().collect());
    assert_eq!(wearing, [id].into(), "{:?}", eva.client.view().borrow());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a party server, see scripts/test-party.sh"]
async fn comes_and_goes() {
    let server = std::env::var("PARTY_TEST_URL").expect("PARTY_TEST_URL");
    let kim = Player::new(&server, &unique("Kim")).await;
    kim.client.disconnect();
    kim.until("off", |v| v.status == Status::Off).await;
    assert_eq!(kim.client.create_party().await.unwrap_err().message, "You're not connected to the party server.");
    kim.client.connect();
    kim.until("back", View::is_connected).await;
    let mut settings = Settings::default();
    settings.party.server = Some("http://127.0.0.1:9".into());
    kim.client.set_settings(&settings);
    kim.until("fails", |v| matches!(&v.status, Status::Failed(why) if why.starts_with("Party server unreachable"))).await;
    settings.party.server = Some(server.clone());
    kim.client.set_settings(&settings);
    kim.until("back again", View::is_connected).await;
    let http = reqwest::Client::new();
    assert_eq!(check_server(&http, &server).await.as_deref(), Ok("BRTHRHD Party"));
    assert!(check_server(&http, "http://127.0.0.1:9").await.is_err());
}

/// Stands between a player and the server. What it gives back cuts the connections to the relay.
async fn bad_line(server: &str) -> (String, broadcast::Sender<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = server.trim_start_matches("http://").to_owned();
    let (cut, _) = broadcast::channel(4);
    let cuts = cut.clone();
    tokio::spawn(async move {
        while let Ok((mut ours, _)) = listener.accept().await {
            let (server, mut cut) = (server.clone(), cuts.subscribe());
            tokio::spawn(async move {
                let mut start = vec![0; 4096];
                let read = ours.read(&mut start).await.unwrap_or(0);
                let to_the_relay = String::from_utf8_lossy(&start[..read]).contains(" /v1/relay/");
                let mut theirs = TcpStream::connect(server).await.unwrap();
                theirs.write_all(&start[..read]).await.unwrap();
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut ours, &mut theirs) => {}
                    _ = cut.recv(), if to_the_relay => {}
                }
            });
        }
    });
    (url, cut)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a party server, see scripts/test-party.sh"]
async fn a_world_outlives_a_bad_line() {
    let server = std::env::var("PARTY_TEST_URL").expect("PARTY_TEST_URL");
    let ((ann_line, ann_cut), (bob_line, bob_cut)) = (bad_line(&server).await, bad_line(&server).await);
    let (ann, bob) = (Player::new(&ann_line, &unique("Ann")).await, Player::new(&bob_line, &unique("Bob")).await);
    ann.client.add_friend(&bob.name).await.unwrap();
    bob.until("is asked", |v| v.friends.incoming.len() == 1).await;
    bob.client.accept_friend(&ann.id()).await.unwrap();

    // it sends its world, and repeats what it hears
    let data: Arc<Vec<u8>> = Arc::new((0..8_usize << 20).map(|i| (i * 31 + i / 7) as u8).collect());
    let world = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = world.local_addr().unwrap().port();
    let sent = Arc::clone(&data);
    tokio::spawn(async move {
        let (mut game, _) = world.accept().await.unwrap();
        game.write_all(&sent).await.unwrap();
        let (mut read, mut write) = game.split();
        tokio::io::copy(&mut read, &mut write).await.unwrap();
    });
    ann.client.game_started(1, Playing { name: "Pack".into(), ..Playing::default() });
    ann.client.game_said(1, "[12:00:01] [Server thread/INFO]: Starting integrated minecraft server version 1.21.1");
    ann.client.game_said(1, &format!("[12:00:01] [Render thread/INFO]: Started serving on {port}"));
    let id = ann.id();
    bob.until("sees the world", |v| v.person(&id).and_then(Person::world).is_some()).await;
    let game = tokio::net::TcpSocket::new_v4().unwrap();
    game.set_recv_buffer_size(16 * 1024).unwrap();
    let mut game = game.connect(bob.client.door_to(&id).await.unwrap().parse().unwrap()).await.unwrap();

    let cutting = tokio::spawn(async move {
        for cut in [&bob_cut, &ann_cut, &bob_cut, &ann_cut, &bob_cut] {
            sleep(Duration::from_millis(900)).await;
            cut.send(()).unwrap();
        }
        // and both at once
        ann_cut.send(()).unwrap();
        bob_cut.send(()).unwrap();
    });
    let mut back = vec![0; 16 * 1024];
    for (at, part) in data.chunks(back.len()).enumerate() {
        timeout(Duration::from_secs(15), game.read_exact(&mut back)).await.unwrap_or_else(|_| panic!("stuck at part {at}")).unwrap();
        assert!(back == part, "part {at} isn't what was sent");
        sleep(Duration::from_millis(9)).await;
    }
    cutting.await.unwrap();
    for _ in 0..3 {
        game.write_all(b"still there?").await.unwrap();
        let mut answer = [0; 12];
        timeout(Duration::from_secs(15), game.read_exact(&mut answer)).await.unwrap().unwrap();
        assert_eq!(&answer, b"still there?");
    }
}
