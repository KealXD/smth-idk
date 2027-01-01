use brthrhd::settings::{Home, Server};
use freya::prelude::*;

use super::{card, heading};
use crate::brthrhd::dialog::dialog;
use crate::brthrhd::social::{PlayOffer, Target, use_social};
use crate::components::{Button, ContextMenu, Icon, IconType, TextInput, TooltipPlacement, use_tooltip_anchor};
use crate::hooks::{settled_or_loading, use_active_cluster_id, use_clusters, use_dispatch, use_settings_snapshot};
use crate::i18n::{t, tf};
use crate::theme::{colors, text_size};
use crate::ui::{border_all_color, relative_since};
use crate::utils::home_cluster;

const TILE: (f32, f32) = (196., 64.);

/// The servers you play on, one click away
#[derive(PartialEq, Clone, Copy)]
pub(super) struct QuickPlay;

impl Component for QuickPlay {
    fn render(&self) -> impl IntoElement {
        let home = use_settings_snapshot().settings.brthrhd.home;
        let mut adding = use_state(|| None::<String>);
        let [_, on] = crate::brthrhd::backdrop::use_writing();
        let tiles: Vec<Element> = home
            .servers()
            .map(|(server, favourite)| Tile { server: server.clone(), favourite, adding }.into_element())
            .collect();
        let row = if tiles.is_empty() {
            rect()
                .height(Size::px(TILE.1))
                .main_align(Alignment::Center)
                .child(
                    label()
                        .text(t("brthrhd.lobby.servers.none"))
                        .font_size(text_size(12.5))
                        .color(on.soft)
                        .map(on.halo(), Label::text_shadow),
                )
                .into_element()
        } else {
            ScrollView::new()
                .direction(Direction::Horizontal)
                .show_scrollbar(false)
                // so a plain mouse wheel moves them sideways
                .invert_scroll_wheel(true)
                .width(Size::fill())
                .height(Size::px(TILE.1))
                .child(rect().horizontal().height(Size::fill()).spacing(8.).children(tiles))
                .into_element()
        };
        rect()
            .vertical()
            .width(Size::fill())
            .spacing(6.)
            .child(
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .main_align(Alignment::SpaceBetween)
                    .cross_align(Alignment::Center)
                    .child(heading(t("brthrhd.lobby.quick_play")).color(on.soft).map(on.halo(), Label::text_shadow))
                    .child(
                        Button::new()
                            .ghost()
                            .small()
                            .foreground(on.main)
                            .on_press(move |_| adding.set(Some(String::new())))
                            .child(Icon::new(IconType::Plus).size(13.))
                            .text(t("brthrhd.lobby.servers.add")),
                    ),
            )
            .child(row)
            .maybe_child(adding.read().clone().map(|address| AddServer { address, open: adding }))
    }
}

#[derive(PartialEq)]
struct Tile {
    server: Server,
    favourite: bool,
    adding: State<Option<String>>,
}

impl Component for Tile {
    fn render(&self) -> impl IntoElement {
        let dispatch = use_dispatch();
        let social = use_social();
        let clusters = settled_or_loading(&use_clusters()).unwrap_or_default();
        let mut active = use_active_cluster_id();
        let ask = use_settings_snapshot().settings.brthrhd.home.launch_ask;
        let mut hovered = use_state(|| false);
        let mut menu = use_state(|| None::<(f32, f32)>);

        let known = self.server.instance.and_then(|id| clusters.iter().find(|c| c.id == id));
        let when = self.server.joined.map(relative_since);
        let second = match (self.favourite, known) {
            (true, _) if self.server.shown() != self.server.address => self.server.address.clone(),
            (true, _) => t("brthrhd.lobby.servers.favourite").to_owned(),
            (false, Some(cluster)) => {
                [Some(cluster.display_name()), when].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
            }
            (false, None) => when.unwrap_or_default(),
        };
        let first = format!("{}{}", if self.favourite { "\u{2605} " } else { "" }, self.server.shown());
        let instance = known.map(|c| c.id).or_else(|| home_cluster(&clusters, *active.read()).map(|c| c.id));
        let address = self.server.address.clone();
        let play = move || {
            let target = Target::Server(address.clone());
            match instance {
                Some(id) if !ask => {
                    active.set(Some(id));
                    social.play(&dispatch, id, target, true);
                }
                _ => social.offer(PlayOffer {
                    title: tf("brthrhd.lobby.servers.play_on", &[&address]),
                    subtitle: t("brthrhd.lobby.servers.which").to_owned(),
                    selected: instance,
                    target,
                }),
            }
        };

        let edit = use_dispatch();
        let change = move |what: fn(&mut Home, &str), address: String| {
            edit.edit_settings(move |s| what(&mut s.brthrhd.home, &address));
        };
        let line = |text: String, size: f32, weight: FontWeight, ink: Color| {
            label()
                .text(text)
                .width(Size::fill())
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .font_size(text_size(size))
                .font_weight(weight)
                .color(ink)
        };
        let hint = use_tooltip_anchor(
            Some(tf("brthrhd.lobby.servers.play_on", &[&self.server.address]).into()),
            TooltipPlacement::Top,
        );
        let pressed = play.clone();
        hint.attach(rect())
            .child(
                card()
                    .vertical()
                    .width(Size::px(TILE.0))
                    .height(Size::px(TILE.1))
                    .main_align(Alignment::Center)
                    .spacing(2.)
                    .padding(Gaps::new_symmetric(8., 12.))
                    .maybe(*hovered.read(), |el| el.border(border_all_color(1., colors::brand())))
                    .cursor(CursorIcon::Pointer)
                    .a11y_focusable(true)
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(tf("brthrhd.lobby.servers.play_on", &[&self.server.shown()]))
                    .on_pointer_enter(move |_| hovered.set(true))
                    .on_pointer_leave(move |_| hovered.set(false))
                    .on_press(move |_| pressed.clone()())
                    .on_secondary_down(move |e: Event<PressEventData>| {
                        if let PressEventData::Mouse(mouse) = e.data() {
                            let at = mouse.global_location;
                            menu.set(Some((at.x as f32, at.y as f32)));
                        }
                    })
                    .child(line(first, 13.5, FontWeight::SEMI_BOLD, colors::fg_primary()))
                    .child(line(second, 11.5, FontWeight::NORMAL, colors::fg_secondary())),
            )
            .maybe_child((*menu.read()).map(|(x, y)| {
                let list = ContextMenu::new(x, y)
                    .open_upwards()
                    .on_close(move |()| menu.set(None))
                    .action(IconType::Play, t("brthrhd.lobby.servers.play"), move |()| play.clone()());
                let address = self.server.address.clone();
                if self.favourite {
                    list.danger_action(IconType::Trash01, t("brthrhd.lobby.servers.unfavour"), move |()| {
                        change(|home, address| home.featured_servers.retain(|s| !s.is_at(address)), address.clone());
                    })
                } else {
                    let mut adding = self.adding;
                    let favour = address.clone();
                    list.action(IconType::Plus, t("brthrhd.lobby.servers.favour"), move |()| adding.set(Some(favour.clone())))
                        .danger_action(IconType::Trash01, t("brthrhd.lobby.servers.forget"), move |()| {
                            change(|home, address| home.recent_servers.retain(|s| !s.is_at(address)), address.clone());
                        })
                }
            }))
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.server.address)
    }
}

/// Asks for the name and address of a favourite
#[derive(PartialEq)]
struct AddServer {
    address: String,
    open: State<Option<String>>,
}

impl Component for AddServer {
    fn render(&self) -> impl IntoElement {
        let dispatch = use_dispatch();
        let mut open = self.open;
        let name = use_state(String::new);
        let address = use_state(|| self.address.clone());
        let save = move || {
            let (name, address) = (name.peek().clone(), address.peek().clone());
            if address.trim().is_empty() {
                return;
            }
            dispatch.edit_settings(move |s| s.brthrhd.home.favour(&name, &address));
            open.set(None);
        };
        let field = |text: &'static str, value: State<String>, hint: &'static str| {
            let save = save.clone();
            rect()
                .vertical()
                .width(Size::fill())
                .spacing(5.)
                .child(label().text(text).font_size(text_size(12.5)).color(colors::fg_secondary()))
                .child(TextInput::new(value).placeholder(hint).width(Size::fill()).on_submit(move |_| save.clone()()))
        };
        let ready = !address.read().trim().is_empty();
        let confirm = save.clone();
        let buttons = rect()
            .horizontal()
            .width(Size::fill())
            .main_align(Alignment::End)
            .spacing(8.)
            .child(Button::new().secondary().on_press(move |_| open.set(None)).text(t("oneclient.common.cancel")))
            .child(
                Button::new()
                    .primary()
                    .enabled(ready)
                    .on_press(move |_| confirm.clone()())
                    .text(t("brthrhd.lobby.servers.save")),
            );
        dialog(
            400.,
            t("brthrhd.lobby.servers.add.title"),
            None,
            move |()| open.set(None),
            [
                field(t("brthrhd.lobby.servers.name"), name, t("brthrhd.lobby.servers.name.hint")).into_element(),
                field(t("brthrhd.lobby.servers.address"), address, "play.example.com").into_element(),
                buttons.into_element(),
            ],
        )
    }
}
