//! Finding, fetching and putting in place newer versions of the launcher. Every release holds the packages and a small
//! file that describes it (packaging/make_feed.py writes that).

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::version;

pub const PAGE_URL: &str = "https://github.com/KealXD/smth-idk/releases/latest";
pub const FEED_URL: &str = "https://github.com/KealXD/smth-idk/releases/latest/download/latest.json";
pub const CHANGELOG_URL: &str = "https://github.com/KealXD/smth-idk/releases/latest/download/changelog.json";

/// Next to the program, it makes the launcher keep everything in its own folder
pub const PORTABLE_MARK: &str = "portable.txt";

/// What a copy of the program that has been replaced is called until it can be removed
const OLD: &str = "old";

/// Where a portable copy keeps everything: in its own folder, so that it can move to another drive or PC
#[must_use]
pub fn portable_dir() -> Option<PathBuf> {
    portable_in(std::env::current_exe().ok()?.parent()?)
}

fn portable_in(folder: &Path) -> Option<PathBuf> {
    let data = folder.join("data");
    // a folder that can't be written to would only make the launcher fail
    (folder.join(PORTABLE_MARK).is_file() && std::fs::create_dir_all(&data).is_ok()).then_some(data)
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("the update information could not be read: {0}")]
    Feed(#[from] serde_json::Error),
    #[error("the downloaded update is damaged (its checksum doesn't match), please try again later")]
    Damaged,
    #[error("the update can't be unpacked: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("{0}")]
    Install(String),
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Feed {
    version: String,
    date: String,
    notes: Vec<String>,
    page: String,
    downloads: HashMap<String, Download>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Download {
    pub url: String,
    pub sha256: String,
}

/// How this copy of the launcher got here, which decides how it is replaced
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    WindowsInstaller,
    WindowsPortable,
    Flatpak,
    AppImage,
}

impl Package {
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::WindowsInstaller => "windows-installer",
            Self::WindowsPortable => "windows-portable",
            Self::Flatpak => "linux-flatpak",
            Self::AppImage => "linux-appimage",
        }
    }

    /// Nothing for a copy that somebody built or that a package manager looks after
    #[must_use]
    pub fn current() -> Option<Self> {
        if cfg!(debug_assertions)
            || std::env::var_os("BRTHRHD_DISABLE_AUTOUPDATE").is_some_and(|v| v == "1")
        {
            return None;
        }
        if cfg!(windows) {
            let folder = std::env::current_exe().ok()?.parent()?.to_path_buf();
            return if folder.join(PORTABLE_MARK).is_file() {
                Some(Self::WindowsPortable)
            } else if folder.join("uninstall.exe").is_file() {
                Some(Self::WindowsInstaller)
            } else {
                None
            };
        }
        if Path::new("/.flatpak-info").is_file() {
            return Some(Self::Flatpak);
        }
        std::env::var_os("APPIMAGE").map(|_| Self::AppImage)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub version: String,
    pub date: String,
    pub notes: Vec<String>,
    pub page: String,
    /// What to put in place by itself, if this copy can be replaced and the release has it
    pub package: Option<(Package, Download)>,
}

/// What a newer version has to offer, or nothing when `current` is the newest
fn newer(feed: Feed, current: &str, package: Option<Package>) -> Option<Update> {
    if feed.version.is_empty() || version::compare(&feed.version, current).is_le() {
        return None;
    }
    let package = package.and_then(|p| {
        let found = feed.downloads.get(p.key())?;
        (found.url.starts_with("https://") && found.sha256.len() == 64).then(|| (p, found.clone()))
    });
    Some(Update {
        version: feed.version,
        date: feed.date,
        notes: feed.notes,
        page: if feed.page.starts_with("https://") { feed.page } else { PAGE_URL.to_string() },
        package,
    })
}

pub async fn check(http: &reqwest::Client, current: &str) -> Result<Option<Update>, UpdateError> {
    let answer = http.get(FEED_URL).header("cache-control", "no-cache").send().await?;
    // before the first release there is nothing there
    if answer.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let text = answer.error_for_status()?.text().await?;
    Ok(newer(serde_json::from_str(&text)?, current, Package::current()))
}

/// Fetches the package into `folder` and makes sure that it is exactly what was published
pub async fn download(
    http: &reqwest::Client,
    download: &Download,
    folder: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<PathBuf, UpdateError> {
    tokio::fs::create_dir_all(folder).await?;
    let name = download.url.rsplit('/').next().unwrap_or_default();
    let name = name.split(['?', '#']).next().filter(|n| !n.is_empty()).unwrap_or("update.bin");
    let target = folder.join(name);
    let part = folder.join(format!("{name}.part"));

    let answer = http.get(&download.url).send().await?.error_for_status()?;
    let total = answer.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&part).await?;
    let (mut hash, mut got) = (Sha256::new(), 0u64);
    let mut body = answer.bytes_stream();
    while let Some(bytes) = body.next().await {
        let bytes = bytes?;
        hash.update(&bytes);
        file.write_all(&bytes).await?;
        got += bytes.len() as u64;
        progress(got, total);
    }
    file.flush().await?;
    drop(file);

    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !sum.eq_ignore_ascii_case(&download.sha256) {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(UpdateError::Damaged);
    }
    tokio::fs::rename(&part, &target).await?;
    Ok(target)
}

/// What the launcher has to do once the new version is in place
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// An installer waits for the launcher to close, and opens the new version itself
    CloseForInstaller,
    /// Start this, then close
    Restart(PathBuf, Vec<OsString>),
}

/// Puts the package in place. Blocks until that is done
pub fn install(package: Package, file: &Path) -> Result<Next, UpdateError> {
    match package {
        Package::WindowsInstaller => {
            // shows its progress, starts the launcher again and leaves the player's shortcuts alone
            std::process::Command::new(file).args(["/P", "/R", "/NS"]).spawn()?;
            Ok(Next::CloseForInstaller)
        }
        Package::WindowsPortable => {
            let program = std::env::current_exe()?;
            let folder = program.parent().ok_or_else(|| UpdateError::Install("the launcher has no folder".into()))?;
            unpack_over(file, folder)?;
            Ok(Next::Restart(program, Vec::new()))
        }
        Package::AppImage => {
            let program = PathBuf::from(
                std::env::var_os("APPIMAGE")
                    .ok_or_else(|| UpdateError::Install("this isn't running from an AppImage".into()))?,
            );
            replace_file(&program, &std::fs::read(file)?)?;
            make_executable(&program)?;
            Ok(Next::Restart(program, Vec::new()))
        }
        Package::Flatpak => install_flatpak(file),
    }
}

/// A program that runs can't be written to on Windows, but it can be renamed out of the way
fn replace_file(target: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if std::fs::read(target).is_ok_and(|there| there == content) {
        return Ok(());
    }
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let new = target.with_file_name(&name);
    std::fs::write(&new, content)?;
    let old = old_name(target);
    let _ = std::fs::remove_file(&old);
    let had = target.exists();
    if had {
        std::fs::rename(target, &old)?;
    }
    if let Err(err) = std::fs::rename(&new, target) {
        if had {
            let _ = std::fs::rename(&old, target);
        }
        let _ = std::fs::remove_file(&new);
        return Err(err);
    }
    let _ = std::fs::remove_file(&old);
    Ok(())
}

fn old_name(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(OLD);
    target.with_file_name(name)
}

/// The portable package holds one folder with everything in it. Nothing of the player's is inside, so what it
/// brings can simply go over what is there
fn unpack_over(package: &Path, folder: &Path) -> Result<(), UpdateError> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(package)?)?;
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(path) = entry.enclosed_name() else {
            return Err(UpdateError::Install("the update holds a file outside its own folder".into()));
        };
        let inside: PathBuf = path.components().skip(1).collect();
        if inside.as_os_str().is_empty() {
            continue;
        }
        let mut content = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
        std::io::copy(&mut entry, &mut content)?;
        files.push((inside, content));
    }
    if files.is_empty() {
        return Err(UpdateError::Install("the update is empty".into()));
    }
    for (path, content) in files {
        replace_file(&folder.join(path), &content)?;
    }
    Ok(())
}

/// Removes what an earlier update had to leave behind because it was still in use
pub fn clean_up() {
    if let Ok(program) = std::env::current_exe()
        && let Some(folder) = program.parent()
    {
        let _ = std::fs::remove_file(old_name(&program));
        if portable_in(folder).is_some() {
            clean_folder(folder);
        }
    }
}

/// Only the files that stand beside their own newer version
fn clean_folder(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = entry.path();
        if old.is_file() && old.extension().is_some_and(|ext| ext == OLD) && old.with_extension("").is_file() {
            let _ = std::fs::remove_file(old);
        }
    }
}

#[cfg(unix)]
fn make_executable(file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_file: &Path) -> std::io::Result<()> {
    Ok(())
}

/// One value of the file that describes the sandbox
fn sandbox_value(info: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in info.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name == section;
        } else if inside
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn install_flatpak(file: &Path) -> Result<Next, UpdateError> {
    let info = std::fs::read_to_string("/.flatpak-info")?;
    let id = sandbox_value(&info, "Application", "name")
        .ok_or_else(|| UpdateError::Install("the sandbox doesn't say which app this is".into()))?;
    let own = sandbox_value(&info, "Instance", "app-path").is_some_and(|p| p.contains("/.local/share/flatpak/"));

    let run = |args: &[&str]| -> Result<(), String> {
        let out = std::process::Command::new("flatpak-spawn")
            .args(["--host", "flatpak"])
            .args(args)
            .arg(file)
            .output()
            .map_err(|err| err.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let said = [out.stdout, out.stderr].concat();
        let said = String::from_utf8_lossy(&said).trim().to_string();
        Err(said.chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect())
    };

    let mut scope = if own { "--user" } else { "--system" };
    // a copy for everyone needs the password, which the desktop asks for
    let mut done = run(&["install", scope, "-y", "--reinstall", "--bundle"]);
    if !own && let Err(first) = &done {
        // no way to ask, or refused: a copy for this user alone never needs one, and is preferred over the old one
        let second = run(&["install", "--user", "-y", "--noninteractive", "--reinstall", "--bundle"]);
        done = second.map_err(|err| format!("{first}\n{err}"));
        scope = "--user";
    }
    done.map_err(UpdateError::Install)?;
    Ok(Next::Restart(
        "flatpak-spawn".into(),
        ["--host", "flatpak", "run", scope, &id].map(OsString::from).to_vec(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn feed(version: &str) -> Feed {
        serde_json::from_str(&format!(
            r#"{{"version":"{version}","date":"2026-12-31","notes":["One","Two"],"page":"https://x.example/y",
                "downloads":{{"windows-portable":{{"url":"https://x.example/a.zip","sha256":"{}"}},
                "linux-flatpak":{{"url":"http://x.example/a.flatpak","sha256":"{}"}}}}}}"#,
            "a".repeat(64),
            "b".repeat(64)
        ))
        .unwrap()
    }

    #[test]
    fn only_a_marked_copy_keeps_its_data_with_it() {
        let folder = std::env::temp_dir().join(format!("brthrhd-portable-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(portable_in(&folder), None);
        assert!(!folder.join("data").exists());
        std::fs::write(folder.join(PORTABLE_MARK), "").unwrap();
        assert_eq!(portable_in(&folder), Some(folder.join("data")));
        assert!(folder.join("data").is_dir());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_a_higher_version_counts() {
        assert!(newer(feed("1.0.0"), "1.0.0", None).is_none());
        assert!(newer(feed("1.0.0"), "1.0.1", None).is_none());
        assert!(newer(Feed::default(), "1.0.1", None).is_none());
        let found = newer(feed("1.0.10"), "1.0.9", Some(Package::WindowsPortable)).unwrap();
        assert_eq!(found.notes, ["One", "Two"]);
        assert_eq!(found.package.unwrap().1.url, "https://x.example/a.zip");
    }

    #[test]
    fn a_package_that_is_missing_or_not_safe_is_left_to_the_player() {
        assert_eq!(newer(feed("2.0.0"), "1.0.0", Some(Package::AppImage)).unwrap().package, None);
        assert_eq!(newer(feed("2.0.0"), "1.0.0", Some(Package::Flatpak)).unwrap().package, None);
    }

    #[test]
    fn a_portable_update_goes_over_the_old_files_and_leaves_the_players_alone() {
        let dir = std::env::temp_dir().join(format!("brthrhd-update-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("app.exe"), "old").unwrap();
        std::fs::write(dir.join("data/settings.json"), "mine").unwrap();
        let package = dir.join("update.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&package).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("Brthrhd/app.exe", options).unwrap();
        zip.write_all(b"new").unwrap();
        zip.start_file("Brthrhd/licenses/one.txt", options).unwrap();
        zip.write_all(b"text").unwrap();
        zip.finish().unwrap();

        unpack_over(&package, &dir).unwrap();
        let read = |p: &str| std::fs::read_to_string(dir.join(p)).unwrap();
        assert_eq!(read("app.exe"), "new");
        assert_eq!(read("licenses/one.txt"), "text");
        assert_eq!(read("data/settings.json"), "mine");
        assert!(!dir.join("app.exe.old").exists() && !dir.join("app.exe.new").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_is_left_behind() {
        let dir = std::env::temp_dir().join(format!("brthrhd-update-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        for file in ["runtime.dll", "runtime.dll.old", "mine.old", "data/world.old"] {
            std::fs::write(dir.join(file), file).unwrap();
        }
        // the same file again: not touched, so there's nothing to put aside
        let before = std::fs::metadata(dir.join("runtime.dll")).unwrap().modified().unwrap();
        replace_file(&dir.join("runtime.dll"), b"runtime.dll").unwrap();
        assert_eq!(std::fs::metadata(dir.join("runtime.dll")).unwrap().modified().unwrap(), before);
        assert!(dir.join("runtime.dll.old").exists());

        clean_folder(&dir);
        let there: Vec<_> = ["runtime.dll", "runtime.dll.old", "mine.old", "data/world.old"]
            .into_iter()
            .filter(|file| dir.join(file).exists())
            .collect();
        assert_eq!(there, ["runtime.dll", "mine.old", "data/world.old"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_the_sandbox() {
        let info = "[Application]\nname=io.github.kealxd.X\n[Instance]\napp-path=/home/a/.local/share/flatpak/app/x\nname=no\n";
        assert_eq!(sandbox_value(info, "Application", "name").as_deref(), Some("io.github.kealxd.X"));
        assert_eq!(sandbox_value(info, "Instance", "app-path").as_deref(), Some("/home/a/.local/share/flatpak/app/x"));
        assert_eq!(sandbox_value(info, "Context", "name"), None);
    }
}
