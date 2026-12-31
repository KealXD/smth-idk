use freya::prelude::*;
use oneclient_core::clusters::Cluster;

use super::panel::{Inviting, inviting};
use super::people::Face;
use super::{Target, doing, use_social};
use crate::components::{
    Button, Dropdown, Icon, IconType, OVERLAY_BASE_LEVEL, OverlayPopup, ScrollArea, TextInput, toggle,
};
use crate::hooks::{use_dispatch, use_settings_snapshot};
use crate::i18n::{t, tf};
use crate::theme::{colors, rounded, text_size};
use crate::ui::border_all_color;
use crate::view::app::ClusterPickerModal;

/// Which instance to play with, where it should go, and whether the party comes along
#[derive(PartialEq)]
pub struct PlayDialog;

impl Component for PlayDialog {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let offer = social.offer.read().clone();
        match offer {
            Some(offer) => PlayDialogBody { offer }.into_element(),
            None => rect().into_element(),
        }
    }
}

#[derive(PartialEq)]
struct PlayDialogBody {
    offer: super::PlayOffer,
}

impl Component for PlayDialogBody {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let dispatch = use_dispatch();
        let home = use_settings_snapshot().settings.brthrhd.home;
        let offer = &self.offer;
        let mut picked = use_state(|| offer.selected);
        let world = matches!(offer.target, Target::World { .. });
        let mut server = use_state(|| match &offer.target {
            Target::Server(address) => address.clone(),
            _ => String::new(),
        });
        let with_party = use_state(|| true);
        let view = social.view();
        let others = view.party.as_ref().map_or(0, |p| p.members.len().saturating_sub(1));
        let leads = super::leads_others(&view) && !world;
        let mut close_offer = social.offer;

        let known: Vec<(String, String)> = home
            .servers()
            .map(|(s, _)| {
                let shown = if s.name.is_empty() { s.address.clone() } else { format!("{} ({})", s.name, s.address) };
                (shown, s.address.clone())
            })
            .collect();

        let launch = {
            let target = offer.target.clone();
            let dispatch = dispatch.clone();
            move |id: i64| {
                close_offer.set(None);
                let target = match &target {
                    Target::World { .. } => target.clone(),
                    _ => Target::Server(server.peek().clone()),
                };
                social.play(&dispatch, id, target, leads && *with_party.peek());
            }
        };

        let server_row = (!world).then(|| {
            let names: Vec<String> = known.iter().map(|(shown, _)| shown.clone()).collect();
            let addresses: Vec<String> = known.iter().map(|(_, address)| address.clone()).collect();
            rect()
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(8.)
                .child(
                    TextInput::new(server)
                        .placeholder(t("brthrhd.lobby.pick.server"))
                        .compact()
                        .width(Size::px(230.)),
                )
                .maybe_child((!names.is_empty()).then(|| {
                    Dropdown::new(t("brthrhd.lobby.pick.known").to_owned(), names)
                        .width(Size::px(150.))
                        .height(Size::px(34.))
                        .on_select(move |i: usize| {
                            if let Some(address) = addresses.get(i) {
                                server.set(address.clone());
                            }
                        })
                }))
        });
        let start = launch.clone();
        let footer = rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(14.)
            .maybe_child(server_row)
            .maybe_child(leads.then(|| {
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .child(toggle(with_party))
                    .child(
                        label()
                            .text(tf("brthrhd.lobby.pick.party", &[&others]))
                            .font_size(text_size(12.5))
                            .color(colors::fg_primary()),
                    )
            }))
            .child(rect().width(Size::flex(1.)))
            .child(
                Button::new()
                    .primary()
                    .disabled(picked.read().is_none())
                    .on_press(move |_| {
                        if let Some(id) = *picked.peek() {
                            let mut start = start.clone();
                            start(id);
                        }
                    })
                    .child(Icon::new(IconType::Play).size(14.))
                    .text(t("oneclient.app.launch.launch")),
            );

        ClusterPickerModal {
            title: Some((offer.title.clone(), offer.subtitle.clone())),
            footer: Some(footer.into_element()),
            selected: *picked.read(),
            only: None,
            on_pick: (move |cluster: Cluster| {
                // a second click on the same one starts it
                if *picked.peek() == Some(cluster.id) {
                    let mut launch = launch.clone();
                    launch(cluster.id);
                } else {
                    picked.set(Some(cluster.id));
                }
            })
            .into(),
            on_close: (move |()| close_offer.set(None)).into(),
        }
    }
}

/// Asks friends into the party
#[derive(PartialEq)]
pub struct InviteDialog;

impl Component for InviteDialog {
    fn render(&self) -> impl IntoElement {
        let social = use_social();
        let view = social.view();
        let query = use_state(String::new);
        let mut open = social.inviting;
        if !*open.read() || !view.is_connected() {
            return rect().into_element();
        }
        let needle = query.read().trim().to_lowercase();
        let mut friends: Vec<_> =
            view.friends.list.iter().filter(|f| needle.is_empty() || f.name.to_lowercase().contains(&needle)).collect();
        friends.sort_by_key(|f| (!f.online, f.name.to_lowercase()));
        let rows = friends.into_iter().map(|friend| {
            let id = friend.id.clone();
            let invite = move |_| {
                let id = id.clone();
                social.order(|c| async move { c.invite(&id).await });
            };
            let button = match inviting(&view, friend) {
                Inviting::Here => Button::new().ghost().small().disabled(true).text(t("brthrhd.social.invite.here")),
                Inviting::Asked => Button::new().ghost().small().disabled(true).text(t("brthrhd.social.invite.asked")),
                Inviting::Cannot => {
                    Button::new().secondary().small().disabled(true).text(t("brthrhd.social.act.invite"))
                }
                Inviting::Can if friend.online => {
                    Button::new().primary().small().on_press(invite).text(t("brthrhd.social.act.invite"))
                }
                Inviting::Can => {
                    Button::new().secondary().small().on_press(invite).text(t("brthrhd.social.invite.anyway"))
                }
            };
            rect()
                .horizontal()
                .width(Size::fill())
                .content(Content::Flex)
                .cross_align(Alignment::Center)
                .spacing(10.)
                .padding(Gaps::new_symmetric(8., 10.))
                .corner_radius(rounded(10.))
                .background(colors::component_bg())
                .child(Face { person: friend.clone(), size: 32., dot: true })
                .child(
                    rect()
                        .vertical()
                        .width(Size::flex(1.))
                        .child(
                            label()
                                .text(friend.name.clone())
                                .font_size(text_size(13.))
                                .font_weight(FontWeight::MEDIUM)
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
                )
                .child(button)
                .into_element()
        });
        let rows: Vec<Element> = rows.collect();
        let none = rows.is_empty();

        OverlayPopup::new()
            .overlay_level(OVERLAY_BASE_LEVEL + 2)
            .on_close(move |()| open.set(false))
            .child(
                rect()
                    .width(Size::window_percent(100.))
                    .height(Size::window_percent(100.))
                    .center()
                    .on_press(move |e: Event<PressEventData>| {
                        e.stop_propagation();
                        open.set(false);
                    })
                    .child(
                        crate::theme::glass::popup_panel(rect(), 16., colors::page())
                            .vertical()
                            .width(Size::px(420.))
                            .max_width(Size::window_percent(95.))
                            .padding(Gaps::new_all(18.))
                            .spacing(12.)
                            .border(border_all_color(1., colors::component_border()))
                            .a11y_focusable(false)
                            .on_press(|e: Event<PressEventData>| e.stop_propagation())
                            .child(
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
                                                    .text(t("brthrhd.social.invite.title"))
                                                    .font_size(text_size(16.))
                                                    .font_weight(FontWeight::SEMI_BOLD)
                                                    .color(colors::fg_primary()),
                                            )
                                            .child(
                                                label()
                                                    .text(t("brthrhd.social.invite.expire"))
                                                    .font_size(text_size(12.))
                                                    .color(colors::fg_secondary()),
                                            ),
                                    )
                                    .child(
                                        Button::new()
                                            .ghost()
                                            .icon()
                                            .alt(t("oneclient.common.close"))
                                            .on_press(move |_| open.set(false))
                                            .child(Icon::new(IconType::XClose).size(16.).color(colors::fg_secondary())),
                                    ),
                            )
                            .child(
                                TextInput::new(query)
                                    .placeholder(t("brthrhd.social.invite.search"))
                                    .search()
                                    .compact()
                                    .width(Size::fill()),
                            )
                            .child(if none {
                                let (title, body) = if view.friends.list.is_empty() {
                                    ("brthrhd.social.no_friends.title", "brthrhd.social.no_friends.body")
                                } else {
                                    ("brthrhd.social.invite.nobody", "brthrhd.social.invite.nobody.body")
                                };
                                super::panel::empty(t(title), t(body)).into_element()
                            } else {
                                ScrollArea::new()
                                    .width(Size::fill())
                                    .height(Size::px(320.))
                                    .spacing(6.)
                                    .children(rows)
                                    .into_element()
                            }),
                    ),
            )
            .into_element()
    }
}
