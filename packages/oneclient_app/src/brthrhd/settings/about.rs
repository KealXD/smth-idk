use brthrhd::settings::UpdateMode;
use freya::prelude::*;

use super::use_ours;
use crate::Route;
use crate::components::{Button, IconType, link_button};
use crate::hooks::use_dispatch;
use crate::i18n::{t, tf};
use crate::layout::SearchItem;
use crate::platform;
use crate::view::app::settings::{first_section_header, section_header, settings_page, settings_row};

const HOMEPAGE: &str = env!("CARGO_PKG_HOMEPAGE");
const ONECLIENT: &str = "https://github.com/Polyfrost/OneLauncher";
const TESTER: &str = "https://www.youtube.com/@MUNKO-BROTHERHOOD";

fn open(url: &'static str) -> Element {
    link_button().on_press(move |_| platform::open_url(url)).text(t("brthrhd.settings.about.open")).into_element()
}

#[derive(PartialEq)]
pub struct SettingsAbout;

impl Component for SettingsAbout {
    fn render(&self) -> impl IntoElement {
        let (ours, edit) = use_ours();
        let dispatch = use_dispatch();

        settings_page()
            .child(first_section_header(t("brthrhd.settings.about.section.updates")))
            .child(settings_row(
                IconType::InfoCircle,
                crate::constants::WINDOW_TITLE,
                tf("brthrhd.settings.about.version", &[&env!("CARGO_PKG_VERSION")]),
                Button::new()
                    .secondary()
                    .small()
                    .on_press(move |_| crate::updater::check_now(dispatch.events()))
                    .text(t("brthrhd.settings.about.check")),
            ))
            .child(settings_row(
                IconType::Download01,
                t("brthrhd.settings.about.mode.title"),
                t("brthrhd.settings.about.mode.description"),
                edit.choice(
                    ours.updates.mode,
                    &UpdateMode::ALL,
                    |v| match v {
                        UpdateMode::Ask => t("brthrhd.settings.about.mode.ask"),
                        UpdateMode::Install => t("brthrhd.settings.about.mode.install"),
                        UpdateMode::Off => t("brthrhd.settings.about.mode.off"),
                    },
                    |s, v| s.updates.mode = v,
                ),
            ))
            .child(section_header(t("brthrhd.settings.about.section.credits")))
            .child(settings_row(
                IconType::CodeSnippet02,
                "KEALXD",
                t("brthrhd.settings.about.author"),
                open(HOMEPAGE),
            ))
            .child(settings_row(IconType::CheckCircle, "MUNKO", t("brthrhd.settings.about.tester"), open(TESTER)))
            .child(settings_row(
                IconType::Cube01,
                t("brthrhd.settings.about.base.title"),
                t("brthrhd.settings.about.base.description"),
                open(ONECLIENT),
            ))
            .into_element()
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.about.updates",
        icon: IconType::Download01,
        title: "brthrhd.settings.about.mode.title",
        description: "brthrhd.settings.about.mode.description",
        keywords: &["update", "version", "automatic"],
        route: Route::SettingsAbout {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.about.credits",
        icon: IconType::InfoCircle,
        title: "brthrhd.settings.about.section.credits",
        description: "brthrhd.settings.about.base.title",
        keywords: &["credits", "about", "kealxd", "munko", "license", "licence"],
        route: Route::SettingsAbout {},
    }
}
