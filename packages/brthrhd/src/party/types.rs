//! What the party server tells, in its own shapes

use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};

fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

/// The game someone plays
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Playing {
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub mc_version: String,
    /// As it's written, like "Fabric"
    #[serde(deserialize_with = "nullable")]
    pub loader: String,
}

impl Playing {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.mc_version.is_empty()
    }

    /// "1.21.1 Fabric"
    #[must_use]
    pub fn version_line(&self) -> String {
        [self.mc_version.as_str(), &self.loader].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// "My Pack (1.21.1 Fabric)"
    #[must_use]
    pub fn describe(&self) -> String {
        match (self.name.as_str(), self.version_line()) {
            ("", version) => version,
            (name, version) if version.is_empty() => name.to_owned(),
            (name, version) => format!("{name} ({version})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    #[default]
    Launcher,
    Launching,
    Menu,
    Singleplayer,
    Server,
    HostedWorld,
}

impl Place {
    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Launching => "launching",
            Self::Menu => "menu",
            Self::Singleplayer => "singleplayer",
            Self::Server => "server",
            Self::HostedWorld => "hosted_world",
        }
    }
}

impl<'de> Deserialize<'de> for Place {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let key = Option::<String>::deserialize(d)?.unwrap_or_default();
        let all = [Self::Launching, Self::Menu, Self::Singleplayer, Self::Server, Self::HostedWorld];
        Ok(all.into_iter().find(|p| p.key() == key).unwrap_or_default())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
struct Location {
    kind: Place,
    #[serde(deserialize_with = "nullable")]
    display: String,
    #[serde(deserialize_with = "nullable")]
    server: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
struct World {
    #[serde(deserialize_with = "nullable")]
    name: String,
}

/// Where someone is, as far as they share it
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct State {
    #[serde(deserialize_with = "nullable")]
    location: Location,
    #[serde(deserialize_with = "nullable")]
    instance: Playing,
    #[serde(deserialize_with = "nullable")]
    world: World,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Person {
    /// "<provider>:<uuid>"; party members have it as `player`
    #[serde(alias = "player")]
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub provider: String,
    #[serde(deserialize_with = "nullable")]
    pub uuid: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    pub skin_url: Option<String>,
    pub slim: bool,
    pub verified: bool,
    pub online: bool,
    #[serde(deserialize_with = "nullable")]
    pub(super) state: State,
    /// Messages of a friend that weren't read yet
    pub unread: u32,
    pub joined_at: Option<DateTime<Utc>>,
}

impl Person {
    #[must_use]
    pub fn place(&self) -> Place {
        self.state.location.kind
    }

    #[must_use]
    pub fn playing(&self) -> &Playing {
        &self.state.instance
    }

    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.online && self.place() != Place::Launcher
    }

    /// The server they're on, if they share it
    #[must_use]
    pub fn server(&self) -> Option<&str> {
        let server = self.state.location.server.as_str();
        (self.online && !server.is_empty()).then_some(server)
    }

    /// What to call the server they're on
    #[must_use]
    pub fn server_name(&self) -> Option<&str> {
        [self.state.location.display.as_str(), &self.state.location.server].into_iter().find(|s| !s.is_empty())
    }

    /// The world of theirs that you can join
    #[must_use]
    pub fn world(&self) -> Option<&str> {
        let world = self.state.world.name.as_str();
        (self.online && !world.is_empty()).then_some(world)
    }

    /// The account's id as it's known in game, without dashes
    #[must_use]
    pub fn game_id(&self) -> String {
        self.uuid.replace('-', "").to_lowercase()
    }

    pub(super) fn set_state(&mut self, online: bool, state: State) {
        self.online = online;
        self.state = if online { state } else { State::default() };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvitePolicy {
    Leader,
    #[default]
    #[serde(other)]
    Members,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
struct PartySettings {
    invite_policy: InvitePolicy,
}

const fn eight() -> usize {
    8
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Party {
    pub id: String,
    pub leader: String,
    #[serde(default = "eight")]
    pub max_size: usize,
    #[serde(default)]
    settings: PartySettings,
    #[serde(default)]
    pub members: Vec<Person>,
}

impl Party {
    #[must_use]
    pub fn member(&self, id: &str) -> Option<&Person> {
        self.members.iter().find(|m| m.id == id)
    }

    #[must_use]
    pub fn leading(&self) -> Option<&Person> {
        self.member(&self.leader)
    }

    #[must_use]
    pub fn is_full(&self) -> bool {
        self.members.len() >= self.max_size
    }

    #[must_use]
    pub fn only_leader_invites(&self) -> bool {
        self.settings.invite_policy == InvitePolicy::Leader
    }

    #[must_use]
    pub fn can_invite(&self, id: &str) -> bool {
        !self.only_leader_invites() || self.leader == id
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Invite {
    pub id: String,
    #[serde(default)]
    pub party_id: String,
    #[serde(default, rename = "sender_player")]
    pub sender: Person,
    #[serde(default, rename = "recipient_player")]
    pub recipient: Person,
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub party_size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatLine {
    pub from: Person,
    pub text: String,
    pub at: DateTime<Utc>,
}

/// Between two friends
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DirectMessage {
    pub id: i64,
    pub from: String,
    pub to: String,
    pub text: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Thread {
    pub messages: Vec<DirectMessage>,
    /// The server has older ones
    pub more: bool,
}

impl Thread {
    pub(super) fn add(&mut self, message: DirectMessage) {
        if let Err(at) = self.messages.binary_search_by_key(&message.id, |m| m.id) {
            self.messages.insert(at, message);
        }
    }
}

/// The marks next to your name
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Badge {
    pub premium: bool,
    #[serde(deserialize_with = "nullable")]
    pub style: String,
    #[serde(deserialize_with = "stars_unless_told")]
    pub stars: bool,
    /// See [`crate::name_colours`]
    #[serde(deserialize_with = "nullable")]
    pub nametag: String,
}

fn stars_unless_told<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or(true))
}

impl Badge {
    #[must_use]
    pub fn is_v(&self) -> bool {
        self.style == "v"
    }

    /// The name of the picture, for the mod and the launcher
    #[must_use]
    pub fn picture(&self) -> &'static str {
        match (self.is_v(), self.stars) {
            (false, _) => "star",
            (true, false) => "v",
            (true, true) => "v_stars",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Friends {
    #[serde(rename = "friends")]
    pub list: Vec<Person>,
    /// Those who want to be
    pub incoming: Vec<Person>,
    pub outgoing: Vec<Person>,
}

/// Everybody goes to play
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub by: Person,
    pub playing: Playing,
    pub server: Option<String>,
    /// The one whose world it is, and its name
    pub world: Option<(String, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_party() {
        let party: Party = serde_json::from_str(
            r#"{"id": "p1", "leader": "elyby:aa", "max_size": 8, "settings": {"invite_policy": "leader"}, "members": [
              {"player": "elyby:aa", "provider": "elyby", "name": "Steve", "online": true, "joined_at": "2026-12-08T10:00:00.000Z",
               "state": {"location": {"kind": "server", "display": "mc.example.net", "server": "mc.example.net"},
                         "instance": {"name": "Pack", "mc_version": "1.21.1", "loader": "Fabric"}, "world": {"name": "Steve's world"}}},
              {"player": "msa:bb", "provider": "msa", "name": "Alex", "uuid": null, "skin_url": null, "online": false, "slim": true, "state": null}]}"#,
        )
        .unwrap();
        let steve = party.leading().unwrap();
        assert_eq!((steve.name.as_str(), steve.server(), steve.world()), ("Steve", Some("mc.example.net"), Some("Steve's world")));
        assert_eq!(steve.playing().describe(), "Pack (1.21.1 Fabric)");
        assert!(steve.is_playing() && steve.joined_at.is_some());
        let alex = party.member("msa:bb").unwrap();
        assert!(!alex.is_playing() && alex.slim && alex.world().is_none());
        assert!(party.can_invite("elyby:aa") && !party.can_invite("msa:bb") && !party.is_full());
    }

    #[test]
    fn something_new_from_the_server_is_no_reason_to_stop() {
        let person: Person =
            serde_json::from_str(r#"{"id":"elyby:a","name":"A","online":true,"state":{"location":{"kind":"moon"},"instance":null},"hat":1}"#).unwrap();
        assert_eq!(person.place(), Place::Launcher);
        let party: Party = serde_json::from_str(r#"{"id":"p","leader":"x","settings":{"invite_policy":"vote"}}"#).unwrap();
        assert!(!party.only_leader_invites() && party.max_size == 8);
    }

    #[test]
    fn messages_stay_in_order_and_once() {
        let message = |id| DirectMessage { id, from: "a".into(), to: "b".into(), text: id.to_string(), at: Utc::now() };
        let mut thread = Thread::default();
        for id in [3, 1, 2, 3, 1] {
            thread.add(message(id));
        }
        assert_eq!(thread.messages.iter().map(|m| m.id).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn descriptions_of_games() {
        let playing = |name: &str, version: &str, loader: &str| Playing { name: name.into(), mc_version: version.into(), loader: loader.into() };
        assert_eq!(playing("", "1.8.9", "").describe(), "1.8.9");
        assert_eq!(playing("Pack", "", "").describe(), "Pack");
        assert!(playing("", "", "Fabric").is_empty());
    }
}
