use std::path::PathBuf;

use brthrhd::settings::{Backdrop, ButtonStyle, ImageFit, LaunchStyle, Look, PanelSide};
use freya::prelude::*;

use super::{Edit, use_ours, use_text_setting};
use crate::Route;
use crate::components::{Button, IconType, TextInput};
use crate::i18n::t;
use crate::layout::SearchItem;
use crate::view::app::settings::{
    first_section_header, section_header, settings_control_width, settings_page, settings_row,
};

const DIM: &[u32] = &[0, 10, 20, 25, 30, 40, 50, 60, 70, 80, 90];
const BLUR: &[u32] = &[0, 2, 4, 8, 12, 16, 24, 32, 40];

#[derive(PartialEq)]
pub struct SettingsLobby;

impl Component for SettingsLobby {
    fn render(&self) -> impl IntoElement {
        let (ours, edit) = use_ours();
        let home = ours.home.clone();
        let text = use_text_setting(
            &edit,
            {
                let now = home.launch_text.clone();
                move || now
            },
            |s, typed| s.home.launch_text = typed.chars().take(24).collect(),
        );
        let solid = use_text_setting(
            &edit,
            {
                let now = home.solid.clone();
                move || now
            },
            |s, typed| {
                let typed = typed.trim_start_matches('#').to_lowercase();
                if brthrhd::name_colours::from_hex(&typed).is_some() {
                    s.home.solid = format!("#{typed}");
                }
            },
        );
        let of_image = matches!(home.backdrop, Backdrop::Image | Backdrop::Screenshot | Backdrop::Artwork);

        settings_page()
            .child(first_section_header(t("brthrhd.settings.lobby.section.look")))
            .child(settings_row(
                IconType::Colors,
                t("brthrhd.settings.lobby.look.title"),
                t("brthrhd.settings.lobby.look.description"),
                edit.choice(
                    ours.look,
                    Look::ALL,
                    |v| match v {
                        Look::Standard => t("brthrhd.settings.lobby.look.standard"),
                        Look::Tungsten => t("brthrhd.settings.lobby.look.tungsten"),
                        Look::Platinum => t("brthrhd.settings.lobby.look.platinum"),
                    },
                    |s, v| s.look = v,
                ),
            ))
            .child(settings_row(
                IconType::Loading02,
                t("brthrhd.settings.lobby.splash.title"),
                t("brthrhd.settings.lobby.splash.description"),
                edit.switch(ours.splash.enabled, |s, on| s.splash.enabled = on),
            ))
            .child(settings_row(
                IconType::Rocket02,
                t("brthrhd.settings.lobby.launch.title"),
                t("brthrhd.settings.lobby.launch.description"),
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .child(edit.choice(ours.launch_style, LaunchStyle::ALL, launch_name, |s, v| s.launch_style = v))
                    .maybe_child((ours.launch_style != LaunchStyle::Off).then(|| {
                        Button::new()
                            .secondary()
                            .small()
                            .on_press(move |_| crate::brthrhd::launch_show::preview(ours.launch_style))
                            .text(t("brthrhd.settings.lobby.launch.preview"))
                    })),
            ))
            .child(section_header(t("brthrhd.settings.lobby.section.home")))
            .child(settings_row(
                IconType::Users01,
                t("brthrhd.settings.lobby.enabled.title"),
                t("brthrhd.settings.lobby.enabled.description"),
                edit.switch(home.lobby, |s, on| s.home.lobby = on),
            ))
            .child(settings_row(
                IconType::Cube01,
                t("brthrhd.settings.lobby.model.title"),
                t("brthrhd.settings.lobby.model.description"),
                edit.switch(home.player_model, |s, on| s.home.player_model = on),
            ))
            .child(settings_row(
                IconType::RefreshCw01,
                t("brthrhd.settings.lobby.animate.title"),
                t("brthrhd.settings.lobby.animate.description"),
                edit.switch(home.animate_model, |s, on| s.home.animate_model = on),
            ))
            .child(settings_row(
                IconType::Users01,
                t("brthrhd.settings.lobby.party.title"),
                t("brthrhd.settings.lobby.party.description"),
                edit.switch(home.party_in_scene, |s, on| s.home.party_in_scene = on),
            ))
            .child(settings_row(
                IconType::LayoutRight,
                t("brthrhd.settings.lobby.panel.title"),
                t("brthrhd.settings.lobby.panel.description"),
                edit.choice(
                    home.panel,
                    PanelSide::ALL,
                    |v| match v {
                        PanelSide::Right => t("brthrhd.settings.lobby.panel.right"),
                        PanelSide::Left => t("brthrhd.settings.lobby.panel.left"),
                        PanelSide::Hidden => t("brthrhd.settings.lobby.panel.hidden"),
                    },
                    |s, v| s.home.panel = v,
                ),
            ))
            .child(settings_row(
                IconType::FaceSmile,
                t("brthrhd.settings.lobby.greeting.title"),
                t("brthrhd.settings.lobby.greeting.description"),
                edit.switch(home.greeting, |s, on| s.home.greeting = on),
            ))
            .child(settings_row(
                IconType::InfoCircle,
                t("brthrhd.settings.lobby.details.title"),
                t("brthrhd.settings.lobby.details.description"),
                edit.switch(home.details, |s, on| s.home.details = on),
            ))
            .child(settings_row(
                IconType::Globe01,
                t("brthrhd.settings.lobby.quick_play.title"),
                t("brthrhd.settings.lobby.quick_play.description"),
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .maybe_child((!home.recent_servers.is_empty()).then(|| {
                        let edit = edit.clone();
                        Button::new()
                            .secondary()
                            .small()
                            .on_press(move |_| edit.change(|s| s.home.recent_servers.clear()))
                            .text(t("brthrhd.settings.lobby.quick_play.forget"))
                    }))
                    .child(edit.switch(home.quick_play, |s, on| s.home.quick_play = on)),
            ))
            .child(section_header(t("brthrhd.settings.lobby.section.button")))
            .child(settings_row(
                IconType::Pencil01,
                t("brthrhd.settings.lobby.text.title"),
                t("brthrhd.settings.lobby.text.description"),
                TextInput::new(text).placeholder(t("brthrhd.lobby.play")).width(settings_control_width()),
            ))
            .child(settings_row(
                IconType::PaintPour,
                t("brthrhd.settings.lobby.button.title"),
                t("brthrhd.settings.lobby.button.description"),
                edit.choice(
                    home.launch_style,
                    ButtonStyle::ALL,
                    |v| match v {
                        ButtonStyle::Gradient => t("brthrhd.settings.lobby.button.gradient"),
                        ButtonStyle::Filled => t("brthrhd.settings.lobby.button.filled"),
                        ButtonStyle::Outline => t("brthrhd.settings.lobby.button.outline"),
                    },
                    |s, v| s.home.launch_style = v,
                ),
            ))
            .child(settings_row(
                IconType::Play,
                t("brthrhd.settings.lobby.ask.title"),
                t("brthrhd.settings.lobby.ask.description"),
                edit.switch(home.launch_ask, |s, on| s.home.launch_ask = on),
            ))
            .child(section_header(t("brthrhd.settings.lobby.section.backdrop")))
            .child(settings_row(
                IconType::Eye,
                t("brthrhd.settings.lobby.backdrop.title"),
                t("brthrhd.settings.lobby.backdrop.description"),
                edit.choice(home.backdrop, Backdrop::ALL, backdrop_name, |s, v| s.home.backdrop = v),
            ))
            .maybe_child((home.backdrop == Backdrop::Image).then(|| {
                let place = home
                    .image
                    .as_ref()
                    .map_or_else(|| t("brthrhd.settings.lobby.image.none").to_owned(), |p| p.display().to_string());
                settings_row(
                    IconType::File02,
                    t("brthrhd.settings.lobby.image.title"),
                    place,
                    Button::new()
                        .secondary()
                        .small()
                        .on_press({
                            let edit = edit.clone();
                            move |_| pick_image(edit.clone())
                        })
                        .text(t("brthrhd.settings.lobby.image.pick")),
                )
            }))
            .maybe_child(of_image.then(|| {
                settings_row(
                    IconType::Maximize01,
                    t("brthrhd.settings.lobby.fit.title"),
                    t("brthrhd.settings.lobby.fit.description"),
                    edit.choice(
                        home.image_fit,
                        ImageFit::ALL,
                        |v| match v {
                            ImageFit::Cover => t("brthrhd.settings.lobby.fit.cover"),
                            ImageFit::Contain => t("brthrhd.settings.lobby.fit.contain"),
                            ImageFit::Stretch => t("brthrhd.settings.lobby.fit.stretch"),
                            ImageFit::Tile => t("brthrhd.settings.lobby.fit.tile"),
                            ImageFit::Center => t("brthrhd.settings.lobby.fit.center"),
                        },
                        |s, v| s.home.image_fit = v,
                    ),
                )
            }))
            .maybe_child((home.backdrop == Backdrop::Solid).then(|| {
                settings_row(
                    IconType::PaintPour,
                    t("brthrhd.settings.lobby.solid.title"),
                    t("brthrhd.settings.lobby.solid.description"),
                    TextInput::new(solid).placeholder("#15131d").width(settings_control_width()),
                )
            }))
            .child(settings_row(
                IconType::Moon01,
                t("brthrhd.settings.lobby.dim.title"),
                t("brthrhd.settings.lobby.dim.description"),
                edit.step(home.dim.into(), DIM, "%", |s, v| s.home.dim = v as u8),
            ))
            .child(settings_row(
                IconType::Eye,
                t("brthrhd.settings.lobby.blur.title"),
                t("brthrhd.settings.lobby.blur.description"),
                edit.step(home.blur.into(), BLUR, " px", |s, v| s.home.blur = v as u8),
            ))
            .into_element()
    }
}

pub(crate) fn launch_name(style: LaunchStyle) -> &'static str {
    match style {
        LaunchStyle::Jet => t("brthrhd.launch.jet"),
        LaunchStyle::Cannon => t("brthrhd.launch.cannon"),
        LaunchStyle::Elevator => t("brthrhd.launch.elevator"),
        LaunchStyle::Strike => t("brthrhd.launch.strike"),
        LaunchStyle::Random => t("brthrhd.launch.random"),
        LaunchStyle::Off => t("brthrhd.launch.off"),
    }
}

fn backdrop_name(backdrop: Backdrop) -> &'static str {
    match backdrop {
        Backdrop::Hills => t("brthrhd.settings.lobby.backdrop.hills"),
        Backdrop::Sunset => t("brthrhd.settings.lobby.backdrop.sunset"),
        Backdrop::Night => t("brthrhd.settings.lobby.backdrop.night"),
        Backdrop::Cherry => t("brthrhd.settings.lobby.backdrop.cherry"),
        Backdrop::Nether => t("brthrhd.settings.lobby.backdrop.nether"),
        Backdrop::End => t("brthrhd.settings.lobby.backdrop.end"),
        Backdrop::Artwork => t("brthrhd.settings.lobby.backdrop.artwork"),
        Backdrop::Screenshot => t("brthrhd.settings.lobby.backdrop.screenshot"),
        Backdrop::Image => t("brthrhd.settings.lobby.backdrop.image"),
        Backdrop::Solid => t("brthrhd.settings.lobby.backdrop.solid"),
    }
}

fn pick_image(edit: Edit) {
    spawn(async move {
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(t("brthrhd.settings.lobby.image.pick"))
            .add_filter("PNG, JPEG", &["png", "jpg", "jpeg"]);
        if let Some(start) = oneclient_common::paths::picker_start_dir() {
            dialog = dialog.set_directory(start);
        }
        if let Some(file) = dialog.pick_file().await {
            let path: PathBuf = file.path().to_path_buf();
            edit.change(|s| s.home.image = Some(path));
        }
    });
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.lobby.look",
        icon: IconType::Colors,
        title: "brthrhd.settings.lobby.look.title",
        description: "brthrhd.settings.lobby.look.description",
        keywords: &["tungsten", "platinum", "theme", "look", "vladistan"],
        route: Route::SettingsLobby {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.lobby.launch",
        icon: IconType::Rocket02,
        title: "brthrhd.settings.lobby.launch.title",
        description: "brthrhd.settings.lobby.launch.description",
        keywords: &["launch", "sequence", "animation", "jet", "cannon", "elevator", "strike"],
        route: Route::SettingsLobby {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.lobby.enabled",
        icon: IconType::Users01,
        title: "brthrhd.settings.lobby.enabled.title",
        description: "brthrhd.settings.lobby.enabled.description",
        keywords: &["lobby", "home", "party"],
        route: Route::SettingsLobby {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.lobby.backdrop",
        icon: IconType::Eye,
        title: "brthrhd.settings.lobby.backdrop.title",
        description: "brthrhd.settings.lobby.backdrop.description",
        keywords: &["background", "wallpaper", "image", "scenery"],
        route: Route::SettingsLobby {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.lobby.splash",
        icon: IconType::Loading02,
        title: "brthrhd.settings.lobby.splash.title",
        description: "brthrhd.settings.lobby.splash.description",
        keywords: &["splash", "loading screen", "intro"],
        route: Route::SettingsLobby {},
    }
}
