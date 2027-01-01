//! Says so when games would draw on the CPU, before someone wonders why everything is slow.

use std::sync::OnceLock;
use std::time::Duration;

use brthrhd::graphics::{Fix, is_software};
use freya::prelude::*;
use freya_winit::plugins::{FreyaPlugin, PluginEvent, PluginHandle};

use super::dialog::dialog;
use crate::components::{Button, copy_button};
use crate::hooks::{use_dispatch, use_settings_snapshot};
use crate::i18n::{t, tf};
use crate::theme::{colors, mono_font, rounded, text_size};

/// What the first window turned out to be drawn with
static RENDERER: OnceLock<(String, String)> = OnceLock::new();

/// Notes what the driver says when the window opens
pub struct GraphicsPlugin;

impl FreyaPlugin for GraphicsPlugin {
    fn plugin_id(&self) -> &'static str {
        "brthrhd-graphics"
    }

    fn on_event(&mut self, event: &mut PluginEvent, _handle: PluginHandle) {
        if let PluginEvent::WindowCreated { graphics_driver, gpu_name, .. } = event {
            RENDERER.get_or_init(|| {
                let (driver, renderer) = ((*graphics_driver).to_owned(), gpu_name.unwrap_or_default().to_owned());
                tracing::info!(driver, renderer, "graphics");
                (driver, renderer)
            });
        }
    }
}

/// What can be done about it, and what to type for it
fn advice(fix: &Fix) -> String {
    match fix {
        Fix::WindowsDriver => t("brthrhd.graphics.fix.windows").to_owned(),
        Fix::FlatpakNvidia { driver } => tf("brthrhd.graphics.fix.flatpak_nvidia", &[driver]),
        Fix::FlatpakUpdate => t("brthrhd.graphics.fix.flatpak").to_owned(),
        Fix::NvidiaReinstall { driver } => tf("brthrhd.graphics.fix.nvidia", &[driver]),
        Fix::NoDriver => t("brthrhd.graphics.fix.none").to_owned(),
    }
}

/// Something for a terminal, and the button that takes it along
fn typed(command: String, dispatch: crate::Actions) -> Element {
    rect()
        .horizontal()
        .width(Size::fill())
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(10.)
        .padding(Gaps::new(8., 8., 8., 12.))
        .corner_radius(rounded(8.))
        .background(colors::component_bg())
        .child(
            label()
                .text(command.clone())
                .width(Size::flex(1.))
                .font_family(mono_font())
                .font_size(text_size(12.))
                .color(colors::fg_primary()),
        )
        .child(copy_button(command, t("brthrhd.graphics.copied"), dispatch))
        .into_element()
}

#[derive(PartialEq)]
pub struct SlowGraphics;

impl Component for SlowGraphics {
    fn render(&self) -> impl IntoElement {
        let snapshot = use_settings_snapshot();
        let dispatch = use_dispatch();
        let mut found = use_state(|| None::<(String, Fix)>);
        use_hook(move || {
            spawn(async move {
                // the window is there first, its news a moment later
                for _ in 0..50 {
                    if let Some((driver, renderer)) = RENDERER.get() {
                        if is_software(driver, renderer) {
                            found.set(Some((renderer.clone(), Fix::here())));
                        }
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            });
        });
        let settings = &snapshot.settings;
        let Some((renderer, fix)) =
            found.read().clone().filter(|_| settings.seen_onboarding && !settings.brthrhd.ignore_software_gl)
        else {
            return rect().into_element();
        };
        let text = |text: String| label().text(text).font_size(text_size(13.)).line_height(1.45);
        let body = if renderer.is_empty() {
            t("brthrhd.graphics.body").to_string()
        } else {
            tf("brthrhd.graphics.body_named", &[&renderer])
        };
        let command = fix.command();
        let ignore = dispatch.clone();
        let buttons = rect()
            .horizontal()
            .width(Size::fill())
            .main_align(Alignment::End)
            .spacing(8.)
            .child(
                Button::new()
                    .ghost()
                    .on_press(move |_| {
                        ignore.edit_settings(|s| s.brthrhd.ignore_software_gl = true);
                        found.set(None);
                    })
                    .child(t("brthrhd.graphics.ignore")),
            )
            .child(Button::new().on_press(move |_| found.set(None)).child(t("brthrhd.graphics.ok")));
        dialog(
            540.,
            t("brthrhd.graphics.title"),
            None,
            move |()| found.set(None),
            [
                Some(text(body).color(colors::fg_primary()).into_element()),
                Some(text(advice(&fix)).color(colors::fg_secondary()).into_element()),
                command.map(|command| typed(command, dispatch.clone())),
                Some(buttons.into_element()),
            ]
            .into_iter()
            .flatten(),
        )
        .into_element()
    }
}
