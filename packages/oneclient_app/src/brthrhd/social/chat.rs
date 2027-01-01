use brthrhd::party::Person;
use chrono::{DateTime, Local, NaiveDate, Utc};
use freya::prelude::*;

use super::panel::empty;
use super::people::Face;
use super::{doing, use_social};
use crate::components::{Button, Icon, IconType, ScrollArea, TextInput};
use crate::i18n::t;
use crate::theme::{colors, rounded, text_size};

/// What the server takes, in characters
const PARTY_MOST: usize = 300;
const FRIEND_MOST: usize = 500;

fn day_line(day: NaiveDate) -> Element {
    let today = Local::now().date_naive();
    let text = if day == today {
        t("brthrhd.social.chat.today").to_owned()
    } else if today.pred_opt() == Some(day) {
        t("brthrhd.social.chat.yesterday").to_owned()
    } else {
        day.format("%Y-%m-%d").to_string()
    };
    centred(text)
}

fn centred(text: String) -> Element {
    label()
        .text(text)
        .width(Size::fill())
        .text_align(TextAlign::Center)
        .font_size(text_size(11.))
        .color(colors::fg_secondary())
        .margin(Gaps::new(6., 0., 2., 0.))
        .into_element()
}

fn bubble(name: &str, mine: bool, text: &str, at: DateTime<Utc>) -> Element {
    let who = if mine { t("brthrhd.social.chat.you") } else { name };
    rect()
        .vertical()
        .width(Size::fill())
        .cross_align(if mine { Alignment::End } else { Alignment::Start })
        .spacing(2.)
        .child(
            label()
                .text(format!("{who} \u{b7} {}", at.with_timezone(&Local).format("%H:%M")))
                .font_size(text_size(10.5))
                .color(colors::fg_secondary()),
        )
        .child(
            rect()
                .max_width(Size::percent(88.))
                .padding(Gaps::new_symmetric(6., 10.))
                .corner_radius(rounded(10.))
                .background(if mine { colors::brand() } else { colors::component_bg() })
                .child(
                    label()
                        .text(text.to_owned())
                        .font_size(text_size(13.))
                        .color(if mine { colors::on_brand() } else { colors::fg_primary() }),
                ),
        )
        .into_element()
}

/// A line to write in, below what was said
fn writer(draft: State<String>, most: usize, placeholder: &'static str, send: EventHandler<String>) -> Rect {
    let mut draft = draft;
    let submit = move |typed: String| {
        let text: String = typed.trim().chars().take(most).collect();
        if !text.is_empty() {
            draft.set(String::new());
            send.call(text);
        }
    };
    let press = submit.clone();
    rect()
        .horizontal()
        .width(Size::fill())
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(8.)
        .padding(Gaps::new(8., 12., 12., 12.))
        .child(
            TextInput::new(draft)
                .placeholder(placeholder)
                .on_validate(move |input: InputValidator| input.set_valid(input.text().chars().count() <= most))
                .on_submit(submit)
                .width(Size::flex(1.)),
        )
        .child(
            Button::new()
                .primary()
                .icon()
                .alt(t("brthrhd.social.chat.send"))
                .on_press(move |_| {
                    let mut submit = press.clone();
                    let typed = draft.peek().clone(); // on its own: sending empties the field
                    submit(typed);
                })
                .child(Icon::new(IconType::Send01).size(15.)),
        )
}

fn lines(children: Vec<Element>) -> ScrollArea {
    ScrollArea::new()
        .width(Size::fill())
        .height(Size::fill())
        .padding(Gaps::new(4., 14., 8., 14.))
        .spacing(8.)
        .stick_bottom(true)
        .auto_hide_scrollbar()
        .children(children)
}

#[derive(PartialEq)]
pub struct PartyChat;

impl Component for PartyChat {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let view = social.view();
        let happened = social.happened.read().clone();
        let draft = use_state(String::new);
        if view.party.is_none() {
            return empty(t("brthrhd.social.no_party.title"), t("brthrhd.social.chat.no_party")).into_element();
        }
        let mut rows: Vec<(DateTime<Utc>, Element)> = view
            .chat
            .iter()
            .map(|line| (line.at, bubble(&line.from.name, line.from.id == view.me.id, &line.text, line.at)))
            .chain(happened.into_iter().map(|h| (h.at, centred(h.text))))
            .collect();
        rows.sort_by_key(|(at, _)| *at);
        let body = if rows.is_empty() {
            empty(t("brthrhd.social.chat.quiet"), t("brthrhd.social.chat.quiet.body")).into_element()
        } else {
            lines(rows.into_iter().map(|(_, row)| row).collect()).into_element()
        };
        rect()
            .vertical()
            .width(Size::fill())
            .height(Size::fill())
            .content(Content::Flex)
            .child(rect().width(Size::fill()).height(Size::flex(1.)).child(body))
            .child(writer(
                draft,
                PARTY_MOST,
                t("brthrhd.social.chat.write_party"),
                (move |text: String| social.order(|c| async move { c.say(&text).await })).into(),
            ))
            .into_element()
    }
}

/// The messages with one friend
#[derive(PartialEq)]
pub struct Conversation {
    pub friend: Person,
}

impl Component for Conversation {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let view = social.view();
        let friend = &self.friend;
        let draft = use_state(String::new);

        use_side_effect_with_deps(&friend.id.clone(), move |id| {
            let id = id.clone();
            if !social.now().threads.contains_key(&id) || social.now().threads[&id].messages.len() < 2 {
                social.order(|c| async move { c.load_messages(&id, false).await });
            }
        });
        use_side_effect_with_deps(&(friend.id.clone(), friend.unread), move |(id, unread)| {
            if *unread > 0 && crate::platform::is_focused() {
                let id = id.clone();
                social.order(|c| async move { c.mark_read(&id).await });
            }
        });

        let thread = view.threads.get(&friend.id).cloned().unwrap_or_default();
        let mut rows: Vec<Element> = Vec::new();
        if thread.more {
            let id = friend.id.clone();
            rows.push(
                rect()
                    .width(Size::fill())
                    .cross_align(Alignment::Center)
                    .child(
                        Button::new()
                            .ghost()
                            .small()
                            .on_press(move |_| {
                                let id = id.clone();
                                social.order(|c| async move { c.load_messages(&id, true).await });
                            })
                            .text(t("brthrhd.social.chat.older")),
                    )
                    .into_element(),
            );
        }
        let mut day = None;
        for message in &thread.messages {
            let on = message.at.with_timezone(&Local).date_naive();
            if day != Some(on) {
                day = Some(on);
                rows.push(day_line(on));
            }
            rows.push(bubble(&friend.name, message.from == view.me.id, &message.text, message.at));
        }
        let body = if thread.messages.is_empty() {
            empty(t("brthrhd.social.chat.quiet"), t("brthrhd.social.chat.first")).into_element()
        } else {
            lines(rows).into_element()
        };
        let id = friend.id.clone();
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
                    .spacing(10.)
                    .padding(Gaps::new(0., 12., 8., 10.))
                    .child(
                        Button::new()
                            .ghost()
                            .icon()
                            .small()
                            .alt(t("brthrhd.social.chat.back"))
                            .on_press(move |_| {
                                let mut talking = social.talking;
                                talking.set(None);
                            })
                            .child(Icon::new(IconType::ArrowLeft).size(15.)),
                    )
                    .child(Face { person: friend.clone(), size: 28., dot: true })
                    .child(
                        rect()
                            .vertical()
                            .width(Size::flex(1.))
                            .child(
                                label()
                                    .text(friend.name.clone())
                                    .font_size(text_size(13.))
                                    .font_weight(FontWeight::SEMI_BOLD)
                                    .color(colors::fg_primary()),
                            )
                            .child(
                                label()
                                    .text(doing(friend))
                                    .max_lines(1)
                                    .text_overflow(TextOverflow::Ellipsis)
                                    .font_size(text_size(11.5))
                                    .color(colors::fg_secondary()),
                            ),
                    ),
            )
            .child(rect().width(Size::fill()).height(Size::flex(1.)).child(body))
            .child(writer(
                draft,
                FRIEND_MOST,
                t("brthrhd.social.chat.write"),
                (move |text: String| {
                    let id = id.clone();
                    social.order(|c| async move { c.send_message(&id, &text).await });
                })
                .into(),
            ))
            .into_element()
    }

    // the draft of one friend isn't for the next
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.friend.id)
    }
}
