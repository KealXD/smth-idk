//! The first page: you and your party, the instance to play and the button to start it
pub(in crate::brthrhd) mod play;
mod servers;
mod stage;

use std::rc::Rc;

use brthrhd::settings::{Home, PanelSide};
use freya::prelude::*;

use super::social::{SocialPanel, use_social};
use crate::components::use_home_stack;
use crate::hooks::{settled_or_loading, use_current_account, use_settings_snapshot};
use crate::i18n::{t, tf};
use crate::theme::{colors, text_size};

pub use stage::StageView;

/// Windows narrower than this have no room for the panel next to everything else.
const PANEL_FROM: f32 = 1060.;
const PANEL_WIDTH: f32 = 316.;
/// Small headings such as "Quick play"
pub(crate) fn heading(text: &'static str) -> Label {
    label()
        .text(text)
        .font_size(text_size(11.))
        .font_weight(FontWeight::SEMI_BOLD)
        .letter_spacing(0.8)
        .color(colors::fg_secondary())
}

/// A box that stays readable on any background
pub(crate) fn card() -> Rect {
    let glass = colors::active_theme().liquid_glass;
    let card = crate::theme::glass::popup_panel(rect(), 14., colors::card().with_a(222));
    if glass { card } else { card.border(crate::ui::border_all_color(1., colors::component_border())) }
}

/// Where the lobby has the party's panel. A small window has no room for it.
fn panel_side(home: &Home) -> PanelSide {
    let width = Platform::get().current_window().root_size.read().width;
    if width < PANEL_FROM { PanelSide::Hidden } else { home.panel }
}

/// Keeps track of whether the lobby shows the panel already; everywhere else the button at the top opens it
pub fn use_docked_panel() {
    let home = use_settings_snapshot().settings.brthrhd.home;
    let social = use_social();
    let on_versions = use_home_stack().is_some_and(|stack| *stack.on_versions.read());
    let at_home = matches!(crate::layout::use_app_page(), crate::Route::Home {});
    let side = panel_side(&home);
    let docked = home.lobby && side != PanelSide::Hidden && at_home && !on_versions;
    let beside = if docked && side == PanelSide::Right { PANEL_WIDTH + 40. } else { 0. };
    use_side_effect_with_deps(&(docked, beside), move |(docked, beside)| {
        let mut social = social;
        social.docked.set_if_modified(*docked);
        social.beside.set_if_modified(*beside);
    });
}

#[derive(PartialEq, Clone, Copy)]
pub struct Lobby;

impl Component for Lobby {
    fn render(&self) -> impl IntoElement {
        let home = Rc::new(use_settings_snapshot().settings.brthrhd.home);
        let mut social = use_social();
        let on_versions = use_home_stack().is_some_and(|stack| *stack.on_versions.read());
        let at_home = matches!(crate::layout::use_app_page(), crate::Route::Home {});
        let width = Platform::get().current_window().root_size.read().width;
        let side = if width < PANEL_FROM { PanelSide::Hidden } else { home.panel };

        // the button at the top opens the panel wherever the page doesn't show it already
        let docked = side != PanelSide::Hidden && at_home && !on_versions;
        use_side_effect_with_deps(&docked, move |docked| social.docked.set_if_modified(*docked));
        let beside = if docked && side == PanelSide::Right { PANEL_WIDTH + 40. } else { 0. };
        use_side_effect_with_deps(&beside, move |beside| social.beside.set_if_modified(*beside));
        use_drop(move || {
            social.docked.set_if_modified(false);
            social.beside.set_if_modified(0.);
        });

        let panel = || card().width(Size::px(PANEL_WIDTH)).height(Size::fill()).overflow(Overflow::Clip).child(SocialPanel);
        let group = {
            let view = social.view();
            home.party_in_scene && view.party.as_ref().is_some_and(|p| p.members.len() > 1)
        };
        let play = rect()
            .vertical()
            .width(Size::flex(3.))
            .height(Size::fill())
            .main_align(Alignment::Center)
            .spacing(12.)
            .maybe_child(home.details.then_some(play::InstanceCard))
            .child(play::LaunchRow);
        let hero = rect()
            .horizontal()
            .width(Size::fill())
            .height(Size::flex(1.))
            .content(Content::Flex)
            .spacing(18.)
            .maybe_child(home.player_model.then(|| {
                // a group gets more of the width
                rect().width(Size::flex(if group { 4. } else { 2. })).height(Size::fill()).child(StageView)
            }))
            .child(play);
        let centre = rect()
            .vertical()
            .width(Size::flex(1.))
            .height(Size::fill())
            .content(Content::Flex)
            .spacing(10.)
            .maybe_child(home.greeting.then_some(Greeting))
            .child(hero)
            .maybe_child(home.quick_play.then_some(servers::QuickPlay));

        rect()
            .horizontal()
            .expanded()
            .content(Content::Flex)
            .spacing(20.)
            .maybe_child((side == PanelSide::Left).then(panel))
            .child(centre)
            .maybe_child((side == PanelSide::Right).then(panel))
    }
}

#[derive(PartialEq, Clone, Copy)]
struct Greeting;

impl Component for Greeting {
    fn render(&self) -> impl IntoElement {
        let account = settled_or_loading(&use_current_account()).flatten();
        let view = use_social().view();
        let [on, _] = crate::brthrhd::backdrop::use_writing();
        let hello = account.filter(|a| !a.username.is_empty()).map_or_else(
            || t("brthrhd.lobby.welcome").to_owned(),
            |a| tf("brthrhd.lobby.welcome_back", &[&a.username]),
        );
        let online = view.friends.list.iter().filter(|f| f.online).count();
        let mut news = match &view.party {
            _ if !view.is_connected() => t("brthrhd.lobby.ready").to_owned(),
            Some(party) => tf("brthrhd.lobby.in_party", &[&party.members.len()]),
            None if online == 1 => t("brthrhd.lobby.one_online").to_owned(),
            None if online > 1 => tf("brthrhd.lobby.some_online", &[&online]),
            None => t("brthrhd.lobby.ready").to_owned(),
        };
        if view.is_connected() && view.hosting.is_some() {
            news = format!("{news} {}", t("brthrhd.lobby.world_shared"));
        }
        rect()
            .vertical()
            .width(Size::fill())
            .spacing(2.)
            .child(
                label()
                    .text(hello)
                    .width(Size::fill())
                    .max_lines(1)
                    .text_overflow(TextOverflow::Ellipsis)
                    .font_size(text_size(30.))
                    .font_weight(FontWeight::BOLD)
                    .color(on.main)
                    .map(on.halo(), Label::text_shadow),
            )
            .child(
                label().text(news).font_size(text_size(14.)).color(on.soft).map(on.halo(), Label::text_shadow),
            )
    }
}
