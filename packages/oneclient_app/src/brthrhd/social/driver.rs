//! Brings what the party server tells into the window

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use brthrhd::party::{Client, Event, LaunchRequest, Notice, Person, View};
use brthrhd::settings::FollowLeader;
use chrono::Utc;
use freya::prelude::*;
use oneclient_events::{Choice, Prompt};
use tokio::sync::broadcast::error::RecvError;

use super::toasts::{Act, Toast};
use super::{Happened, PlayOffer, Social, Tab, Target, matching, use_social};
use crate::Actions;
use crate::brthrhd::desktop;
use crate::hooks::use_dispatch;
use crate::i18n::{t, tf};
use crate::platform;

fn settings() -> brthrhd::settings::Party {
    crate::launcher::state().map(|state| state.settings.read().brthrhd.party.clone()).unwrap_or_default()
}

async fn when_ready() -> Client {
    loop {
        if let Some(client) = super::client() {
            return client;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[derive(PartialEq)]
pub struct SocialDriver;

impl Component for SocialDriver {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let actions = use_dispatch();
        use_hook(move || {
            spawn(async move {
                let client = when_ready().await;
                let mut view = client.view();
                let mut hosts = Vec::new();
                loop {
                    let now = Rc::new(view.borrow_and_update().clone());
                    social.changed(&now, &mut hosts);
                    if view.changed().await.is_err() {
                        return;
                    }
                }
            });
            spawn(async move {
                let client = when_ready().await;
                let mut events = client.events();
                loop {
                    match events.recv().await {
                        Ok(event) => social.happens(event, &actions),
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return,
                    }
                }
            });
        });
        // the friends of somebody who isn't there anymore
        let talking = social.talking.read().clone();
        let view = social.view();
        use_side_effect_with_deps(&(talking, view.friends.list.len()), move |(talking, _)| {
            if let Some(friend) = talking
                && social.now().is_connected()
                && !social.now().is_friend(friend)
            {
                let mut talking = social.talking;
                talking.set(None);
            }
        });
        rect()
    }
}

impl Social {
    fn changed(mut self, now: &Rc<View>, hosts: &mut Vec<String>) {
        let before = self.now();
        let party = |view: &View| view.party.as_ref().map(|p| p.id.clone());
        if party(&before) != party(now) {
            self.happened.write().clear();
            self.unread_chat.set(0);
            self.inviting.set_if_modified(false);
        }
        self.view.set_if_modified(Rc::clone(now));

        let ids = |people: &[Person]| people.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        self.drop_answered("invite:", &now.invites.iter().map(|i| i.id.clone()).collect::<Vec<_>>());
        self.drop_answered("friend:", &ids(&now.friends.incoming));

        // somebody of the party opened their world
        let members = now.party.iter().flat_map(|p| &p.members).filter(|m| m.id != now.me.id);
        let hosting: Vec<&Person> = members.filter(|m| m.world().is_some()).collect();
        for host in hosting.iter().filter(|h| !hosts.contains(&h.id)) {
            self.pop(
                Toast::new(tf("brthrhd.social.world_opened", &[&host.name, &host.world().unwrap_or_default()]))
                    .from(host)
                    .key(format!("world:{}", host.id))
                    .act(Act::JoinWorld(Box::new((*host).clone()))),
            );
        }
        *hosts = hosting.into_iter().map(|h| h.id.clone()).collect();
        self.drop_answered("world:", hosts);
    }

    /// A toast that the player can turn off
    fn pop(self, toast: Toast) {
        if settings().toasts {
            self.tell(toast);
        }
    }

    fn note(mut self, text: String) {
        self.happened.write().push(Happened { at: Utc::now(), text });
    }

    fn happens(mut self, event: Event, actions: &Actions) {
        match event {
            Event::Notice(notice) => self.notice(notice),
            Event::Chat(line) => {
                let shown = (*self.open.peek() || *self.docked.peek()) && *self.tab.peek() == Tab::Chat;
                if line.from.id != self.now().me.id && !shown {
                    let unread = *self.unread_chat.peek() + 1;
                    self.unread_chat.set(unread);
                    self.pop(Toast::new(line.from.name.clone()).body(line.text).from(&line.from).key("chat"));
                }
            }
            Event::Message { from, message } => self.message(&from, &message.text),
            Event::Launch(request) => {
                let actions = actions.clone();
                spawn_global(async move { self.follow(request, actions).await });
            }
            Event::Badge { .. } | Event::JoinedServer { .. } | Event::GameTicket(_) => {}
        }
    }

    fn message(self, from: &Person, text: &str) {
        if platform::is_focused() {
            if self.is_reading(&from.id) {
                let id = from.id.clone();
                self.order(|client| async move { client.mark_read(&id).await });
            } else {
                let short: String = text.chars().take(160).collect();
                self.pop(
                    Toast::new(from.name.clone())
                        .body(short)
                        .from(from)
                        .key(format!("message:{}", from.id))
                        .act(Act::Talk(from.id.clone())),
                );
            }
            return;
        }
        if !settings().message_desktop {
            return;
        }
        let clicked = Arc::new(AtomicBool::new(false));
        let told = Arc::clone(&clicked);
        let short: String = text.chars().take(200).collect();
        desktop::notify(from.name.clone(), short, move || told.store(true, Ordering::Release));
        let id = from.id.clone();
        spawn_global(async move {
            // a click comes from another thread, and may never come
            for _ in 0..600 {
                tokio::time::sleep(Duration::from_millis(200)).await;
                if clicked.load(Ordering::Acquire) {
                    platform::focus_window();
                    self.talk_to(&id);
                    return;
                }
            }
        });
    }

    fn notice(self, notice: Notice) {
        let say = |title: String| Toast::new(title);
        let named = |key: &'static str, name: &str| Toast::new(tf(key, &[&name]));
        let toast = match notice {
            Notice::JoinedParty(p) => {
                self.note(tf("brthrhd.social.notice.joined", &[&p.name]));
                named("brthrhd.social.notice.joined", &p.name).from(&p)
            }
            Notice::LeftParty(p) => {
                self.note(tf("brthrhd.social.notice.left", &[&p.name]));
                named("brthrhd.social.notice.left", &p.name).from(&p)
            }
            Notice::NewLeader(p) => {
                self.note(tf("brthrhd.social.notice.leader", &[&p.name]));
                named("brthrhd.social.notice.leader", &p.name).from(&p)
            }
            Notice::YouLead => {
                self.note(t("brthrhd.social.notice.you_lead").to_owned());
                say(t("brthrhd.social.notice.you_lead").to_owned()).body(t("brthrhd.social.notice.you_lead.body"))
            }
            Notice::PartyCreated => say(t("brthrhd.social.notice.created").to_owned())
                .body(t("brthrhd.social.notice.created.body"))
                .act(Act::InvitePlayers),
            Notice::YouJoined(leader) => named("brthrhd.social.notice.you_joined", &leader),
            Notice::YouLeft => say(t("brthrhd.social.notice.you_left").to_owned()),
            Notice::Kicked => say(t("brthrhd.social.notice.kicked").to_owned()),
            Notice::Disbanded(true) => say(t("brthrhd.social.notice.disbanded").to_owned()),
            Notice::Disbanded(false) => {
                say(t("brthrhd.social.notice.disbanded").to_owned()).body(t("brthrhd.social.notice.disbanded.body"))
            }
            Notice::PartyGone => {
                say(t("brthrhd.social.notice.gone").to_owned()).body(t("brthrhd.social.notice.gone.body"))
            }
            Notice::Invited(invite) => named("brthrhd.social.notice.invited", &invite.sender.name)
                .from(&invite.sender)
                .key(format!("invite:{}", invite.id))
                .act(Act::JoinParty(invite.id.clone()))
                .act(Act::DeclineInvite(invite.id)),
            Notice::InviteSent(p) => named("brthrhd.social.notice.invite_sent", &p.name).from(&p),
            Notice::InviteDeclined(p) => named("brthrhd.social.notice.invite_declined", &p.name).from(&p),
            Notice::InviteCancelled(p) => named("brthrhd.social.notice.invite_cancelled", &p.name).from(&p),
            Notice::Removed(p) => named("brthrhd.social.notice.removed", &p.name).from(&p),
            Notice::FriendRequest(p) => named("brthrhd.social.notice.friend_request", &p.name)
                .from(&p)
                .key(format!("friend:{}", p.id))
                .act(Act::AcceptFriend(p.id.clone()))
                .act(Act::DeclineFriend(p.id)),
            Notice::RequestSent(p) => named("brthrhd.social.notice.request_sent", &p.name).from(&p),
            Notice::FriendAdded(p) => named("brthrhd.social.notice.friends", &p.name).from(&p),
            Notice::JoiningWorld(p) => named("brthrhd.social.notice.joining_world", &p.name).from(&p),
            Notice::WorldOpen(only_party) => say(
                t(if only_party { "brthrhd.social.notice.world_party" } else { "brthrhd.social.notice.world_friends" })
                    .to_owned(),
            )
            .body(t("brthrhd.social.notice.world.body")),
            Notice::NoDirect(why) => {
                say(t("brthrhd.social.notice.no_direct").to_owned()).body(tf("brthrhd.social.notice.no_direct.body", &[&why]))
            }
            Notice::LaunchSent => say(t("brthrhd.social.notice.launch_sent").to_owned()),
            Notice::Tunnel(why) => say(t("brthrhd.social.notice.tunnel").to_owned()).body(why),
        };
        self.pop(toast);
    }

    /// The leader goes to play
    async fn follow(self, request: LaunchRequest, actions: Actions) {
        #[derive(Clone, Copy)]
        enum Answer {
            Join,
            Choose,
        }

        let name = request.by.name.clone();
        let what = if request.playing.is_empty() { "Minecraft".to_owned() } else { request.playing.describe() };
        let line = match (&request.world, &request.server) {
            (Some((_, world)), _) if !world.is_empty() => tf("brthrhd.social.follow.in_world", &[&name, &what, world]),
            (_, Some(server)) => tf("brthrhd.social.follow.on_server", &[&name, &what, server]),
            _ => tf("brthrhd.social.follow.plays", &[&name, &what]),
        };
        let target = match (request.world, request.server) {
            (Some((host, _)), _) => Target::World { host, name: name.clone() },
            (None, Some(server)) => Target::Server(server),
            (None, None) => Target::Menu,
        };
        let clusters = match crate::launcher::state() {
            Ok(state) => state.clusters.list().await.unwrap_or_default(),
            Err(_) => return,
        };
        let fits = matching(&request.playing, &clusters);
        match (settings().follow_leader, fits) {
            (FollowLeader::Ignore, _) => self.tell(Toast::new(line).from(&request.by)),
            (FollowLeader::Auto, Some(fits)) => {
                self.tell(Toast::new(line).body(t("brthrhd.social.follow.coming")).from(&request.by));
                self.play(&actions, fits, target, false);
            }
            _ => {
                platform::attention();
                let mine = fits.and_then(|id| clusters.iter().find(|c| c.id == id)).map(|c| c.name.clone());
                let body = match &mine {
                    Some(mine) => format!("{line}\n\n{}", tf("brthrhd.social.follow.with", &[mine])),
                    None => format!("{line}\n\n{}", t("brthrhd.social.follow.nothing_fits")),
                };
                let mut prompt = Prompt::new(t("brthrhd.social.follow.title"), body);
                if mine.is_some() {
                    prompt = prompt.option(Choice::primary("join", t("brthrhd.social.follow.join")), Answer::Join);
                }
                let prompt = prompt
                    .option(Choice::new("choose", t("brthrhd.social.follow.choose")), Answer::Choose)
                    .dismiss(t("brthrhd.social.not_now"));
                match (actions.events().ask(prompt).await.ok().flatten().map(|a| a.value), fits) {
                    (Some(Answer::Join), Some(fits)) => self.play(&actions, fits, target, false),
                    (Some(_), selected) => self.offer(PlayOffer {
                        title: tf("brthrhd.social.join.title", &[&name]),
                        subtitle: line,
                        selected,
                        target,
                    }),
                    (None, _) => {}
                }
            }
        }
    }
}
