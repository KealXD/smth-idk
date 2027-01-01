//! Party, friends and messages, at the side of the lobby or over any page

use brthrhd::party::{Invite, Person, Status, View};
use freya::prelude::*;
use freya::router::RouterContext;

use super::chat::{Conversation, PartyChat};
use super::people::Face;
use super::{Social, Tab, doing, use_social};
use crate::Route;
use crate::components::{
    Button, ContextMenu, Icon, IconType, Pressable, ScrollArea, TabBar, TabItem, TextInput, popup_surface,
};
use crate::i18n::{t, tf};
use crate::theme::{self, colors, rounded, text_size};
use crate::ui::border_all_color;
use crate::view::app::settings::confirm_dialog;

pub(super) const WIDTH: f32 = 348.;
const EDGE: f32 = 12.;

/// Joins, after asking if there's a party to leave for it
pub(super) fn accept_invite(social: Social, id: String) {
    let view = social.now();
    if view.party.is_none() {
        social.order(|c| async move { c.accept_invite(&id).await });
        return;
    }
    let from = view.invites.iter().find(|i| i.id == id).map(|i| i.sender.name.clone()).unwrap_or_default();
    let Ok(state) = crate::launcher::state() else { return };
    spawn_global(async move {
        let prompt = oneclient_events::Prompt::new(
            t("brthrhd.social.switch.title"),
            tf("brthrhd.social.switch.body", &[&from]),
        )
        .option(oneclient_events::Choice::primary("switch", t("brthrhd.social.switch.confirm")), ())
        .dismiss(t("oneclient.common.cancel"));
        if matches!(state.services.events.ask(prompt).await, Ok(Some(_))) {
            social.order(|c| async move { c.accept_invite(&id).await });
        }
    });
}

/// The panel over any page
#[derive(PartialEq)]
pub struct SocialDrawer;

impl Component for SocialDrawer {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let open = *social.open.read() && !*social.docked.read();
        let height = Platform::get().current_window().root_size.read().height - theme::NAVBAR_HEIGHT_PX - EDGE;
        if !open {
            return rect().into_element();
        }
        crate::components::OverlayPopup::new()
            .position(Position::new_global().top(theme::NAVBAR_HEIGHT_PX).right(EDGE))
            .on_close(move |()| {
                let mut open = social.open;
                open.set(false);
            })
            .child(
                popup_surface()
                    .width(Size::px(WIDTH))
                    .height(Size::px(height.max(0.)))
                    .overflow(Overflow::Clip)
                    .child(SocialPanel),
            )
            .into_element()
    }
}

/// Opens the panel from the bar at the top
#[derive(PartialEq)]
pub struct SocialButton {
    pub ink: Option<Color>,
}

impl Component for SocialButton {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let view = social.view();
        let waiting = view.unread() as usize + view.friends.incoming.len() + view.invites.len();
        let docked = *social.docked.read();
        crate::components::navbar_button(self.ink)
            .tooltip(t("brthrhd.social.title"))
            // the count hangs over the edge
            .overflow(Overflow::None)
            .on_press(move |_| {
                let Social { mut open, .. } = social;
                let now = *open.peek();
                open.set(!now && !docked);
            })
            .child(
                rect()
                    .child(Icon::new(IconType::Users01).size(18.))
                    .maybe_child((waiting > 0).then(|| {
                        rect()
                            .position(Position::new_absolute().right(-7.).top(-6.))
                            .height(Size::px(14.))
                            .min_width(Size::px(14.))
                            .padding(Gaps::new_symmetric(0., 3.))
                            .center()
                            .corner_radius(7.)
                            .background(colors::brand())
                            .child(label().text(waiting.min(99).to_string()).font_size(9.).color(colors::on_brand()))
                    })),
            )
    }
}

/// Something to confirm before it happens
#[derive(Clone, PartialEq)]
enum Sure {
    Leave,
    Disband,
    Kick(Person),
    Lead(Person),
    Unfriend(Person),
}

#[derive(Clone, PartialEq)]
struct Menu {
    at: (f32, f32),
    person: Option<Person>,
}

#[derive(PartialEq)]
pub struct SocialPanel;

impl Component for SocialPanel {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let view = social.view();
        let tab = *social.tab.read();
        let talking = social.talking.read().clone();
        let mut sure = use_state(|| None::<Sure>);
        let mut menu = use_state(|| None::<Menu>);
        let mut chat_unread = social.unread_chat;

        use_side_effect_with_deps(&(tab, *chat_unread.read()), move |(tab, unread)| {
            if *tab == Tab::Chat && *unread > 0 {
                chat_unread.set(0);
            }
        });

        let body = if !view.is_connected() {
            offline(&view).into_element()
        } else {
            match (tab, talking.and_then(|id| view.friends.list.iter().find(|f| f.id == id))) {
                (Tab::Party, _) => party_tab(social, &view, sure, menu).into_element(),
                (Tab::Friends, Some(friend)) => Conversation { friend: friend.clone() }.into_element(),
                (Tab::Friends, None) => FriendsTab { menu }.into_element(),
                (Tab::Chat, _) => PartyChat.into_element(),
            }
        };

        rect()
            .vertical()
            .width(Size::fill())
            .height(Size::fill())
            .content(Content::Flex)
            .child(header(&view))
            .maybe_child(view.is_connected().then(|| tabs(social, &view, tab)))
            .child(rect().width(Size::fill()).height(Size::flex(1.)).child(body))
            .maybe_child(menu.read().clone().map(|open| {
                person_menu(social, &view, open, sure).on_close(move |()| menu.set(None))
            }))
            .maybe_child(sure.read().clone().map(|what| {
                let (title, body, confirm) = question(&view, &what);
                confirm_dialog(
                    title,
                    body,
                    confirm,
                    (move |()| sure.set(None)).into(),
                    (move |()| {
                        sure.set(None);
                        what.clone().go(social);
                    })
                    .into(),
                )
            }))
    }
}

impl Sure {
    fn go(self, social: Social) {
        match self {
            Self::Leave => social.order(|c| async move { c.leave_party().await }),
            Self::Disband => social.order(|c| async move { c.disband_party().await }),
            Self::Kick(p) => social.order(|c| async move { c.kick(&p.id).await }),
            Self::Lead(p) => social.order(|c| async move { c.make_leader(&p.id).await }),
            Self::Unfriend(p) => social.order(|c| async move { c.remove_friend(&p.id).await }),
        }
    }
}

fn question(view: &View, what: &Sure) -> (String, String, &'static str) {
    let text = |key: &'static str| t(key).to_owned();
    match what {
        Sure::Leave => {
            let party = view.party.as_ref();
            let body = if party.is_none_or(|p| p.members.len() <= 1) {
                text("brthrhd.social.leave.alone")
            } else if view.is_leader() {
                let next = party.and_then(|p| p.members.iter().find(|m| m.id != view.me.id && m.online));
                let next = next.or_else(|| party.and_then(|p| p.members.iter().find(|m| m.id != view.me.id)));
                tf("brthrhd.social.leave.leader", &[&next.map(|n| n.name.as_str()).unwrap_or_default()])
            } else {
                let leader = party.and_then(|p| p.leading()).map(|l| l.name.as_str()).unwrap_or_default();
                tf("brthrhd.social.leave.member", &[&leader])
            };
            (text("brthrhd.social.leave.title"), body, t("brthrhd.social.leave.confirm"))
        }
        Sure::Disband => (
            text("brthrhd.social.disband.title"),
            text("brthrhd.social.disband.body"),
            t("brthrhd.social.disband.confirm"),
        ),
        Sure::Kick(p) => (
            tf("brthrhd.social.kick.title", &[&p.name]),
            text("brthrhd.social.kick.body"),
            t("brthrhd.social.kick.confirm"),
        ),
        Sure::Lead(p) => (
            tf("brthrhd.social.lead.title", &[&p.name]),
            text("brthrhd.social.lead.body"),
            t("brthrhd.social.lead.confirm"),
        ),
        Sure::Unfriend(p) => (
            tf("brthrhd.social.unfriend.title", &[&p.name]),
            text("brthrhd.social.unfriend.body"),
            t("brthrhd.social.unfriend.confirm"),
        ),
    }
}

fn header(view: &View) -> Rect {
    let (colour, status) = match &view.status {
        Status::Connected => (colors::success(), t("brthrhd.social.status.connected")),
        Status::Connecting => (Color::from_rgb(234, 179, 8), t("brthrhd.social.status.connecting")),
        Status::Failed(_) => (colors::danger(), t("brthrhd.social.status.failed")),
        Status::Off => (colors::fg_secondary(), t("brthrhd.social.status.off")),
    };
    rect()
        .horizontal()
        .width(Size::fill())
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(8.)
        .padding(Gaps::new(12., 12., 6., 16.))
        .child(
            label()
                .text(t("brthrhd.social.title"))
                .font_size(text_size(15.))
                .font_weight(FontWeight::SEMI_BOLD)
                .color(colors::fg_primary()),
        )
        .child(rect().width(Size::px(8.)).height(Size::px(8.)).corner_radius(4.).background(colour))
        .child(
            label()
                .text(status)
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .width(Size::flex(1.))
                .font_size(text_size(12.))
                .color(colors::fg_secondary()),
        )
        .child(
            Button::new()
                .ghost()
                .icon()
                .small()
                .tooltip(t("brthrhd.social.reconnect"))
                .on_press(|_| {
                    if let Some(client) = super::client() {
                        client.connect();
                    }
                })
                .child(Icon::new(IconType::RefreshCw01).size(14.).color(colors::fg_secondary())),
        )
        .child(
            Button::new()
                .ghost()
                .icon()
                .small()
                .tooltip(t("brthrhd.settings.tab.party"))
                .on_press(|_| {
                    let _ = RouterContext::get().push(Route::SettingsParty {});
                })
                .child(Icon::new(IconType::Settings04).size(14.).color(colors::fg_secondary())),
        )
}

fn tabs(social: Social, view: &View, current: Tab) -> Element {
    let pick = move |tab: Tab| {
        move |_| {
            let Social { tab: mut now, mut talking, .. } = social;
            now.set(tab);
            talking.set(None);
        }
    };
    let party = view.party.as_ref().map(|p| format!("{}/{}", p.members.len(), p.max_size));
    let online = view.friends.list.iter().filter(|f| f.online).count();
    let waiting = view.friends.incoming.len() + view.unread() as usize;
    let friends = if waiting > 0 {
        tf("brthrhd.social.tab.new", &[&waiting])
    } else {
        format!("{online}/{}", view.friends.list.len())
    };
    let chat = *social.unread_chat.read();
    let mut party_item = TabItem::new(t("brthrhd.social.tab.party"), current == Tab::Party).on_press(pick(Tab::Party));
    if !view.invites.is_empty() {
        party_item = party_item.count_text(tf("brthrhd.social.tab.new", &[&view.invites.len()]));
    } else if let Some(party) = party {
        party_item = party_item.count_text(party);
    }
    let mut chat_item = TabItem::new(t("brthrhd.social.tab.chat"), current == Tab::Chat).on_press(pick(Tab::Chat));
    if chat > 0 {
        chat_item = chat_item.count_text(chat.to_string());
    }
    rect()
        .width(Size::fill())
        .padding(Gaps::new(0., 12., 8., 16.))
        .child(TabBar::new().width(Size::fill()).height(Size::px(30.)).font_size(12.5).tabs([
            party_item,
            TabItem::new(t("brthrhd.social.tab.friends"), current == Tab::Friends)
                .count_text(friends)
                .on_press(pick(Tab::Friends)),
            chat_item,
        ]))
        .into_element()
}

pub(super) fn empty(title: &str, text: &str) -> Rect {
    rect()
        .vertical()
        .width(Size::fill())
        .padding(Gaps::new(28., 24., 16., 24.))
        .cross_align(Alignment::Center)
        .spacing(8.)
        .child(
            label()
                .text(title.to_owned())
                .width(Size::fill())
                .text_align(TextAlign::Center)
                .font_size(text_size(14.))
                .font_weight(FontWeight::SEMI_BOLD)
                .color(colors::fg_primary()),
        )
        .child(
            label()
                .text(text.to_owned())
                .width(Size::fill())
                .text_align(TextAlign::Center)
                .font_size(text_size(12.5))
                .color(colors::fg_secondary()),
        )
}

fn offline(view: &View) -> Rect {
    let connect = |text: &'static str| {
        Button::new()
            .primary()
            .on_press(|_| {
                if let Some(client) = super::client() {
                    client.connect();
                }
            })
            .text(t(text))
    };
    match &view.status {
        Status::Failed(why) => empty(t("brthrhd.social.offline.failed"), why).child(connect("brthrhd.social.offline.again")),
        Status::Connecting => empty(t("brthrhd.social.status.connecting"), t("brthrhd.social.offline.wait")),
        _ => empty(t("brthrhd.social.offline.title"), t("brthrhd.social.offline.body"))
            .child(connect("brthrhd.social.offline.connect")),
    }
}

fn heading(text: String) -> Label {
    label()
        .text(text)
        .font_size(text_size(11.))
        .font_weight(FontWeight::SEMI_BOLD)
        .color(colors::fg_secondary())
        .margin(Gaps::new(8., 0., 0., 4.))
}

fn row(person: &Person, line: String, tag: Option<&'static str>) -> Rect {
    rect()
        .horizontal()
        .width(Size::fill())
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(10.)
        .padding(Gaps::new_symmetric(8., 10.))
        .corner_radius(rounded(10.))
        .background(colors::component_bg())
        .child(Face { person: person.clone(), size: 32., dot: true })
        .child(
            rect()
                .vertical()
                .width(Size::flex(1.))
                .spacing(1.)
                .child(
                    rect()
                        .horizontal()
                        .width(Size::fill())
                        .content(Content::Flex)
                        .cross_align(Alignment::Center)
                        .spacing(6.)
                        .child(
                            label()
                                .text(person.name.clone())
                                .max_lines(1)
                                .text_overflow(TextOverflow::Ellipsis)
                                .font_size(text_size(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .color(colors::fg_primary()),
                        )
                        .maybe_child(tag.map(|tag| {
                            rect()
                                .padding(Gaps::new_symmetric(1., 6.))
                                .corner_radius(rounded(6.))
                                .border(border_all_color(1., colors::brand()))
                                .child(label().text(tag).font_size(text_size(10.)).color(colors::brand()))
                        })),
                )
                .child(
                    label()
                        .text(line)
                        .width(Size::fill())
                        .max_lines(1)
                        .text_overflow(TextOverflow::Ellipsis)
                        .font_size(text_size(11.5))
                        .color(colors::fg_secondary()),
                ),
        )
}

fn small(text: &'static str) -> Button {
    Button::new().secondary().small().text(t(text))
}

/// Joins where somebody is, if that's possible
fn join_button(social: Social, person: &Person) -> Option<Button> {
    let person = person.clone();
    if person.world().is_some() {
        Some(small("brthrhd.social.act.join_world").primary().on_press(move |_| social.join_world(&person)))
    } else if person.server().is_some() {
        Some(small("brthrhd.social.act.join").primary().on_press(move |_| social.join_server(&person)))
    } else {
        None
    }
}

fn more_button(mut menu: State<Option<Menu>>, person: Option<Person>) -> Button {
    Button::new()
        .ghost()
        .icon()
        .small()
        .alt(t("brthrhd.social.more"))
        .on_press(move |e: Event<PressEventData>| {
            let at = match e.data() {
                PressEventData::Mouse(m) => (m.global_location.x as f32, m.global_location.y as f32),
                _ => (0., 0.),
            };
            menu.set(Some(Menu { at, person: person.clone() }));
        })
        .child(Icon::new(IconType::DotsVertical).size(14.).color(colors::fg_secondary()))
}

/// "9m", "2h" until then
fn left(until: Option<chrono::DateTime<chrono::Utc>>) -> String {
    let minutes = until.map_or(0, |at| ((at - chrono::Utc::now()).num_seconds().max(0) + 59) / 60);
    if minutes >= 120 { format!("{}h", minutes / 60) } else { format!("{minutes}m") }
}

fn list(children: Vec<Element>) -> ScrollArea {
    ScrollArea::new()
        .width(Size::fill())
        .height(Size::fill())
        .padding(Gaps::new(0., 12., 12., 12.))
        .spacing(6.)
        .auto_hide_scrollbar()
        .children(children)
}

fn party_tab(social: Social, view: &View, mut sure: State<Option<Sure>>, menu: State<Option<Menu>>) -> Rect {
    let mut rows: Vec<Element> = Vec::new();
    if !view.invites.is_empty() {
        rows.push(heading(t("brthrhd.social.invites").to_owned()).into_element());
        rows.extend(view.invites.iter().map(|invite| invite_row(social, invite)));
    }
    let Some(party) = &view.party else {
        rows.push(
            empty(t("brthrhd.social.no_party.title"), t("brthrhd.social.no_party.body"))
                .child(
                    Button::new()
                        .primary()
                        .on_press(move |_| social.order(|c| async move { c.create_party().await }))
                        .child(Icon::new(IconType::Plus).size(14.))
                        .text(t("brthrhd.social.no_party.create")),
                )
                .into_element(),
        );
        return rect().width(Size::fill()).height(Size::fill()).child(list(rows));
    };

    let leading = view.is_leader();
    let online = party.members.iter().filter(|m| m.online).count();
    let title = if leading {
        t("brthrhd.social.party.mine").to_owned()
    } else {
        tf("brthrhd.social.party.of", &[&party.leading().map(|l| l.name.as_str()).unwrap_or_default()])
    };
    rows.push(
        rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .child(
                rect()
                    .vertical()
                    .width(Size::flex(1.))
                    .child(
                        label()
                            .text(title)
                            .font_size(text_size(14.))
                            .font_weight(FontWeight::SEMI_BOLD)
                            .color(colors::fg_primary()),
                    )
                    .child(
                        label()
                            .text(tf("brthrhd.social.party.count", &[&party.members.len(), &party.max_size, &online]))
                            .font_size(text_size(11.5))
                            .color(colors::fg_secondary()),
                    ),
            )
            .maybe_child(leading.then(|| more_button(menu, None)))
            .into_element(),
    );

    let mut members: Vec<&Person> = party.members.iter().collect();
    members.sort_by_key(|m| (m.id != view.me.id, m.id != party.leader, !m.online));
    for member in members {
        let me = member.id == view.me.id;
        let tag = if me {
            Some(t("brthrhd.social.tag.you"))
        } else {
            (member.id == party.leader).then(|| t("brthrhd.social.tag.leader"))
        };
        rows.push(
            row(member, doing(member), tag)
                .maybe_child((!me).then(|| join_button(social, member)).flatten())
                .maybe_child((!me).then(|| more_button(menu, Some(member.clone()))))
                .into_element(),
        );
    }

    let may_invite = party.can_invite(&view.me.id);
    for invite in &view.sent_invites {
        let mine = invite.sender.id == view.me.id;
        let by = if mine {
            tf("brthrhd.social.pending.by_you", &[&left(invite.expires_at)])
        } else {
            tf("brthrhd.social.pending.by", &[&invite.sender.name, &left(invite.expires_at)])
        };
        let id = invite.id.clone();
        rows.push(
            row(&invite.recipient, by, None)
                .opacity(0.75)
                .maybe_child((mine || leading).then(|| {
                    small("oneclient.common.cancel").on_press(move |_| {
                        let id = id.clone();
                        social.order(|c| async move { c.cancel_invite(&id).await });
                    })
                }))
                .into_element(),
        );
    }
    if may_invite && !party.is_full() {
        rows.push(
            Pressable::new(
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .height(Size::px(44.))
                    .center()
                    .spacing(8.)
                    .corner_radius(rounded(10.))
                    .border(border_all_color(1., colors::component_border()))
                    .on_press(move |_| {
                        let mut inviting = social.inviting;
                        inviting.set(true);
                    })
                    .child(Icon::new(IconType::Plus).size(14.).color(colors::fg_secondary()))
                    .child(
                        label()
                            .text(t("brthrhd.social.act.invite_players"))
                            .font_size(text_size(12.5))
                            .color(colors::fg_secondary()),
                    ),
            )
            .into_element(),
        );
    }

    rect()
        .vertical()
        .width(Size::fill())
        .height(Size::fill())
        .content(Content::Flex)
        .child(rect().width(Size::fill()).height(Size::flex(1.)).child(list(rows)))
        .child(
            rect()
                .horizontal()
                .width(Size::fill())
                .content(Content::Flex)
                .spacing(8.)
                .padding(Gaps::new(8., 12., 12., 12.))
                .child(
                    small("brthrhd.social.leave.confirm")
                        .width(Size::flex(1.))
                        .on_press(move |_| sure.set(Some(Sure::Leave))),
                )
                .maybe_child(leading.then(|| {
                    Button::new()
                        .danger()
                        .small()
                        .width(Size::flex(1.))
                        .on_press(move |_| sure.set(Some(Sure::Disband)))
                        .text(t("brthrhd.social.disband.confirm"))
                })),
        )
}

fn invite_row(social: Social, invite: &Invite) -> Element {
    let line = tf("brthrhd.social.invite.line", &[&invite.party_size, &8, &left(invite.expires_at)]);
    let (yes, no) = (invite.id.clone(), invite.id.clone());
    rect()
        .vertical()
        .width(Size::fill())
        .corner_radius(rounded(10.))
        .background(colors::component_bg())
        .child(row(&invite.sender, line, None).background(Color::TRANSPARENT))
        .child(
            rect()
                .horizontal()
                .width(Size::fill())
                .content(Content::Flex)
                .spacing(8.)
                .padding(Gaps::new(0., 10., 10., 10.))
                .child(small("brthrhd.social.act.decline").width(Size::flex(1.)).on_press(move |_| {
                    let id = no.clone();
                    social.order(|c| async move { c.decline_invite(&id).await });
                }))
                .child(
                    small("brthrhd.social.act.join")
                        .primary()
                        .width(Size::flex(1.))
                        .on_press(move |_| accept_invite(social, yes.clone())),
                ),
        )
        .into_element()
}

#[derive(PartialEq)]
struct FriendsTab {
    menu: State<Option<Menu>>,
}

impl Component for FriendsTab {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let view = social.view();
        let menu = self.menu;
        let mut name = use_state(String::new);
        let mut add = move |typed: String| {
            let typed = typed.trim().to_owned();
            if typed.is_empty() {
                return;
            }
            name.set(String::new());
            social.order(|c| async move { c.add_friend(&typed).await });
        };

        let mut rows: Vec<Element> = Vec::new();
        let friends = &view.friends;
        if !friends.incoming.is_empty() || !friends.outgoing.is_empty() {
            rows.push(heading(t("brthrhd.social.requests").to_owned()).into_element());
        }
        for person in &friends.incoming {
            let (yes, no) = (person.id.clone(), person.id.clone());
            rows.push(
                row(person, t("brthrhd.social.requests.wants").to_owned(), None)
                    .child(small("brthrhd.social.act.ignore").on_press(move |_| {
                        let id = no.clone();
                        social.order(|c| async move { c.decline_friend(&id).await });
                    }))
                    .child(small("brthrhd.social.act.accept").primary().on_press(move |_| {
                        let id = yes.clone();
                        social.order(|c| async move { c.accept_friend(&id).await });
                    }))
                    .into_element(),
            );
        }
        for person in &friends.outgoing {
            let id = person.id.clone();
            rows.push(
                row(person, t("brthrhd.social.requests.sent").to_owned(), None)
                    .child(small("oneclient.common.cancel").on_press(move |_| {
                        let id = id.clone();
                        social.order(|c| async move { c.decline_friend(&id).await });
                    }))
                    .into_element(),
            );
        }
        if friends.list.is_empty() {
            rows.push(empty(t("brthrhd.social.no_friends.title"), t("brthrhd.social.no_friends.body")).into_element());
        } else if !rows.is_empty() {
            rows.push(heading(t("brthrhd.social.tab.friends").to_owned()).into_element());
        }
        let mut sorted: Vec<&Person> = friends.list.iter().collect();
        sorted.sort_by_key(|f| (f.unread == 0, !f.online, !f.is_playing(), f.name.to_lowercase()));
        rows.extend(sorted.into_iter().map(|friend| friend_row(social, &view, friend, menu)));

        rect()
            .vertical()
            .width(Size::fill())
            .height(Size::fill())
            .content(Content::Flex)
            .child(
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .padding(Gaps::new(0., 12., 8., 16.))
                    .child(
                        TextInput::new(name)
                            .placeholder(t("brthrhd.social.add.placeholder"))
                            .compact()
                            .on_submit(add)
                            .width(Size::flex(1.)),
                    )
                    .child(small("brthrhd.social.add.button").on_press(move |_| {
                        let typed = name.peek().clone(); // on its own: `add` empties the field
                        add(typed);
                    })),
            )
            .child(rect().width(Size::fill()).height(Size::flex(1.)).child(list(rows)))
    }
}

fn friend_row(social: Social, view: &View, friend: &Person, menu: State<Option<Menu>>) -> Element {
    let id = friend.id.clone();
    let action = join_button(social, friend).or_else(|| invite_button(social, view, friend));
    let unread = friend.unread;
    let message = Button::new()
        .ghost()
        .icon()
        .small()
        .alt(t("brthrhd.social.message"))
        .on_press(move |_| social.talk_to(&id))
        .child(Icon::new(IconType::MessageTextSquare01).size(15.).color(if unread > 0 {
            colors::brand()
        } else {
            colors::fg_secondary()
        }));
    row(friend, doing(friend), None)
        .maybe_child(action)
        .child(message)
        .maybe_child((unread > 0).then(|| {
            rect()
                .height(Size::px(16.))
                .min_width(Size::px(16.))
                .padding(Gaps::new_symmetric(0., 5.))
                .center()
                .corner_radius(8.)
                .background(colors::brand())
                .child(label().text(unread.min(99).to_string()).font_size(10.).color(colors::on_brand()))
        }))
        .child(more_button(menu, Some(friend.clone())))
        .into_element()
}

/// Whether an invitation for this one makes sense
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Inviting {
    Can,
    Asked,
    Here,
    Cannot,
}

pub(super) fn inviting(view: &View, person: &Person) -> Inviting {
    match &view.party {
        Some(p) if p.member(&person.id).is_some() => Inviting::Here,
        _ if view.sent_invites.iter().any(|i| i.recipient.id == person.id) => Inviting::Asked,
        Some(p) if p.is_full() || !p.can_invite(&view.me.id) => Inviting::Cannot,
        _ => Inviting::Can,
    }
}

fn invite_button(social: Social, view: &View, friend: &Person) -> Option<Button> {
    let id = friend.id.clone();
    (friend.online && inviting(view, friend) == Inviting::Can).then(|| {
        small("brthrhd.social.act.invite").on_press(move |_| {
            let id = id.clone();
            social.order(|c| async move { c.invite(&id).await });
        })
    })
}

fn person_menu(social: Social, view: &View, menu: Menu, mut sure: State<Option<Sure>>) -> ContextMenu {
    let mut entries = ContextMenu::new(menu.at.0, menu.at.1);
    let Some(person) = menu.person else {
        let only = view.party.as_ref().is_some_and(|p| p.only_leader_invites());
        let icon = if only { IconType::Users01 } else { IconType::Lock01 };
        let text = if only { "brthrhd.social.party.all_invite" } else { "brthrhd.social.party.i_invite" };
        return entries.action(icon, t(text), move |()| {
            social.order(|c| async move { c.only_leader_invites(!only).await });
        });
    };
    entries = entries.title(person.name.clone());
    let friend = view.is_friend(&person.id);
    let member = view.party.as_ref().is_some_and(|p| p.member(&person.id).is_some());
    if friend {
        let id = person.id.clone();
        entries = entries.action(IconType::MessageTextSquare01, t("brthrhd.social.message"), move |()| {
            social.talk_to(&id);
        });
        if inviting(view, &person) == Inviting::Can {
            let id = person.id.clone();
            entries = entries.action(IconType::Plus, t("brthrhd.social.act.invite_party"), move |()| {
                let id = id.clone();
                social.order(|c| async move { c.invite(&id).await });
            });
        }
    } else {
        let name = person.name.clone();
        entries = entries.action(IconType::Users01, t("brthrhd.social.act.add_friend"), move |()| {
            let name = name.clone();
            social.order(|c| async move { c.add_friend(&name).await });
        });
    }
    let name = person.name.clone();
    entries = entries.action(IconType::Copy01, t("brthrhd.social.act.copy_name"), move |()| {
        let _ = freya::text_edit::Clipboard::set(name.clone());
    });
    if member && view.is_leader() {
        let (lead, kick) = (person.clone(), person.clone());
        entries = entries
            .separator()
            .action(IconType::Key01, t("brthrhd.social.lead.confirm"), move |()| sure.set(Some(Sure::Lead(lead.clone()))))
            .danger_action(IconType::LogOut01, t("brthrhd.social.kick.confirm"), move |()| {
                sure.set(Some(Sure::Kick(kick.clone())));
            });
    }
    if friend {
        entries = entries.separator().danger_action(IconType::Trash01, t("brthrhd.social.unfriend.confirm"), move |()| {
            sure.set(Some(Sure::Unfriend(person.clone())));
        });
    }
    entries
}

