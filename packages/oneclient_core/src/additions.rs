//! Keeps what Brthrhd adds going next to the launcher: the party connection, and what running games are told and tell back.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use brthrhd::cosmetics::{self, Wardrobe};
use brthrhd::party::{Client, Event, Playing, Status};
use brthrhd::settings::{Server, Settings};
use oneclient_events::{GameEvent, LaunchStage, Signal};
use parking_lot::Mutex;
use tokio::sync::{broadcast, mpsc};

use crate::state::LauncherState;

/// Servers kept for the quick play row
const RECENT_SERVERS: usize = 12;
/// How often games are asked what was changed on their own screens
const GAME_POLL: Duration = Duration::from_millis(1500);

pub struct Additions {
    pub party: Client,
    games: mpsc::UnboundedSender<GameEvent>,
    inbox: Mutex<Option<mpsc::UnboundedReceiver<GameEvent>>>,
    /// Who plays in which instance, by the account's id in game
    accounts: Mutex<HashMap<i64, String>>,
    /// The account the party knows us by
    signed_in: Mutex<Option<String>>,
    wardrobe: Option<Wardrobe>,
}

impl Additions {
    pub(crate) fn new(
        auth: Arc<oneclient_auth::AuthService>,
        http: reqwest::Client,
        settings: Settings,
    ) -> crate::LauncherResult<Self> {
        let (games, inbox) = mpsc::unbounded_channel();
        Ok(Self {
            party: Client::new(auth, http, settings).map_err(oneclient_net::RequestError::from)?,
            games,
            inbox: Mutex::new(Some(inbox)),
            accounts: Mutex::default(),
            signed_in: Mutex::default(),
            wardrobe: Wardrobe::open(),
        })
    }

    #[must_use]
    pub fn wardrobe(&self) -> Option<&Wardrobe> {
        self.wardrobe.as_ref()
    }

    /// What happens in the games, in the order it does
    pub fn game_event(&self, event: &GameEvent) {
        if matches!(event, GameEvent::Stage { .. } | GameEvent::Log { .. }) {
            let _ = self.games.send(event.clone());
        }
    }

    pub(crate) fn plays(&self, cluster_id: i64, account: String) {
        self.accounts.lock().insert(cluster_id, account);
    }

    /// Starts it all. Only once, and not for the command line, which is gone again before any of it matters.
    pub fn start(state: &Arc<LauncherState>) {
        let Some(inbox) = state.additions.inbox.lock().take() else {
            return;
        };
        let first = Arc::clone(state);
        tokio::spawn(async move {
            *first.additions.signed_in.lock() = default_account(&first).await;
            first.additions.party.clone().run().await;
        });
        tokio::spawn(follow_games(Arc::clone(state), inbox));
        tokio::spawn(follow_party(Arc::clone(state), state.additions.party.events()));
        tokio::spawn(poll_games(Arc::clone(state)));
    }
}

/// To call when the settings were changed
pub fn settings_changed(state: &Arc<LauncherState>) {
    let settings = state.settings.read().brthrhd.clone();
    state.additions.party.set_settings(&settings);
    let state = Arc::clone(state);
    tokio::spawn(async move { tell_games(&state, &settings).await });
}

/// Changes our settings from in here. The launcher's window hears of it.
pub async fn change_settings(state: &Arc<LauncherState>, change: impl FnOnce(&mut Settings)) {
    {
        let mut settings = state.settings.write();
        let before = settings.brthrhd.clone();
        change(&mut settings.brthrhd);
        if settings.brthrhd == before {
            return;
        }
    }
    settings_changed(state);
    state.services.events.signal(Signal::SettingsChanged);
    if let Err(err) = crate::settings::store::save_current_settings(&state.settings).await {
        tracing::warn!("couldn't save the settings: {err:#}");
    }
}

async fn default_account(state: &LauncherState) -> Option<String> {
    let account = state.auth.default_account().await.ok()??;
    Some(account.id.simple().to_string())
}

/// To call when accounts were added, signed in to again, removed or picked
pub async fn accounts_changed(state: &LauncherState) {
    let now = default_account(state).await;
    let changed = {
        let mut known = state.additions.signed_in.lock();
        let changed = *known != now;
        *known = now;
        changed
    };
    // one that couldn't connect may do now
    if changed || state.additions.party.read(|view| matches!(view.status, Status::Failed(_))) {
        state.additions.party.account_changed();
    }
}

/// Lets running games know what's worn now. The mod in there looks at its config every now and then.
async fn tell_games(state: &LauncherState, settings: &Settings) {
    let Some(wardrobe) = state.additions.wardrobe.as_ref() else {
        return;
    };
    for id in state.games.running_ids() {
        let Some(dir) = state.games.dir(id).filter(|dir| cosmetics::in_game(dir)) else {
            continue;
        };
        let known = state.additions.accounts.lock().get(&id).cloned();
        let account = match known {
            Some(account) => Some(account),
            None => default_account(state).await,
        };
        wardrobe.write_config(&dir, settings, account.as_deref());
    }
}

async fn follow_games(state: Arc<LauncherState>, mut events: mpsc::UnboundedReceiver<GameEvent>) {
    let party = &state.additions.party;
    while let Some(event) = events.recv().await {
        match event {
            GameEvent::Stage { cluster_id, stage: LaunchStage::Running } => {
                let playing = match state.clusters.get(cluster_id).await {
                    Ok(cluster) => Playing {
                        name: cluster.name.clone(),
                        mc_version: cluster.mc_version.clone(),
                        loader: if cluster.mc_loader.is_modded() { cluster.mc_loader.to_string() } else { String::new() },
                    },
                    Err(_) => Playing::default(),
                };
                party.game_started(cluster_id, playing);
            }
            GameEvent::Stage { cluster_id, stage: LaunchStage::Exited } => {
                party.game_stopped(cluster_id);
                state.additions.accounts.lock().remove(&cluster_id);
            }
            GameEvent::Log { cluster_id, line } => party.game_said(cluster_id, &line),
            _ => {}
        }
    }
}

async fn follow_party(state: Arc<LauncherState>, mut events: broadcast::Receiver<Event>) {
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        match event {
            Event::Badge { account, picture, nametag } => {
                change_settings(&state, |s| {
                    s.cosmetics.set_name_parts(&account, &picture, &nametag);
                })
                .await;
            }
            Event::GameTicket(ticket) => {
                if let Some(wardrobe) = state.additions.wardrobe.as_ref() {
                    wardrobe.set_game_ticket(ticket.as_deref());
                }
            }
            Event::JoinedServer { address, .. } => {
                change_settings(&state, |s| remember_server(&mut s.home.recent_servers, &address)).await;
            }
            Event::Message { from, message } if state.settings.read().brthrhd.party.message_in_game => {
                for id in state.games.running_ids() {
                    if let Some(dir) = state.games.dir(id).filter(|dir| cosmetics::in_game(dir)) {
                        cosmetics::deliver_message(&dir, message.id, &from.name, &message.text);
                    }
                }
            }
            _ => {}
        }
    }
}

fn remember_server(servers: &mut Vec<Server>, address: &str) {
    let address = address.strip_suffix(":25565").unwrap_or(address);
    let known = servers.iter().position(|s| s.address.eq_ignore_ascii_case(address));
    let server = known.map_or_else(
        || Server { name: String::new(), address: address.to_owned() },
        |at| servers.remove(at),
    );
    servers.insert(0, server);
    servers.truncate(RECENT_SERVERS);
}

async fn poll_games(state: Arc<LauncherState>) {
    let Some(wardrobe) = state.additions.wardrobe.as_ref() else {
        return;
    };
    let mut tick = tokio::time::interval(GAME_POLL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        for id in state.games.running_ids() {
            let Some(dir) = state.games.dir(id) else {
                continue;
            };
            let mut settings = state.settings.read().brthrhd.clone();
            let before = settings.cosmetics.clone();
            if wardrobe.collect_from_game(&dir, &mut settings) {
                change_settings(&state, |s| {
                    // whatever else was changed meanwhile stays
                    if s.cosmetics == before {
                        s.cosmetics = settings.cosmetics;
                    } else {
                        s.cosmetics.worn = settings.cosmetics.worn;
                        s.cosmetics.hack = settings.cosmetics.hack;
                    }
                })
                .await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_servers() {
        let mut servers = vec![Server { name: "Mine".into(), address: "Play.Example.net".into() }];
        remember_server(&mut servers, "other.example:25565");
        assert_eq!(servers[0].address, "other.example");
        remember_server(&mut servers, "play.example.net");
        assert_eq!((servers.len(), servers[0].name.as_str()), (2, "Mine"), "it keeps its name");
        for i in 0..20 {
            remember_server(&mut servers, &format!("s{i}.example"));
        }
        assert_eq!((servers.len(), servers[0].address.as_str()), (RECENT_SERVERS, "s19.example"));
    }
}
