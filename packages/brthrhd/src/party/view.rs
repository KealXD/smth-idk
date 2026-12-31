//! What you see of the party server, and how its messages change it

use super::types::{Badge, ChatLine, DirectMessage, Friends, Invite, LaunchRequest, Party, Person, Playing, State, Thread};
use crate::cosmetics::Selection;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::HashMap;

const MAX_CHAT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Off,
    Connecting,
    Connected,
    /// Why not
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub status: Status,
    pub server_name: String,
    pub me: Person,
    pub friends: Friends,
    pub party: Option<Party>,
    /// To join someone's party
    pub invites: Vec<Invite>,
    /// Of your party
    pub sent_invites: Vec<Invite>,
    pub chat: Vec<ChatLine>,
    /// With each friend, as far as it was loaded
    pub threads: HashMap<String, Thread>,
    /// None as long as the server hasn't told
    pub badge: Option<Badge>,
    /// The name of the world you have open for others
    pub hosting: Option<String>,
    /// What players wear, by their id in game
    pub wearing: HashMap<String, Selection>,
}

/// Something to tell the player
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    JoinedParty(Person),
    LeftParty(Person),
    NewLeader(Person),
    YouLead,
    PartyCreated,
    /// By its leader's name
    YouJoined(String),
    YouLeft,
    Kicked,
    /// Whether it was you
    Disbanded(bool),
    PartyGone,
    Invited(Invite),
    InviteSent(Person),
    InviteDeclined(Person),
    InviteCancelled(Person),
    Removed(Person),
    FriendRequest(Person),
    RequestSent(Person),
    FriendAdded(Person),
    JoiningWorld(Person),
    /// Your world is open, only to your party if true
    WorldOpen(bool),
    /// Direct connections don't work, and why
    NoDirect(String),
    LaunchSent,
    /// A connection to a world failed
    Tunnel(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Notice(Notice),
    Chat(ChatLine),
    Message { from: Person, message: DirectMessage },
    /// The party goes to play
    Launch(LaunchRequest),
    /// The badge and name colours to show in game, for this account
    Badge { account: String, picture: String, nametag: String },
    JoinedServer { instance: i64, address: String },
    /// A pass for the game to talk to the party server with
    GameTicket(Option<String>),
}

impl From<Notice> for Event {
    fn from(notice: Notice) -> Self {
        Self::Notice(notice)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Invites {
    incoming: Vec<Invite>,
    outgoing: Vec<Invite>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(super) enum Packet {
    Hello {
        me: Person,
        badge: Option<Badge>,
        #[serde(default)]
        friends: Friends,
        party: Option<Party>,
        #[serde(default)]
        invites: Invites,
    },
    PartyUpdated { party: Option<Party> },
    PartyMemberStateChanged { party_id: String, player: String, #[serde(default)] online: bool, state: Option<State> },
    PartyLeft { #[serde(default)] reason: String },
    PartyInviteReceived { invite: Invite },
    PartyInviteSent { invite: Invite },
    PartyInviteUpdated { invite_id: String, status: String },
    FriendsUpdated { friends: Friends },
    FriendRequestReceived { player: Person },
    FriendAdded { player: Person },
    FriendStateChanged { player: Person },
    FriendRemoved { player: String },
    PartyChat { from: Person, text: String, at: Option<DateTime<Utc>> },
    FriendMessage { message: DirectMessage, #[serde(default)] from: Person },
    FriendMessagesRead { player: String },
    PartyLaunch { by: Person, instance: Option<Playing>, server: Option<String>, world_host: Option<String> },
    WorldConnect { conn: String, secret: String, guest: Person },
    #[serde(other)]
    Unknown,
}

/// What you're doing to the party yourself, as the server's answer looks the same for everyone
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Leaving {
    Left,
    Disbanded,
}

impl View {
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.status == Status::Connected
    }

    #[must_use]
    pub fn is_leader(&self) -> bool {
        self.party.as_ref().is_some_and(|p| p.leader == self.me.id)
    }

    /// A friend, or someone in your party
    #[must_use]
    pub fn person(&self, id: &str) -> Option<&Person> {
        let member = self.party.as_ref().and_then(|p| p.member(id));
        member.or_else(|| self.friends.list.iter().find(|f| f.id == id))
    }

    #[must_use]
    pub fn is_friend(&self, id: &str) -> bool {
        self.friends.list.iter().any(|f| f.id == id)
    }

    #[must_use]
    pub fn unread(&self) -> u32 {
        self.friends.list.iter().map(|f| f.unread).sum()
    }

    pub(super) fn sign_out(&mut self, status: Status) {
        *self = Self { status, hosting: self.hosting.take(), wearing: std::mem::take(&mut self.wearing), ..Self::default() };
    }

    pub(super) fn set_party(&mut self, party: Option<Party>, tell: bool) -> Vec<Event> {
        let before = std::mem::replace(&mut self.party, party);
        let mut events: Vec<Event> = Vec::new();
        match (&before, &self.party) {
            (Some(before), Some(now)) if tell && before.id == now.id => {
                let others = |a: &Party, b: &Party| -> Vec<Person> {
                    a.members.iter().filter(|m| m.id != self.me.id && b.member(&m.id).is_none()).cloned().collect()
                };
                events.extend(others(now, before).into_iter().map(|m| Notice::JoinedParty(m).into()));
                events.extend(others(before, now).into_iter().map(|m| Notice::LeftParty(m).into()));
                if before.leader != now.leader {
                    if now.leader == self.me.id {
                        events.push(Notice::YouLead.into());
                    } else if let Some(leader) = now.leading() {
                        events.push(Notice::NewLeader(leader.clone()).into());
                    }
                }
            }
            (_, None) => self.chat.clear(),
            _ => {}
        }
        events
    }

    pub(super) fn set_unread(&mut self, friend: &str, unread: u32) {
        if let Some(f) = self.friends.list.iter_mut().find(|f| f.id == friend) {
            f.unread = unread;
        }
    }

    pub(super) fn set_sent(&mut self, invite: Invite) {
        self.sent_invites.retain(|i| i.id != invite.id);
        self.sent_invites.push(invite);
    }

    /// Everything but `Hello` and `WorldConnect`, which need more than a changed view
    pub(super) fn apply(&mut self, packet: Packet, leaving: &mut Option<Leaving>) -> Vec<Event> {
        match packet {
            Packet::Hello { me, badge, friends, party, invites } => {
                let gone = self.party.is_some() && party.is_none();
                self.me = me;
                self.badge = badge;
                self.friends = friends;
                self.invites = invites.incoming;
                self.sent_invites = invites.outgoing;
                self.status = Status::Connected;
                self.set_party(party, false);
                if gone { vec![Notice::PartyGone.into()] } else { Vec::new() }
            }
            Packet::PartyUpdated { party } => self.set_party(party, true),
            Packet::PartyMemberStateChanged { party_id, player, online, state } => {
                if let Some(party) = self.party.as_mut().filter(|p| p.id == party_id)
                    && let Some(member) = party.members.iter_mut().find(|m| m.id == player)
                {
                    member.set_state(online, state.unwrap_or_default());
                }
                Vec::new()
            }
            Packet::PartyLeft { reason } => {
                let led = self.is_leader();
                let mine = leaving.take();
                self.party = None;
                self.sent_invites.clear();
                self.chat.clear();
                let notice = match reason.as_str() {
                    "kicked" => Notice::Kicked,
                    "disbanded" => Notice::Disbanded(led || mine == Some(Leaving::Disbanded)),
                    "left" if mine == Some(Leaving::Left) => Notice::YouLeft,
                    // from another launcher of yours
                    "left" => return Vec::new(),
                    _ => Notice::PartyGone,
                };
                vec![notice.into()]
            }
            Packet::PartyInviteReceived { invite } => {
                self.invites.retain(|i| i.id != invite.id);
                self.invites.push(invite.clone());
                vec![Notice::Invited(invite).into()]
            }
            Packet::PartyInviteSent { invite } => {
                self.set_sent(invite);
                Vec::new()
            }
            Packet::PartyInviteUpdated { invite_id, status } => {
                let sent = self.sent_invites.iter().find(|i| i.id == invite_id && i.sender.id == self.me.id);
                let events = sent
                    .filter(|_| status == "declined")
                    .map(|i| Notice::InviteDeclined(i.recipient.clone()).into())
                    .into_iter()
                    .collect();
                if status != "pending" {
                    self.invites.retain(|i| i.id != invite_id);
                    self.sent_invites.retain(|i| i.id != invite_id);
                }
                events
            }
            Packet::FriendsUpdated { friends } => {
                self.friends = friends;
                Vec::new()
            }
            Packet::FriendRequestReceived { player } => vec![Notice::FriendRequest(player).into()],
            Packet::FriendAdded { player } => vec![Notice::FriendAdded(player).into()],
            Packet::FriendStateChanged { player } => {
                if let Some(friend) = self.friends.list.iter_mut().find(|f| f.id == player.id) {
                    // this doesn't tell how many messages are unread
                    *friend = Person { unread: friend.unread, ..player.clone() };
                }
                if let Some(member) = self.party.as_mut().and_then(|p| p.members.iter_mut().find(|m| m.id == player.id)) {
                    *member = Person { joined_at: member.joined_at, ..player };
                }
                Vec::new()
            }
            Packet::FriendRemoved { player } => {
                self.friends.list.retain(|f| f.id != player);
                Vec::new()
            }
            Packet::PartyChat { from, text, at } => {
                let line = ChatLine { from, text, at: at.unwrap_or_else(Utc::now) };
                self.chat.push(line.clone());
                let more = self.chat.len().saturating_sub(MAX_CHAT);
                self.chat.drain(..more);
                vec![Event::Chat(line)]
            }
            Packet::FriendMessage { message, from } => {
                let mine = message.from == self.me.id;
                let friend = if mine { message.to.clone() } else { message.from.clone() };
                self.threads.entry(friend.clone()).or_default().add(message.clone());
                if mine {
                    return Vec::new();
                }
                let from = self.person(&friend).cloned().unwrap_or(from);
                self.set_unread(&friend, from.unread + 1);
                vec![Event::Message { from, message }]
            }
            Packet::FriendMessagesRead { player } => {
                self.set_unread(&player, 0);
                Vec::new()
            }
            Packet::PartyLaunch { by, instance, server, world_host } => {
                let world = world_host.filter(|h| !h.is_empty()).map(|host| {
                    let name = self.person(&host).and_then(Person::world).unwrap_or_default().to_owned();
                    (host, name)
                });
                let server = server.filter(|s| !s.is_empty());
                vec![Event::Launch(LaunchRequest { by, playing: instance.unwrap_or_default(), server, world })]
            }
            Packet::WorldConnect { guest, .. } => vec![Notice::JoiningWorld(guest).into()],
            Packet::Unknown => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    struct Test(View, Option<Leaving>);

    impl Test {
        fn get(&mut self, packet: Value) -> Vec<Event> {
            self.0.apply(serde_json::from_value(packet).unwrap(), &mut self.1)
        }
    }

    fn person(name: &str) -> Value {
        json!({"id": format!("elyby:{name}"), "name": name, "provider": "elyby", "uuid": name, "skin_url": null, "slim": false,
               "verified": true, "online": true, "state": {"location": {"kind": "menu"}, "instance": null, "world": null}})
    }

    fn party(leader: &str, members: &[&str]) -> Value {
        let members: Vec<_> = members
            .iter()
            .map(|m| json!({"player": format!("elyby:{m}"), "name": m, "uuid": m, "online": true, "state": null, "joined_at": "2026-12-08T10:00:00.000Z"}))
            .collect();
        json!({"id": "p1", "leader": format!("elyby:{leader}"), "created_at": "x", "max_size": 8, "settings": {"invite_policy": "members"}, "members": members})
    }

    fn connected() -> Test {
        let mut test = Test(View::default(), None);
        let friends = json!({"friends": [person("bob")], "incoming": [person("eve")], "outgoing": []});
        let events = test.get(json!({"type": "Hello", "me": person("me"), "badge": {"premium": true, "style": "v", "stars": true, "nametag": "rainbow"},
            "friends": friends, "party": null, "invites": {"incoming": [], "outgoing": []}}));
        assert!(events.is_empty() && test.0.is_connected());
        assert_eq!(test.0.badge.as_ref().unwrap().picture(), "v_stars");
        test
    }

    fn names(events: &[Event]) -> Vec<String> {
        events.iter().map(|e| format!("{e:?}").split(['{', ',']).next().unwrap().replace(' ', "")).collect()
    }

    #[test]
    fn a_party_from_start_to_end() {
        let mut test = connected();
        assert!(test.get(json!({"type": "PartyUpdated", "party": party("me", &["me"])})).is_empty() && test.0.is_leader());
        let joined = test.get(json!({"type": "PartyUpdated", "party": party("me", &["me", "bob"])}));
        assert!(matches!(&joined[..], [Event::Notice(Notice::JoinedParty(p))] if p.name == "bob"));
        let chat = test.get(json!({"type": "PartyChat", "party_id": "p1", "from": {"id": "elyby:bob", "name": "bob"}, "text": "hi", "at": "2026-12-08T10:00:00.000Z"}));
        assert!(matches!(&chat[..], [Event::Chat(line)] if line.text == "hi") && test.0.chat.len() == 1);
        let leads = test.get(json!({"type": "PartyUpdated", "party": party("bob", &["me", "bob"])}));
        assert!(matches!(&leads[..], [Event::Notice(Notice::NewLeader(p))] if p.name == "bob"));
        test.get(json!({"type": "PartyMemberStateChanged", "party_id": "p1", "player": "elyby:bob", "online": true,
            "state": {"location": {"kind": "hosted_world"}, "instance": {"name": "P", "mc_version": "1.21.1", "loader": ""}, "world": {"name": "Bob's"}}}));
        let launch = test.get(json!({"type": "PartyLaunch", "party_id": "p1", "by": person("bob"), "instance": {"name": "P"}, "server": null, "world_host": "elyby:bob"}));
        assert!(matches!(&launch[..], [Event::Launch(l)] if l.world == Some(("elyby:bob".into(), "Bob's".into())) && l.server.is_none()));
        let left = test.get(json!({"type": "PartyUpdated", "party": party("bob", &["bob", "me", "kim"])}));
        assert_eq!(left.len(), 1);
        test.1 = Some(Leaving::Left);
        assert_eq!(test.get(json!({"type": "PartyLeft", "party_id": "p1", "reason": "left"})), [Notice::YouLeft.into()]);
        assert!(test.0.party.is_none() && test.0.chat.is_empty() && test.1.is_none());
    }

    #[test]
    fn how_a_party_can_end() {
        for (reason, leader, mine, expected) in [
            ("kicked", "bob", None, Some(Notice::Kicked)),
            ("disbanded", "bob", None, Some(Notice::Disbanded(false))),
            ("disbanded", "me", None, Some(Notice::Disbanded(true))),
            ("left", "bob", None, None),
            ("expired", "bob", None, Some(Notice::PartyGone)),
        ] {
            let mut test = connected();
            test.get(json!({"type": "PartyUpdated", "party": party(leader, &["me", "bob"])}));
            test.1 = mine;
            let events = test.get(json!({"type": "PartyLeft", "party_id": "p1", "reason": reason}));
            assert_eq!(events, expected.into_iter().map(Event::from).collect::<Vec<_>>(), "{reason}");
        }
    }

    #[test]
    fn invites() {
        let mut test = connected();
        let invite = |id: &str, from: &str, to: &str| json!({"id": id, "party_id": "p2", "sender": format!("elyby:{from}"), "recipient": format!("elyby:{to}"),
            "sender_player": {"id": format!("elyby:{from}"), "name": from}, "recipient_player": {"id": format!("elyby:{to}"), "name": to},
            "status": "pending", "created_at": "2026-12-08T10:00:00.000Z", "expires_at": "2026-12-08T10:10:00.000Z", "party_size": 1, "max_size": 8});
        assert_eq!(names(&test.get(json!({"type": "PartyInviteReceived", "invite": invite("1", "bob", "me")}))), ["Notice(Invited(Invite"]);
        test.get(json!({"type": "PartyInviteReceived", "invite": invite("1", "bob", "me")}));
        assert_eq!(test.0.invites.len(), 1);
        assert!(test.get(json!({"type": "PartyInviteUpdated", "invite_id": "1", "status": "cancelled"})).is_empty() && test.0.invites.is_empty());
        test.get(json!({"type": "PartyInviteSent", "invite": invite("2", "me", "bob")}));
        let events = test.get(json!({"type": "PartyInviteUpdated", "invite_id": "2", "status": "declined"}));
        assert!(matches!(&events[..], [Event::Notice(Notice::InviteDeclined(p))] if p.name == "bob") && test.0.sent_invites.is_empty());
    }

    #[test]
    fn messages_between_friends() {
        let mut test = connected();
        let message = |id: i64, from: &str, to: &str| json!({"type": "FriendMessage", "from": {"id": format!("elyby:{from}"), "name": from},
            "message": {"id": id, "from": format!("elyby:{from}"), "to": format!("elyby:{to}"), "text": "yo", "at": "2026-12-08T10:00:00.000Z"}});
        assert!(matches!(&test.get(message(1, "bob", "me"))[..], [Event::Message { from, .. }] if from.name == "bob"));
        test.get(message(2, "bob", "me"));
        // sent from another launcher of yours
        assert!(test.get(message(3, "me", "bob")).is_empty());
        assert_eq!((test.0.unread(), test.0.threads["elyby:bob"].messages.len()), (2, 3));
        test.get(json!({"type": "FriendStateChanged", "player": person("bob")}));
        assert_eq!(test.0.unread(), 2);
        test.get(json!({"type": "FriendMessagesRead", "player": "elyby:bob"}));
        assert_eq!(test.0.unread(), 0);
        test.get(json!({"type": "FriendRemoved", "player": "elyby:bob"}));
        assert!(!test.0.is_friend("elyby:bob"));
    }

    #[test]
    fn a_party_that_ended_while_away() {
        let mut test = connected();
        test.get(json!({"type": "PartyUpdated", "party": party("me", &["me"])}));
        let events = test.get(json!({"type": "Hello", "me": person("me"), "badge": null, "party": null}));
        assert_eq!(events, [Notice::PartyGone.into()]);
        assert!(test.get(json!({"type": "Tomorrow", "x": 1})).is_empty());
    }
}
