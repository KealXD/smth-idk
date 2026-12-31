use std::path::PathBuf;
use std::time::Duration;

use brthrhd::settings::UpdateMode;
use brthrhd::update::{self, Next, Update};
use oneclient_events::{Choice, EventBus, Prompt};
use uuid::Uuid;

use crate::constants::RELEASES_URL;
use crate::i18n::{t, tf};

pub const UPDATE_CHOICE_INSTALL: &str = "update.install";
pub const UPDATE_CHOICE_SKIP: &str = "update.skip";

const FIRST_CHECK: Duration = Duration::from_secs(8);
const CHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
const PROGRESS_STEP: u64 = 256 * 1024;

#[derive(Clone, Copy)]
enum UpdateAnswer {
    Install,
    Skip,
}

fn update_prompt(update: &Update) -> Prompt<UpdateAnswer> {
    let mut body = tf("oneclient.updater.prompt.body", &[&update.version]);
    for note in &update.notes {
        body.push_str("\n• ");
        body.push_str(note);
    }
    Prompt::new(t("oneclient.updater.available.title"), body)
        .option(
            Choice::primary(UPDATE_CHOICE_INSTALL, t("oneclient.updater.prompt.install")),
            UpdateAnswer::Install,
        )
        .option(
            Choice::new(UPDATE_CHOICE_SKIP, t("brthrhd.updater.skip")),
            UpdateAnswer::Skip,
        )
        .dismiss(t("oneclient.updater.prompt.not_now"))
}

/// Looks for a newer version soon after the start, and now and then for as long as the launcher stays open
pub fn watch_for_updates(events: EventBus) {
    tokio::spawn(async move {
        update::clean_up();
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if let Err(err) = check(&events, false).await {
                tracing::warn!("update check failed: {err:#}");
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// The player asked for it, so they hear about it whatever comes out
pub fn check_now(events: EventBus) {
    tokio::spawn(async move {
        match check(&events, true).await {
            Ok(true) => {}
            Ok(false) => {
                events
                    .notify(tf("brthrhd.updater.newest", &[&env!("CARGO_PKG_VERSION")]))
                    .send();
            }
            Err(err) => {
                tracing::warn!("update check failed: {err:#}");
                events.notify(t("brthrhd.updater.check_failed")).body(err.to_string()).send();
            }
        }
    });
}

fn http() -> reqwest::Client {
    crate::launcher::state()
        .map_or_else(|_| reqwest::Client::new(), |state| state.services.requester.http().clone())
}

/// Whether there is a newer version
async fn check(events: &EventBus, asked: bool) -> anyhow::Result<bool> {
    // settings can't be read when the launcher failed to start, which is when an update is needed most
    let settings = crate::launcher::state().map(|state| state.settings.read().brthrhd.updates.clone()).unwrap_or_default();
    if !asked && settings.mode == UpdateMode::Off {
        return Ok(false);
    }
    let http = http();
    let Some(update) = update::check(&http, env!("CARGO_PKG_VERSION")).await? else {
        tracing::info!("no update available");
        return Ok(false);
    };
    tracing::info!("update available: {}", update.version);

    // not while somebody plays, nor about a version they said to skip
    if !asked && (playing() || settings.skipped == update.version) {
        return Ok(true);
    }
    let Some((package, download)) = update.package.clone() else {
        notify_manual_update(events, &update.version, &update.page);
        return Ok(true);
    };
    if asked || settings.mode == UpdateMode::Ask {
        match events.ask(update_prompt(&update)).await?.map(|answer| answer.value) {
            Some(UpdateAnswer::Install) => {}
            Some(UpdateAnswer::Skip) => {
                if let Ok(state) = crate::launcher::state() {
                    let version = update.version.clone();
                    oneclient_core::additions::change_settings(&state, move |s| s.updates.skipped = version).await;
                }
                return Ok(true);
            }
            None => return Ok(true),
        }
    }

    let progress_id = Uuid::new_v4();
    let label = tf("oneclient.updater.downloading", &[&update.version]);
    events.progress(progress_id, &label, 0, 0);
    let mut last = 0u64;
    let done: anyhow::Result<Next> = async {
        let file = update::download(&http, &download, &folder()?, |got, total| {
            if got - last >= PROGRESS_STEP || got == total {
                last = got;
                events.progress(progress_id, &label, got, total);
            }
        })
        .await?;
        Ok(tokio::task::spawn_blocking(move || update::install(package, &file)).await??)
    }
    .await;

    let next = match done {
        Ok(next) => next,
        Err(err) => {
            events.fail_progress(
                progress_id,
                t("oneclient.updater.failed.title"),
                format!("{err}\n{}", tf("oneclient.updater.manual.body", &[&update.version, &update.page])),
            );
            return Err(err);
        }
    };
    events.finish_progress(
        progress_id,
        t("oneclient.updater.finished.title"),
        tf("oneclient.updater.finished.body", &[&update.version]),
    );
    match next {
        Next::CloseForInstaller => oneclient_cli::ipc::send(oneclient_cli::ipc::IpcCommand::Quit),
        Next::Restart(program, args) => {
            // a launcher that an update replaced on its own waits for the player to close it
            if asked || settings.mode == UpdateMode::Ask {
                crate::platform::start_after_quit(program, args);
                oneclient_cli::ipc::send(oneclient_cli::ipc::IpcCommand::Quit);
            }
        }
    }
    Ok(true)
}

fn playing() -> bool {
    crate::launcher::state().is_ok_and(|state| !state.games.running_ids().is_empty())
}

fn folder() -> anyhow::Result<PathBuf> {
    Ok(oneclient_common::paths::caches_dir()?.join("updates"))
}

fn notify_manual_update(events: &EventBus, version: &str, page: &str) {
    events
        .notify(t("oneclient.updater.available.title"))
        .body(tf("oneclient.updater.manual.body", &[&version, &page]))
        .link(page)
        .send();
}

/// Debug-only drives the full auto-update UX
pub fn spawn_simulated_update() {
    tokio::spawn(async move {
        if let Err(err) = run_simulated_update().await {
            tracing::warn!("simulated update failed: {err:#}");
        }
    });
}

async fn run_simulated_update() -> anyhow::Result<()> {
    const FAKE_TOTAL: u64 = 48 * 1024 * 1024;

    let update = Update {
        version: "9999.9999.9999".into(),
        date: String::new(),
        notes: vec!["Nothing, this is a rehearsal".into()],
        page: RELEASES_URL.into(),
        package: None,
    };
    let events = crate::launcher::state()?.services.events.clone();

    if events.ask(update_prompt(&update)).await?.is_none() {
        tracing::info!("user declined simulated update");
        return Ok(());
    }

    let progress_id = Uuid::new_v4();
    let label = tf("oneclient.updater.downloading", &[&update.version]);

    let mut downloaded = 0u64;
    events.progress(progress_id, &label, downloaded, FAKE_TOTAL);
    while downloaded < FAKE_TOTAL {
        downloaded = (downloaded + PROGRESS_STEP * 8).min(FAKE_TOTAL);
        events.progress(progress_id, &label, downloaded, FAKE_TOTAL);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    events.finish_progress(
        progress_id,
        t("oneclient.updater.finished.title"),
        tf("oneclient.updater.finished.body", &[&update.version]),
    );

    Ok(())
}

/// Debug-only shows the notify-only toast that non-self-updatable installs get
pub fn simulate_manual_update_toast() {
    match crate::launcher::state() {
        Ok(state) => notify_manual_update(&state.services.events, "9999.9999.9999", RELEASES_URL),
        Err(err) => tracing::warn!("simulated update toast failed: {err:#}"),
    }
}
