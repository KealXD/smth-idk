//! What friends and the party want from you, at the upper right

use std::time::Duration;

use brthrhd::party::Person;
use freya::prelude::*;

use super::people::Face;
use super::{Social, use_social};
use crate::components::{Button, Icon, IconType, OVERLAY_MAX_LEVEL};
use crate::i18n::t;
use crate::theme::{self, colors, text_size};
use crate::ui::border_all_color;

pub(super) const MOST: usize = 4;
const WIDTH: f32 = 330.;

/// What a button on a toast does
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    JoinParty(String),
    DeclineInvite(String),
    AcceptFriend(String),
    DeclineFriend(String),
    InvitePlayers,
    Talk(String),
    JoinWorld(Box<Person>),
}

impl Act {
    const fn label(&self) -> &'static str {
        match self {
            Self::JoinParty(_) => "brthrhd.social.act.join",
            Self::DeclineInvite(_) => "brthrhd.social.act.decline",
            Self::AcceptFriend(_) => "brthrhd.social.act.accept",
            Self::DeclineFriend(_) => "brthrhd.social.act.ignore",
            Self::InvitePlayers => "brthrhd.social.act.invite_players",
            Self::Talk(_) => "brthrhd.social.act.reply",
            Self::JoinWorld(_) => "brthrhd.social.act.join_world",
        }
    }

    pub fn run(self, mut social: Social) {
        match self {
            Self::JoinParty(id) => super::panel::accept_invite(social, id),
            Self::DeclineInvite(id) => social.order(|c| async move { c.decline_invite(&id).await }),
            Self::AcceptFriend(id) => social.order(|c| async move { c.accept_friend(&id).await }),
            Self::DeclineFriend(id) => social.order(|c| async move { c.decline_friend(&id).await }),
            Self::InvitePlayers => social.inviting.set(true),
            Self::Talk(id) => social.talk_to(&id),
            Self::JoinWorld(person) => social.join_world(&person),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    id: uuid::Uuid,
    /// A newer one with the same key takes its place
    pub key: String,
    title: String,
    body: String,
    face: Option<Person>,
    acts: Vec<Act>,
}

impl Toast {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            key: String::new(),
            title: title.into(),
            body: String::new(),
            face: None,
            acts: Vec::new(),
        }
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub fn from(mut self, person: &Person) -> Self {
        self.face = Some(person.clone());
        self
    }

    pub fn act(mut self, act: Act) -> Self {
        self.acts.push(act);
        self
    }

    fn stays(&self) -> Duration {
        Duration::from_secs(if self.acts.is_empty() { 6 } else { 16 })
    }
}

impl Social {
    fn drop_toast(mut self, id: uuid::Uuid) {
        self.toasts.write().retain(|t| t.id != id);
    }

    /// Drops the toasts whose keys start like this and aren't among those that still matter
    pub(super) fn drop_answered(mut self, kind: &str, open: &[String]) {
        let answered = |t: &Toast| t.key.strip_prefix(kind).is_some_and(|id| !open.iter().any(|o| o == id));
        if self.toasts.peek().iter().any(answered) {
            self.toasts.write().retain(|t| !answered(t));
        }
    }
}

#[derive(PartialEq)]
pub struct PartyToasts;

impl Component for PartyToasts {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        crate::brthrhd::lobby::use_docked_panel();
        let toasts = social.toasts.read().clone();
        if toasts.is_empty() {
            return rect().into_element();
        }
        let right = if *social.open.read() { super::panel::WIDTH + 28. } else { 24_f32.max(*social.beside.read()) };
        rect()
            .vertical()
            .spacing(8.)
            .position(Position::new_global().top(theme::NAVBAR_HEIGHT_PX + 6.).right(right))
            .layer(Layer::OverlayLevel(OVERLAY_MAX_LEVEL))
            .children(toasts.into_iter().map(|toast| {
                let id = toast.id;
                Card { toast, key: DiffKey::None }.key(id).into_element()
            }))
            .into_element()
    }
}

#[derive(PartialEq)]
struct Card {
    toast: Toast,
    key: DiffKey,
}

impl KeyExt for Card {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for Card {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let id = self.toast.id;
        let mut hovered = use_state(|| false);
        let stays = self.toast.stays();
        use_hook(move || {
            spawn(async move {
                tokio::time::sleep(stays).await;
                while *hovered.peek() {
                    tokio::time::sleep(Duration::from_millis(700)).await;
                }
                social.drop_toast(id);
            });
        });
        let toast = &self.toast;
        rect()
            .horizontal()
            .width(Size::px(WIDTH))
            .content(Content::Flex)
            .spacing(10.)
            .padding(Gaps::new(12., 10., 12., 12.))
            .corner_radius(theme::rounded(12.))
            .background(colors::page())
            .border(border_all_color(1., colors::component_border()))
            .on_pointer_enter(move |_| hovered.set(true))
            .on_pointer_leave(move |_| hovered.set(false))
            .maybe_child(toast.face.clone().map(|person| Face { person, size: 28., dot: false }))
            .child(
                rect()
                    .vertical()
                    .width(Size::flex(1.))
                    .spacing(4.)
                    .child(
                        label()
                            .text(toast.title.clone())
                            .font_size(text_size(13.))
                            .font_weight(FontWeight::SEMI_BOLD)
                            .color(colors::fg_primary()),
                    )
                    .maybe_child((!toast.body.is_empty()).then(|| {
                        label()
                            .text(toast.body.clone())
                            .max_lines(4)
                            .text_overflow(TextOverflow::Ellipsis)
                            .font_size(text_size(12.))
                            .color(colors::fg_secondary())
                    }))
                    .maybe_child((!toast.acts.is_empty()).then(|| {
                        rect().horizontal().spacing(8.).margin(Gaps::new(4., 0., 0., 0.)).children(
                            toast.acts.iter().enumerate().map(|(n, act)| {
                                let act = act.clone();
                                let button = Button::new().small();
                                let button = if n == 0 { button.primary() } else { button.secondary() };
                                button
                                    .text(t(act.label()))
                                    .on_press(move |_| {
                                        act.clone().run(social);
                                        social.drop_toast(id);
                                    })
                                    .into_element()
                            }),
                        )
                    })),
            )
            .child(
                Button::new()
                    .ghost()
                    .icon()
                    .small()
                    .alt(t("oneclient.common.dismiss"))
                    .on_press(move |_| social.drop_toast(id))
                    .child(Icon::new(IconType::XClose).size(13.).color(colors::fg_secondary())),
            )
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
