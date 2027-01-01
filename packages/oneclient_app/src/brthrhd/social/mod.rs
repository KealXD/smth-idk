//! Friends, parties and what people do with them. The connection itself is `brthrhd::party`.

mod chat;
mod dialogs;
mod driver;
mod panel;
mod people;
mod toasts;

use std::rc::Rc;

use brthrhd::party::{Client, Done, Person, Place, Playing, View};
use freya::prelude::*;
use oneclient_core::clusters::Cluster;

use crate::Actions;
use crate::i18n::{t, tf};

pub use dialogs::{InviteDialog, PlayDialog};
pub use driver::SocialDriver;
pub use panel::{SocialButton, SocialDrawer, SocialPanel};
pub use people::Face;
pub use toasts::{Act, PartyToasts, Toast};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Party,
    Friends,
    Chat,
}

/// Where a game goes once it runs
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Menu,
    Server(String),
    /// Someone's world, by their id and name
    World { host: String, name: String },
}

/// The question which instance to play with
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayOffer {
    pub title: String,
    pub subtitle: String,
    pub selected: Option<i64>,
    pub target: Target,
}

/// Something that happened in the party, shown between its messages
#[derive(Debug, Clone, PartialEq)]
pub struct Happened {
    pub at: chrono::DateTime<chrono::Utc>,
    pub text: String,
}

/// All that the window knows about friends and the party
#[derive(Clone, Copy, PartialEq)]
pub struct Social {
    view: State<Rc<View>>,
    /// The panel at the side of every page
    pub open: State<bool>,
    /// Whether the page shows the panel itself
    pub docked: State<bool>,
    /// How far from the right edge pop-ups stay, so they don't cover the lobby's panel
    pub beside: State<f32>,
    pub tab: State<Tab>,
    /// The friend whose messages are shown
    pub talking: State<Option<String>>,
    pub inviting: State<bool>,
    pub offer: State<Option<PlayOffer>>,
    toasts: State<Vec<Toast>>,
    happened: State<Vec<Happened>>,
    unread_chat: State<u32>,
}

pub fn use_provide_social() {
    use_provide_root_context(|| Social {
        view: State::create(Rc::default()),
        open: State::create(false),
        docked: State::create(false),
        beside: State::create(0.),
        tab: State::create(Tab::default()),
        talking: State::create(None),
        inviting: State::create(false),
        offer: State::create(None),
        toasts: State::create(Vec::new()),
        happened: State::create(Vec::new()),
        unread_chat: State::create(0),
    });
}

#[must_use]
pub fn use_social() -> Social {
    consume_root_context::<Social>()
}

#[must_use]
pub fn client() -> Option<Client> {
    crate::launcher::state().ok().map(|state| state.additions.party.clone())
}

/// Whether others count on this launcher staying open
#[must_use]
pub fn needs_launcher() -> bool {
    client().is_some_and(|client| client.read(|view| view.party.is_some() || view.hosting.is_some()))
}

impl Social {
    /// Follows what's going on
    #[must_use]
    pub fn view(self) -> Rc<View> {
        self.view.read().clone()
    }

    #[must_use]
    pub fn now(self) -> Rc<View> {
        self.view.peek().clone()
    }

    /// Asks something of the server, and tells when it doesn't work
    pub fn order<T, F>(self, work: impl FnOnce(Client) -> F)
    where
        F: Future<Output = Done<T>> + Send + 'static,
        T: Send + 'static,
    {
        let Some(client) = client() else { return };
        let work = work(client);
        spawn_global(async move {
            if let Err(refusal) = crate::launcher::off_ui(work).await {
                self.tell(Toast::new(t("brthrhd.social.failed")).body(refusal.message));
            }
        });
    }

    pub fn tell(mut self, toast: Toast) {
        let mut toasts = self.toasts.write();
        if !toast.key.is_empty() {
            toasts.retain(|t| t.key != toast.key);
        }
        toasts.push(toast);
        let more = toasts.len().saturating_sub(toasts::MOST);
        toasts.drain(..more);
    }

    pub fn show(mut self, tab: Tab) {
        self.tab.set(tab);
        self.talking.set(None);
        if !*self.docked.peek() {
            self.open.set(true);
        }
    }

    pub fn talk_to(mut self, friend: &str) {
        self.show(Tab::Friends);
        self.talking.set(Some(friend.to_owned()));
    }

    /// Whether these messages are in front of the player
    #[must_use]
    pub fn is_reading(self, friend: &str) -> bool {
        let shown = *self.open.peek() || *self.docked.peek();
        shown && *self.tab.peek() == Tab::Friends && self.talking.peek().as_deref() == Some(friend)
    }

    /// Whether others come along when you start a game
    #[must_use]
    pub fn leads_others(self) -> bool {
        leads_others(&self.now())
    }

    /// Starts a game and goes where it's meant to
    pub fn play(self, actions: &Actions, cluster_id: i64, target: Target, with_party: bool) {
        let actions = actions.clone();
        spawn_global(async move {
            let server = match target {
                Target::Menu => None,
                Target::Server(address) => Some(address.trim().to_owned()).filter(|a| !a.is_empty()),
                Target::World { host, name } => {
                    let Some(client) = client() else { return };
                    match crate::launcher::off_ui(async move { client.door_to(&host).await }).await {
                        Ok(address) => {
                            self.tell(Toast::new(tf("brthrhd.social.joining_world", &[&name])));
                            Some(address)
                        }
                        Err(refusal) => {
                            self.tell(Toast::new(tf("brthrhd.social.no_way_in", &[&name])).body(refusal.message));
                            return;
                        }
                    }
                }
            };
            if with_party
                && self.leads_others()
                && let Ok(state) = crate::launcher::state()
                && let Ok(cluster) = state.clusters.get(cluster_id).await
            {
                let playing = oneclient_core::additions::playing(&cluster);
                let server = server.clone();
                self.order(|client| async move { client.announce_launch(&playing, server.as_deref()).await });
            }
            actions.launch_cluster_into(cluster_id, server);
        });
    }

    /// Asks which instance to take
    pub fn offer(mut self, offer: PlayOffer) {
        self.offer.set(Some(offer));
    }

    pub fn join_server(self, person: &Person) {
        let Some(server) = person.server().map(str::to_owned) else { return };
        let place = person.server_name().unwrap_or(&server).to_owned();
        self.offer_to_follow(
            person.playing().clone(),
            tf("brthrhd.social.join.title", &[&person.name]),
            if person.playing().is_empty() {
                tf("brthrhd.social.join.on", &[&place])
            } else {
                tf("brthrhd.social.join.playing_on", &[&person.playing().describe(), &place])
            },
            Target::Server(server),
        );
    }

    pub fn join_world(self, person: &Person) {
        self.drop_answered(&format!("world:{}", person.id), &[]);
        self.offer_to_follow(
            person.playing().clone(),
            tf("brthrhd.social.join.world_title", &[&person.name]),
            if person.playing().is_empty() {
                t("brthrhd.social.join.relay").to_owned()
            } else {
                tf("brthrhd.social.join.same_mods", &[&person.playing().describe()])
            },
            Target::World { host: person.id.clone(), name: person.name.clone() },
        );
    }

    fn offer_to_follow(self, playing: Playing, title: String, subtitle: String, target: Target) {
        spawn_global(async move {
            let selected = match crate::launcher::state() {
                Ok(state) => state.clusters.list().await.ok().and_then(|all| matching(&playing, &all)),
                Err(_) => None,
            };
            self.offer(PlayOffer { title, subtitle, selected, target });
        });
    }
}

#[must_use]
pub fn leads_others(view: &View) -> bool {
    view.is_leader() && view.party.as_ref().is_some_and(|p| p.members.len() > 1)
}

/// The instance that fits best with what someone plays
#[must_use]
pub fn matching(playing: &Playing, clusters: &[Cluster]) -> Option<i64> {
    let named = clusters.iter().find(|c| !playing.name.is_empty() && c.name.eq_ignore_ascii_case(&playing.name));
    if let Some(named) = named {
        return Some(named.id);
    }
    if playing.mc_version.is_empty() {
        return None;
    }
    let same = || clusters.iter().filter(|c| c.mc_version == playing.mc_version);
    let loader = |c: &&Cluster| oneclient_core::additions::playing(c).loader.eq_ignore_ascii_case(&playing.loader);
    same().find(loader).or_else(|| same().next()).map(|c| c.id)
}

/// What someone is doing
#[must_use]
pub fn doing(person: &Person) -> String {
    if !person.online {
        return t("brthrhd.social.doing.offline").to_owned();
    }
    let what = match person.place() {
        Place::Launcher => return t("brthrhd.social.doing.online").to_owned(),
        Place::Server => match person.server_name() {
            Some(server) => tf("brthrhd.social.doing.server", &[&server]),
            None => t("brthrhd.social.doing.some_server").to_owned(),
        },
        Place::HostedWorld => match person.world() {
            Some(world) => tf("brthrhd.social.doing.world", &[&world]),
            None => t("brthrhd.social.doing.some_world").to_owned(),
        },
        Place::Singleplayer => t("brthrhd.social.doing.singleplayer").to_owned(),
        Place::Launching => t("brthrhd.social.doing.launching").to_owned(),
        Place::Menu => t("brthrhd.social.doing.menu").to_owned(),
    };
    if person.playing().is_empty() { what } else { format!("{what} \u{b7} {}", person.playing().describe()) }
}
