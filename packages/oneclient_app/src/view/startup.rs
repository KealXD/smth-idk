use std::time::Duration;

use freya::{prelude::*, router::*};

use crate::Route;
use crate::components::Button;
use crate::hooks::use_dispatch;
use crate::hooks::{
    use_launcher, use_notifications_snapshot,
    use_settings_snapshot,
};
use crate::i18n::{t, tf};
use crate::theme::{colors, rounded, text_size};

/// There's no loading screen: the window opens on its first page. Only a start that hangs for this long, say on an
/// upgrade of the database, says in a line that it's still at it.
const QUIET: Duration = Duration::from_secs(4);

#[derive(PartialEq)]
struct RecoveryActions {
    snapshots: usize,
}

impl Component for RecoveryActions {
    fn render(&self) -> impl IntoElement {
        let actions = use_dispatch();
        let snapshots = self.snapshots;

        let restore = actions.clone();

        let mut row = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(8.)
            .child(
                Button::new()
                    .secondary()
                    .small()
                    .on_press(|_| crate::recovery::open_data_folder())
                    .text(t("oneclient.startup.recovery.open_data_folder")),
            );

        if snapshots > 0 {
            row = row.child(
                Button::new()
                    .primary()
                    .small()
                    .on_press(move |_| crate::recovery::restore_latest(&restore))
                    .text(t("oneclient.startup.recovery.restore_backup")),
            );
        }

        row.child(
            Button::new()
                .danger()
                .small()
                .on_press(move |_| crate::recovery::reset(&actions))
                .text(t("oneclient.startup.recovery.reset_database")),
        )
    }
}

#[derive(PartialEq)]
pub struct Startup;

impl Component for Startup {
    fn render(&self) -> impl IntoElement {
        let launcher = use_launcher();
        let settings = use_settings_snapshot();
        let notifications = use_notifications_snapshot();

        let mut slow = use_state(|| false);
        use_hook(move || {
            spawn(async move {
                tokio::time::sleep(QUIET).await;
                slow.set(true);
            });
        });

        let tells = launcher.error.is_some() || *slow.read();

        if launcher.needs_location {
            let _ = RouterContext::get().replace(Route::OnboardingWelcome {});
            return rect().into_element();
        }

        if launcher.ready {
            let destination = if !settings.settings.seen_onboarding {
                Route::OnboardingWelcome {}
            } else {
                Route::Home {}
            };

            let _ = RouterContext::get().replace(destination);
            return rect().into_element();
        }

        let active = notifications.inbox.iter().find(|entry| entry.is_loading);

        let (message, detail) = if let Some(err) = launcher.error.as_deref() {
            (t("oneclient.startup.error").to_string(), Some(err.to_string()))
        } else if let Some(entry) = active {
            let detail = entry
                .tasks
                .iter()
                .find(|t| t.total == 0 || t.current < t.total)
                .map(|t| t.label.clone())
                .or_else(|| entry.progress.map(|(c, t)| format!("{c} / {t}")));
            (entry.title.clone(), detail)
        } else {
            (t("oneclient.startup.starting").to_string(), None)
        };

        let is_error = launcher.error.is_some();

        let dot_color = if is_error {
            colors::danger()
        } else {
            colors::brand()
        };

        let loading_row = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(9.)
            .child(
                rect()
                    .width(Size::px(8.))
                    .height(Size::px(8.))
                    .corner_radius(rounded(4.))
                    .background(dot_color),
            )
            .child(
                label()
                    .text(message)
                    .font_size(text_size(14.))
                    .color(colors::fg_primary().with_a(180)),
            );

        let mut content = rect().center().vertical().spacing(14.).child(loading_row);

        if let Some(detail) = detail {
            content = content.child(
                label()
                    .text(detail)
                    .font_size(text_size(12.))
                    .max_lines(if is_error { 4 } else { 1 })
                    .color(colors::fg_secondary().with_a(180)),
            );
        }

        if is_error {
            content = content
                .child(rect().height(Size::px(6.)))
                .child(RecoveryActions {
                    snapshots: launcher.snapshots,
                })
                .child(
                    label()
                        .text(tf("oneclient.startup.data_safe", &[&launcher.data_dir]))
                        .font_size(text_size(11.))
                        .max_lines(2)
                        .color(colors::fg_secondary().with_a(130)),
                );
        }

        let content = content
            .position(Position::new_absolute())
            .width(Size::fill())
            .height(Size::fill())
            .center();

        rect()
            .width(Size::fill())
            .height(Size::fill())
            .background(colors::page())
            .window_drag()
            .maybe_child(tells.then_some(content))
            .into_element()
    }
}
