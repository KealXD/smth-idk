//! The BRTHRHD Client that this launcher grew out of, for those who'd rather have that one: finding the copy on
//! this computer, getting one, and opening it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::update::{self, Download, UpdateError};

pub const NAME: &str = "BRTHRHD Client";
const FEED_URL: &str = "https://github.com/KealXD/Fork-of-Freesm-onecleint-idk-what-i-did/raw/downloads/latest.json";
pub const PAGE_URL: &str = "https://github.com/KealXD/Fork-of-Freesm-onecleint-idk-what-i-did/tree/downloads";
const FLATPAK_ID: &str = "io.github.KealXD.BRTHRHDClient";
/// Where its installer puts it, below the programs of this user
#[cfg(windows)]
const FOLDER: &str = "BRTHRHD";
const PROGRAM: &str = if cfg!(windows) { "brthrhd.exe" } else { "brthrhd" };

/// A copy on this computer
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// For the player to see where it is
    pub place: String,
}

impl Found {
    fn at(program: &Path) -> Option<Self> {
        program.is_file().then(|| Self {
            place: program.display().to_string(),
            program: program.to_path_buf(),
            args: Vec::new(),
        })
    }

    pub fn open(&self) -> std::io::Result<()> {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        // it looks for its files next to itself and in the folder it starts in
        if self.args.is_empty()
            && let Some(folder) = self.program.parent()
        {
            command.current_dir(folder);
        }
        oneclient_common::process::strip_appimage_env(&mut command);
        command.spawn().map(drop)
    }
}

/// What the player picked counts first: the program itself, or the folder with it
fn picked(path: &Path) -> Option<Found> {
    if path.is_dir() {
        return Found::at(&path.join(PROGRAM)).or_else(|| Found::at(&path.join("bin").join(PROGRAM)));
    }
    Found::at(path)
}

/// Whether this could be the old launcher, so that the wrong program isn't opened every time
#[must_use]
pub fn is_it(path: &Path) -> bool {
    picked(path).is_some_and(|found| {
        found.program.file_stem().is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("brthrhd"))
            && std::env::current_exe().map_or(true, |own| own != found.program)
            && !found.program.file_stem().is_some_and(|name| name.to_string_lossy().contains("reincarnated"))
    })
}

/// Looks where it usually is. May take a moment, so not for the thread that draws
#[must_use]
pub fn find(path: Option<&Path>) -> Option<Found> {
    if let Some(found) = path.and_then(picked) {
        return Some(found);
    }
    #[cfg(windows)]
    {
        installed_on_windows()
    }
    #[cfg(not(windows))]
    {
        flatpak().or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH")?).find_map(|folder| Found::at(&folder.join(PROGRAM)))
        })
    }
}

#[cfg(windows)]
fn installed_on_windows() -> Option<Found> {
    let told = windows_registry::CURRENT_USER
        .open(format!(r"Software\{FOLDER}"))
        .and_then(|key| key.get_string("InstallDir"))
        .ok()
        .map(PathBuf::from);
    let usual = std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Programs").join(FOLDER));
    told.into_iter().chain(usual).find_map(|dir| Found::at(&dir.join(PROGRAM)))
}

#[cfg(not(windows))]
fn host(program: &str) -> Command {
    if Path::new("/.flatpak-info").is_file() {
        let mut command = Command::new("flatpak-spawn");
        command.args(["--host", program]);
        command
    } else {
        let mut command = Command::new(program);
        oneclient_common::process::strip_appimage_env(&mut command);
        command
    }
}

#[cfg(not(windows))]
fn flatpak() -> Option<Found> {
    let there = host("flatpak").args(["info", FLATPAK_ID]).output().is_ok_and(|out| out.status.success());
    there.then(|| {
        let run = host("flatpak");
        let mut args: Vec<OsString> = run.get_args().map(OsString::from).collect();
        args.extend(["run", FLATPAK_ID].map(OsString::from));
        Found { program: run.get_program().into(), args, place: format!("Flatpak ({FLATPAK_ID})") }
    })
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Feed {
    version: String,
    downloads: std::collections::HashMap<String, Download>,
}

/// What can be fetched for this computer
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub version: String,
    pub download: Download,
}

const fn package() -> &'static str {
    if cfg!(windows) { "windows-installer" } else { "linux-flatpak" }
}

fn offer(feed: Feed) -> Option<Offer> {
    let download = feed.downloads.get(package())?.clone();
    (download.url.starts_with("https://") && download.sha256.len() == 64)
        .then_some(Offer { version: feed.version, download })
}

pub async fn newest(http: &reqwest::Client) -> Result<Option<Offer>, UpdateError> {
    let text = http.get(FEED_URL).header("cache-control", "no-cache").send().await?.error_for_status()?.text().await?;
    Ok(offer(serde_json::from_str(&text)?))
}

/// Installs what was fetched. On Windows its own installer comes up, and this returns once it is done
pub fn install(file: &Path) -> Result<(), UpdateError> {
    #[cfg(windows)]
    {
        let done = Command::new(file).status()?;
        if done.success() { Ok(()) } else { Err(UpdateError::Install("the installer was closed".into())) }
    }
    #[cfg(not(windows))]
    {
        // a copy for this user alone needs no password
        let out =
            host("flatpak").args(["install", "--user", "-y", "--noninteractive", "--reinstall", "--bundle"]).arg(file).output()?;
        if out.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(UpdateError::Install(if said.is_empty() { "flatpak couldn't install it".into() } else { said }))
    }
}

/// Fetches the newest version and installs it
pub async fn get(
    http: &reqwest::Client,
    offer: &Offer,
    folder: &Path,
    progress: impl FnMut(u64, u64),
) -> Result<(), UpdateError> {
    let file = update::download(http, &offer.download, folder, progress).await?;
    let installer = file.clone();
    let done = tokio::task::spawn_blocking(move || install(&installer)).await;
    let _ = tokio::fs::remove_file(file).await;
    done.map_err(|err| UpdateError::Install(err.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_copy_that_was_picked() {
        let dir = std::env::temp_dir().join(format!("brthrhd-alternate-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        assert_eq!(picked(&dir), None);
        let program = dir.join("bin").join(PROGRAM);
        std::fs::write(&program, "").unwrap();
        assert_eq!(picked(&dir).unwrap().program, program);
        assert_eq!(find(Some(&program)).unwrap().program, program);
        assert!(is_it(&dir) && is_it(&program));

        let other = dir.join("minecraft.exe");
        std::fs::write(&other, "").unwrap();
        assert!(!is_it(&other));
        let ours = dir.join("brthrhd-reincarnated.exe");
        std::fs::write(&ours, "").unwrap();
        assert!(!is_it(&ours), "not this launcher itself");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_its_feed() {
        let text = format!(
            r#"{{"build":60,"version":"alpha1.12.0.0","downloads":{{"{}":{{"url":"https://x.example/a","sha256":"{}"}}}}}}"#,
            package(),
            "a".repeat(64)
        );
        assert_eq!(offer(serde_json::from_str(&text).unwrap()).unwrap().version, "alpha1.12.0.0");
        assert_eq!(offer(Feed::default()), None);
    }
}
