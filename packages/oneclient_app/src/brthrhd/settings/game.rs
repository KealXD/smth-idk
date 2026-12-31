use brthrhd::settings::{GcMode, OwnMod};
use freya::prelude::*;

use super::use_ours;
use crate::Route;
use crate::components::IconType;
use crate::i18n::t;
use crate::layout::SearchItem;
use crate::view::app::settings::{first_section_header, section_header, settings_page, settings_row};

#[derive(PartialEq)]
pub struct SettingsGame;

impl Component for SettingsGame {
    fn render(&self) -> impl IntoElement {
        let (ours, edit) = use_ours();
        let own = |which: OwnMod| edit.switch(ours.mods.everywhere(which), move |s, on| s.mods.set_everywhere(which, on));
        let speed = &ours.performance;

        settings_page()
            .child(first_section_header(t("brthrhd.settings.game.section.mods")))
            .child(settings_row(
                IconType::Sliders04,
                t("brthrhd.settings.game.v_config.title"),
                t("brthrhd.settings.game.v_config.description"),
                own(OwnMod::VConfig),
            ))
            .child(settings_row(
                IconType::Brush01,
                t("brthrhd.settings.game.cosmetics.title"),
                t("brthrhd.settings.game.cosmetics.description"),
                own(OwnMod::Cosmetics),
            ))
            .child(settings_row(
                IconType::FaceSmile,
                t("brthrhd.settings.game.emotes.title"),
                t("brthrhd.settings.game.emotes.description"),
                own(OwnMod::Emotes),
            ))
            .child(section_header(t("brthrhd.settings.game.section.speed")))
            .child(settings_row(
                IconType::Rocket02,
                t("brthrhd.settings.game.flags.title"),
                t("brthrhd.settings.game.flags.description"),
                edit.switch(speed.optimized_flags, |s, on| s.performance.optimized_flags = on),
            ))
            .child(settings_row(
                IconType::Trash01,
                t("brthrhd.settings.game.gc.title"),
                t("brthrhd.settings.game.gc.description"),
                edit.choice(
                    speed.gc,
                    GcMode::ALL,
                    |v| match v {
                        GcMode::Auto => t("brthrhd.settings.game.gc.auto"),
                        GcMode::Zgc => t("brthrhd.settings.game.gc.zgc"),
                        GcMode::G1 => t("brthrhd.settings.game.gc.g1"),
                    },
                    |s, v| s.performance.gc = v,
                ),
            ))
            .child(settings_row(
                IconType::Database01,
                t("brthrhd.settings.game.pre_touch.title"),
                t("brthrhd.settings.game.pre_touch.description"),
                edit.switch(speed.pre_touch, |s, on| s.performance.pre_touch = on),
            ))
            .child(settings_row(
                IconType::LineChartUp01,
                t("brthrhd.settings.game.priority.title"),
                t("brthrhd.settings.game.priority.description"),
                edit.switch(speed.game_priority, |s, on| s.performance.game_priority = on),
            ))
            .child(settings_row(
                IconType::AlertTriangle,
                t("brthrhd.settings.game.software_gl.title"),
                t("brthrhd.settings.game.software_gl.description"),
                edit.switch(!ours.ignore_software_gl, |s, on| s.ignore_software_gl = !on),
            ))
            .into_element()
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.game.v_config",
        icon: IconType::Sliders04,
        title: "brthrhd.settings.game.v_config.title",
        description: "brthrhd.settings.game.v_config.description",
        keywords: &["v config", "oneconfig", "mod menu", "hud", "right shift"],
        route: Route::SettingsGame {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.game.emotes",
        icon: IconType::FaceSmile,
        title: "brthrhd.settings.game.emotes.title",
        description: "brthrhd.settings.game.emotes.description",
        keywords: &["emotes", "emotecraft", "dance"],
        route: Route::SettingsGame {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.game.flags",
        icon: IconType::Rocket02,
        title: "brthrhd.settings.game.flags.title",
        description: "brthrhd.settings.game.flags.description",
        keywords: &["performance", "fps", "lag", "jvm", "java", "freeze", "gc", "zgc"],
        route: Route::SettingsGame {},
    }
}
