use std::path::PathBuf;

use brthrhd::alternate::{self, Found, Offer};
use freya::prelude::*;

use super::use_ours;
use crate::Route;
use crate::components::{Button, IconType};
use crate::hooks::{run_to_end, use_dispatch};
use crate::i18n::{t, tf};
use crate::layout::SearchItem;
use crate::theme::colors;
use crate::ui::note;
use crate::view::app::settings::{
    first_section_header, section_header, settings_page, settings_row, settings_row_disabled,
};

#[derive(Clone, PartialEq)]
enum Looking {
    Yes,
    Done(Option<Found>),
}

#[derive(PartialEq)]
pub struct SettingsAlternateVersion;

impl Component for SettingsAlternateVersion {
    fn render(&self) -> impl IntoElement {
        let (ours, edit) = use_ours();
        let dispatch = use_dispatch();
        let path = ours.alternate.path.clone();
        let mut found = use_state(|| Looking::Yes);
        let mut offer = use_state(|| None::<Offer>);
        let mut busy = use_state(|| None::<String>);
        let mut error = use_state(|| None::<String>);
        let mut looks = use_state(|| 0u32);

        use_side_effect_with_deps(&(path.clone(), *looks.read()), move |(path, _)| {
            let path = path.clone();
            spawn(async move {
                let here = tokio::task::spawn_blocking(move || alternate::find(path.as_deref())).await.unwrap_or_default();
                let missing = here.is_none();
                found.set(Looking::Done(here));
                if missing && offer.peek().is_none() {
                    let Ok(state) = crate::launcher::state() else { return };
                    match alternate::newest(state.services.requester.http()).await {
                        Ok(newest) => offer.set(newest),
                        Err(err) => tracing::warn!("couldn't look for the BRTHRHD Client: {err}"),
                    }
                }
            });
        });

        let here = found.read().clone();
        let playing = crate::hooks::use_game_snapshot().stages.values().any(|s| *s == oneclient_events::LaunchStage::Running);

        let open = {
            let here = here.clone();
            move |_| {
                let Looking::Done(Some(copy)) = here.clone() else { return };
                match copy.open() {
                    // two of them would only get in each other's way, except while a game still runs
                    Ok(()) if playing => crate::platform::hide_window(),
                    Ok(()) => crate::platform::quit(),
                    Err(err) => error.set(Some(tf("brthrhd.alternate.failed", &[&err]))),
                }
            }
        };

        let get = {
            let events = dispatch.events();
            move |_| {
                let Some(offer) = offer.peek().clone() else {
                    crate::platform::open_url(alternate::PAGE_URL);
                    return;
                };
                if busy.peek().is_some() {
                    return;
                }
                let (Ok(state), Ok(folder)) = (crate::launcher::state(), oneclient_common::paths::caches_dir()) else {
                    return;
                };
                error.set(None);
                busy.set(Some(tf("brthrhd.alternate.fetching", &[&offer.version])));
                let events = events.clone();
                let work = async move {
                    let id = uuid::Uuid::new_v4();
                    let label = tf("brthrhd.alternate.fetching", &[&offer.version]);
                    events.progress(id, &label, 0, 0);
                    let http = state.services.requester.http().clone();
                    let mut last = 0;
                    let done = alternate::get(&http, &offer, &folder.join("alternate"), |got, total| {
                        if got - last > 512 * 1024 || got == total {
                            last = got;
                            events.progress(id, &label, got, total);
                        }
                    })
                    .await;
                    match &done {
                        Ok(()) => events.finish_progress(id, t("brthrhd.alternate.fetched"), alternate::NAME.to_owned()),
                        Err(err) => events.fail_progress(id, t("brthrhd.alternate.not_fetched"), err.to_string()),
                    }
                    done
                };
                run_to_end(work, move |done| {
                    busy.set(None);
                    if let Err(err) = done {
                        error.set(Some(err.to_string()));
                    }
                    let next = *looks.peek() + 1;
                    looks.set(next);
                });
            }
        };

        let pick = {
            let edit = edit.clone();
            move |_| {
                let edit = edit.clone();
                spawn(async move {
                    let dialog = rfd::AsyncFileDialog::new().set_title(t("brthrhd.alternate.pick"));
                    let Some(file) = dialog.pick_file().await else { return };
                    let path: PathBuf = file.path().to_path_buf();
                    if alternate::is_it(&path) {
                        error.set(None);
                        edit.change(|s| s.alternate.path = Some(path));
                    } else {
                        error.set(Some(t("brthrhd.alternate.not_it").to_owned()));
                    }
                });
            }
        };

        let installed = matches!(here, Looking::Done(Some(_)));
        let place = match (&here, busy.read().clone()) {
            (_, Some(busy)) => busy,
            (Looking::Yes, _) => t("brthrhd.alternate.looking").to_owned(),
            (Looking::Done(Some(copy)), _) => tf("brthrhd.alternate.found", &[&copy.place]),
            (Looking::Done(None), _) => t("brthrhd.alternate.none").to_owned(),
        };
        let action = if installed {
            Button::new().primary().small().on_press(open).text(t("brthrhd.alternate.open"))
        } else {
            Button::new()
                .primary()
                .small()
                .disabled(here == Looking::Yes || busy.read().is_some())
                .on_press(get)
                .text(t("brthrhd.alternate.get"))
        };
        let always = if installed {
            settings_row(
                IconType::RefreshCcw02,
                t("brthrhd.alternate.always.title"),
                t("brthrhd.alternate.always.description"),
                edit.switch(ours.alternate.use_it, |s, on| s.alternate.use_it = on),
            )
            .into_element()
        } else {
            settings_row_disabled(
                IconType::RefreshCcw02,
                t("brthrhd.alternate.always.title"),
                t("brthrhd.alternate.always.missing"),
                edit.switch(false, |_, _| {}).disabled(true),
            )
            .into_element()
        };

        settings_page()
            .child(first_section_header(t("brthrhd.alternate.section")))
            .child(note(t("brthrhd.alternate.about").to_owned(), colors::brand()))
            .child(settings_row(IconType::ClockRewind, t("brthrhd.alternate.title"), place, action))
            .child(always)
            .maybe_child(error.read().clone().map(|why| note(why, colors::danger())))
            .child(section_header(t("brthrhd.alternate.section.more")))
            .child(settings_row(
                IconType::Folder,
                t("brthrhd.alternate.own.title"),
                path.as_ref()
                    .map_or_else(|| t("brthrhd.alternate.own.description").to_owned(), |p| p.display().to_string()),
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .maybe_child(path.is_some().then(|| {
                        let edit = edit.clone();
                        Button::new()
                            .ghost()
                            .small()
                            .on_press(move |_| edit.change(|s| s.alternate.path = None))
                            .text(t("oneclient.common.reset"))
                    }))
                    .child(Button::new().secondary().small().on_press(pick).text(t("brthrhd.alternate.pick"))),
            ))
            .child(settings_row(
                IconType::DownloadCloud02,
                t("brthrhd.alternate.move.title"),
                t("brthrhd.alternate.move.description"),
                Button::new()
                    .secondary()
                    .small()
                    .on_press(|_| {
                        let _ = freya::router::RouterContext::get().push(Route::Clusters {});
                    })
                    .text(t("brthrhd.alternate.move.open")),
            ))
            .into_element()
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.alternate",
        icon: IconType::ClockRewind,
        title: "brthrhd.settings.tab.alternate",
        description: "brthrhd.alternate.about",
        keywords: &["old", "classic", "previous", "freesm", "prism", "brthrhd client", "alternate"],
        route: Route::SettingsAlternateVersion {},
    }
}
