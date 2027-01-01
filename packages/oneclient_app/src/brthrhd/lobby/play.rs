use brthrhd::optimise::Kind;
use brthrhd::settings::{ButtonStyle, Look as Finish};
use freya::prelude::*;
use freya::router::RouterContext;
use oneclient_core::clusters::Cluster;

use super::{card, heading};
use crate::Route;
use crate::brthrhd::paint;
use crate::brthrhd::social::{PlayOffer, Target, use_social};
use crate::brthrhd::optimise::ModSetDialog;
use crate::components::{
    ART_PREVIEW_EDGE, Button, ContextMenu, DynamicArt, Icon, IconType,
};
use crate::hooks::{
    settled_or_loading, use_active_cluster_id, use_clusters, use_dispatch, use_game_snapshot, use_launcher,
    use_settings_snapshot,
};
use crate::i18n::{t, tf};
use crate::theme::colors::contrast_ratio;
use crate::theme::{colors, rounded, text_size};
use crate::ui::{border_all_color, last_played_label};
use crate::utils::{format_duration, sort_clusters_for_home};
use crate::view::app::{
    ClusterPickerModal, CreateInstanceModal, folder_in_use, launch_button_state, launch_syncing,
};

const BUTTON_HEIGHT: f32 = 58.;
const ICON: f32 = 68.;

/// Every instance, the last played first, and the one that is picked
pub(in crate::brthrhd) fn use_picked() -> (Vec<Cluster>, Option<Cluster>, State<Option<i64>>) {
    let clusters = sort_clusters_for_home(settled_or_loading(&use_clusters()).unwrap_or_default());
    let mut active = use_active_cluster_id();
    let picked = active.read().and_then(|id| clusters.iter().find(|c| c.id == id)).or(clusters.first()).cloned();
    if active.peek().is_none()
        && let Some(first) = &picked
    {
        active.set(Some(first.id));
    }
    (clusters, picked, active)
}

/// "26.1 · Fabric 0.17.2"
fn version_line(cluster: &Cluster) -> String {
    if cluster.lacks_mod_loader() {
        return cluster.mc_version.clone();
    }
    let loader = cluster.mc_loader_version.as_deref().unwrap_or_default();
    format!("{} \u{b7} {} {loader}", cluster.mc_version, cluster.mc_loader).trim_end().to_owned()
}

#[derive(PartialEq)]
struct Picture {
    cluster: Cluster,
}

impl Component for Picture {
    fn render(&self) -> impl IntoElement {
        rect()
            .width(Size::px(ICON))
            .height(Size::px(ICON))
            .corner_radius(rounded(12.))
            .overflow(Overflow::Clip)
            .background(colors::component_bg())
            .child(DynamicArt::for_cluster(&self.cluster).max_edge(ART_PREVIEW_EDGE))
    }
}

#[derive(PartialEq, Clone, Copy)]
pub(super) struct InstanceCard;

impl Component for InstanceCard {
    fn render(&self) -> impl IntoElement {
        let (clusters, picked, mut active) = use_picked();
        let game = use_game_snapshot();
        let mut choosing = use_state(|| false);
        let mut creating = use_state(|| false);
        let mut optimising = use_state(|| false);
        let none = clusters.is_empty();

        let (name, version, stats) = match &picked {
            Some(cluster) => {
                let mut stats = match launch_button_state(&game, cluster.id, false, false) {
                    _ if game.is_running(cluster.id) => format!("\u{25cf} {}", t("brthrhd.lobby.running")),
                    (state, false) => state.to_owned(),
                    _ => tf("brthrhd.lobby.last_played", &[&last_played_label(cluster.last_played)]),
                };
                let played = cluster.overall_played.as_secs() as i64;
                if played > 0 {
                    stats = format!("{stats} \u{b7} {}", tf("brthrhd.lobby.played", &[&format_duration(played)]));
                }
                (cluster.display_name(), version_line(cluster), Some(stats))
            }
            None => {
                (t("brthrhd.lobby.no_instances").to_owned(), t("brthrhd.lobby.no_instances.hint").to_owned(), None)
            }
        };
        let muted = |text: String| {
            label()
                .text(text)
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .font_size(text_size(12.5))
                .color(colors::fg_secondary())
        };
        let small = |text: &'static str| Button::new().secondary().small().text(text);
        let mut buttons = rect().horizontal().width(Size::fill()).content(Content::wrap_spacing(6.)).spacing(6.).child(
            small(t(if none { "brthrhd.lobby.create" } else { "brthrhd.lobby.change" })).on_press(move |_| {
                if none {
                    creating.set(true);
                } else {
                    choosing.set(true);
                }
            }),
        );
        if let Some(cluster) = &picked {
            let cluster_id = cluster.id;
            let folder = cluster.game_dir().ok();
            buttons = buttons
                .child(small(t("brthrhd.lobby.edit")).on_press(move |_| {
                    let _ = RouterContext::get().push(Route::ClusterOverview { cluster_id });
                }))
                .maybe_child(folder.map(|folder| {
                    small(t("brthrhd.lobby.folder")).on_press(move |_| {
                        std::fs::create_dir_all(&folder).ok();
                        crate::platform::open_path(&folder.to_string_lossy());
                    })
                }))
                .child(
                    small(t("brthrhd.lobby.optimise"))
                        .tooltip(t("brthrhd.lobby.optimise.hint"))
                        .on_press(move |_| optimising.set(true)),
                );
        }

        let about = rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::Flex)
            .spacing(14.)
            .maybe_child(picked.clone().map(|cluster| Picture { cluster }))
            .child(
                rect()
                    .vertical()
                    .width(Size::flex(1.))
                    .spacing(2.)
                    .child(heading(t("brthrhd.lobby.selected")))
                    .child(
                        label()
                            .text(name)
                            .max_lines(1)
                            .text_overflow(TextOverflow::Ellipsis)
                            .font_size(text_size(19.))
                            .font_weight(FontWeight::SEMI_BOLD)
                            .color(colors::fg_primary()),
                    )
                    .child(muted(version))
                    .maybe_child(stats.map(muted)),
            );
        card()
            .vertical()
            .width(Size::fill())
            .spacing(12.)
            .padding(Gaps::new_symmetric(14., 16.))
            .child(about)
            .child(buttons)
            .maybe_child(picked.clone().filter(|_| *optimising.read()).map(|cluster| ModSetDialog {
                cluster,
                kind: Kind::Optimise,
                on_close: (move |()| optimising.set(false)).into(),
            }))
            .maybe_child(choosing.read().then(|| ClusterPickerModal {
                title: Some((t("brthrhd.lobby.choose").to_owned(), t("brthrhd.lobby.choose.hint").to_owned())),
                footer: None,
                selected: picked.map(|c| c.id),
                only: None,
                on_pick: (move |cluster: Cluster| {
                    active.set(Some(cluster.id));
                    choosing.set(false);
                })
                .into(),
                on_close: (move |()| choosing.set(false)).into(),
            }))
            .maybe_child(creating.read().then(|| CreateInstanceModal::new(move |()| creating.set(false))))
    }
}

/// The big button, and what else it can do
#[derive(PartialEq, Clone, Copy)]
pub(super) struct LaunchRow;

impl Component for LaunchRow {
    fn render(&self) -> impl IntoElement {
        let (clusters, picked, active) = use_picked();
        let home = use_settings_snapshot().settings.brthrhd.home;
        let game = use_game_snapshot();
        let launcher = use_launcher();
        let dispatch = use_dispatch();
        let social = use_social();
        let mut menu = use_state(|| None::<(f32, f32)>);
        let mut creating = use_state(|| false);
        let mut hovered = use_state(|| false);
        let mut corner = use_state(|| (0f32, 0f32));

        let ask = home.launch_ask;
        let (state, ready, why) = picked.as_ref().map_or(("", true, None), |cluster| {
            let (taken, why) = folder_in_use(&game, &clusters, cluster.id);
            let syncing = launch_syncing(&launcher, cluster.uses_bundles());
            let (state, ready) = launch_button_state(&game, cluster.id, syncing, taken);
            (state, ready, why)
        });
        // when it asks there may be others to play meanwhile
        let enabled = ready || ask;
        let own = home.launch_text.trim();
        let text = match own {
            _ if !enabled => state.to_owned(),
            "" => t("brthrhd.lobby.play").to_owned(),
            own => own.to_owned(),
        };
        let picked_id = picked.as_ref().map(|c| c.id);
        let choose = move || {
            social.offer(PlayOffer {
                title: t("brthrhd.lobby.what").to_owned(),
                subtitle: t("brthrhd.lobby.what.hint").to_owned(),
                selected: picked_id,
                target: Target::Menu,
            });
        };
        let start = {
            let dispatch = dispatch.clone();
            let mut active = active;
            move |id: i64| {
                active.set(Some(id));
                social.play(&dispatch, id, Target::Menu, true);
            }
        };
        let press = {
            let start = start.clone();
            move || match picked_id {
                None => creating.set(true),
                Some(id) if !ask => start.clone()(id),
                Some(_) => choose(),
            }
        };
        let hint = match &picked {
            Some(cluster) if !ask => why.filter(|_| !enabled).unwrap_or_else(|| tf("brthrhd.lobby.play_this", &[&cluster.display_name()])),
            _ => t("brthrhd.lobby.play_any").to_owned(),
        };

        let look = Look::of(home.launch_style, *hovered.read() && enabled);
        let tooltip = crate::components::use_tooltip_anchor(Some(hint.into()), crate::components::TooltipPlacement::Bottom);
        let play = look
            .dress(rect(), 14.)
            .horizontal()
            .width(Size::fill())
            .height(Size::px(BUTTON_HEIGHT))
            .center()
            .spacing(10.)
            .opacity(if enabled { 1. } else { 0.6 })
            .cursor(if enabled { CursorIcon::Pointer } else { CursorIcon::NotAllowed })
            .a11y_focusable(true)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(text.clone())
            .on_pointer_enter(move |_| hovered.set(true))
            .on_pointer_leave(move |_| hovered.set(false))
            .on_press(move |_| {
                if enabled {
                    press.clone()();
                }
            })
            .child(Icon::new(IconType::Play).size(20.).color(look.ink))
            .child(
                label()
                    .text(text)
                    .max_lines(1)
                    .font_size(text_size(20.))
                    .font_weight(FontWeight::BOLD)
                    .letter_spacing(1.)
                    .color(look.ink),
            );
        let more = Look::of(home.launch_style, menu.read().is_some())
            .dress(rect(), 14.)
            .width(Size::px(44.))
            .height(Size::px(BUTTON_HEIGHT))
            .center()
            .cursor(CursorIcon::Pointer)
            .a11y_focusable(true)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(t("brthrhd.lobby.more"))
            .on_sized(move |e: Event<SizedEventData>| corner.set_if_modified((e.area.min_x(), e.area.max_y() + 6.)))
            .on_press(move |_| menu.set(Some(*corner.peek())))
            .child(Icon::new(IconType::ChevronDown).size(18.).color(look.ink));

        rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::Flex)
            .spacing(6.)
            .child(tooltip.attach(rect()).width(Size::flex(1.)).child(play))
            .child(more)
            .maybe_child((*menu.read()).map(|(x, y)| {
                let mut list = ContextMenu::new(x, y).on_close(move |()| menu.set(None));
                if let Some(cluster) = &picked {
                    let id = cluster.id;
                    if game.is_running(id) {
                        let dispatch = dispatch.clone();
                        list = list.danger_action(IconType::Square, t("brthrhd.lobby.stop"), move |()| {
                            dispatch.kill_cluster(id);
                        });
                    } else if ready {
                        let start = start.clone();
                        list = list.action(
                            IconType::Play,
                            tf("brthrhd.lobby.play_this", &[&cluster.display_name()]),
                            move |()| start.clone()(id),
                        );
                    }
                    list = list.action(IconType::DotsGrid, t("brthrhd.lobby.choose.menu"), move |()| choose()).separator();
                }
                list.action(IconType::Plus, t("brthrhd.lobby.create"), move |()| creating.set(true))
            }))
            .maybe_child(creating.read().then(|| CreateInstanceModal::new(move |()| creating.set(false))))
    }
}

struct Look {
    style: ButtonStyle,
    lit: bool,
    ink: Color,
    finish: Finish,
}

/// Where the gradient goes from the accent: on around the rainbow, as far as what's written on it stays readable
fn towards(from: Color, ink: Color) -> Color {
    let hsv = paint::rgb(from.r(), from.g(), from.b()).to_hsv();
    let end = |by: f32| {
        let to = paint::hsv(hsv.h + by, hsv.s, hsv.v);
        Color::from_rgb(to.r(), to.g(), to.b())
    };
    let need = contrast_ratio(from, ink).min(3.);
    [38., -38., 20., -20., 10., -10.].map(end).into_iter().find(|to| contrast_ratio(*to, ink) >= need).unwrap_or(from)
}

impl Look {
    fn of(style: ButtonStyle, lit: bool) -> Self {
        let finish = crate::brthrhd::look::active();
        let ink = match finish {
            Finish::Tungsten => Color::WHITE,
            Finish::Platinum => Color::from_rgb(5, 5, 5),
            Finish::Standard if style == ButtonStyle::Outline => colors::fg_primary(),
            Finish::Standard => colors::on_brand(),
        };
        Self { style, lit, ink, finish }
    }

    fn dress(&self, el: Rect, radius: f32) -> Rect {
        let brand = if self.lit { colors::brand_hover() } else { colors::brand() };
        let el = el.corner_radius(rounded(radius));
        let metal = match self.finish {
            Finish::Standard => None,
            // white on steel, and black on polished silver; a little brighter under the mouse
            Finish::Tungsten if self.lit => Some(([0x7da2ea, 0x4a72c6, 0x274a92], 0xc3d5fa)),
            Finish::Tungsten => Some(([0x6f95e0, 0x3c63b4, 0x1d3a7a], 0xa9c1f0)),
            Finish::Platinum if self.lit => Some(([0xffffff, 0xdde1e9, 0xa3a9b5], 0xffffff)),
            Finish::Platinum => Some(([0xffffff, 0xc9ced8, 0x8a909c], 0xffffff)),
        };
        if let Some((stops, edge)) = metal {
            let color = |hex: u32| Color::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
            let [a, b, c] = stops.map(color);
            return el
                .background(LinearGradient::new().angle(315.).stop((a, 0.)).stop((b, 50.)).stop((c, 100.)))
                .border(border_all_color(1., color(edge)));
        }
        match self.style {
            ButtonStyle::Filled => el.background(brand),
            ButtonStyle::Outline => el
                .background(colors::card().with_a(if self.lit { 235 } else { 190 }))
                .border(border_all_color(2., brand)),
            ButtonStyle::Gradient => {
                let end = towards(brand, self.ink);
                el.background(LinearGradient::new().angle(90.).stop((brand, 0.)).stop((end, 100.)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_stays_readable_on_every_theme() {
        for theme in crate::theme::themes() {
            let (brand, Some(ink)) = (theme.colors.accent.0, theme.colors.on_accent.as_ref().map(|hex| hex.0)) else {
                continue;
            };
            let end = towards(brand, ink);
            for t in [0., 0.5, 1.] {
                let of = |c: Color| paint::rgb(c.r(), c.g(), c.b());
                let at = paint::mix(of(brand), of(end), t);
                let contrast = contrast_ratio(Color::from_rgb(at.r(), at.g(), at.b()), ink);
                assert!(contrast >= contrast_ratio(brand, ink).min(2.9), "{} at {t}: {contrast}", theme.id);
            }
        }
    }
}
