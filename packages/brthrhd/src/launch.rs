//! What goes into a game besides the instance's own mods.
//!
//! Nothing here changes the instance: our mods are handed to Fabric with `fabric.addMods`, and a mod that would keep the
//! game from starting next to them is only left out of that one launch.

use crate::jar::ModJar;
use crate::modrinth::{self, Release};
use oneclient_net::RequestClient;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loader {
    Fabric,
    Quilt,
}

impl Loader {
    /// The names Modrinth has for what runs on it
    #[must_use]
    pub fn modrinth_names(self) -> &'static [&'static str] {
        match self {
            Self::Fabric => &["fabric"],
            Self::Quilt => &["quilt", "fabric"],
        }
    }
}

/// A mod of the instance that's turned on
#[derive(Debug, Clone, Default)]
pub struct Mod {
    /// What the launcher knows the file by
    pub key: String,
    pub path: PathBuf,
    pub file_name: String,
    pub jar: ModJar,
    /// Not a file the launcher put there, so it's not the launcher's to move
    pub fixed: bool,
}

/// The game that's about to start
#[derive(Clone, Copy)]
pub struct Game<'a> {
    pub mc_version: &'a str,
    pub loader: Loader,
    pub loader_version: &'a str,
}

/// Which mods come along and which stay behind
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub add: Vec<PathBuf>,
    /// Keys of the instance's mods
    pub leave_out: BTreeSet<String>,
    /// For the log
    pub log: Vec<String>,
    /// What the player should hear about: something of theirs works differently than they set it up
    pub notices: Vec<String>,
}

impl Outcome {
    pub(crate) fn only_say(line: impl Into<String>) -> Self {
        Self { log: vec![line.into()], ..Self::default() }
    }
}

/// Everything that comes along to a game, worked out one of our mods after the other
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// What will be there
    pub mods: Vec<Mod>,
    pub outcome: Outcome,
}

impl Plan {
    #[must_use]
    pub fn new(mods: Vec<Mod>) -> Self {
        Self { mods, outcome: Outcome::default() }
    }

    /// Takes over what was worked out for `name`, unless that needs a file out of the way that can't be moved
    pub fn take(&mut self, name: &str, more: Outcome) {
        if let Some(stuck) = self.mods.iter().find(|m| m.fixed && more.leave_out.contains(&m.key)) {
            self.outcome.log.push(format!(
                "{name} was left out: {} is in its place, and that file isn't managed by the launcher.",
                stuck.file_name
            ));
            return;
        }
        let ours = |key: &String| self.outcome.add.iter().any(|path| path.display().to_string() == *key);
        let (dropped, theirs): (BTreeSet<_>, BTreeSet<_>) = more.leave_out.iter().cloned().partition(ours);
        self.outcome.add.retain(|path| !dropped.contains(&path.display().to_string()));
        self.outcome.leave_out.extend(theirs);
        self.mods.retain(|m| !more.leave_out.contains(&m.key));
        self.mods.extend(more.add.iter().map(|path| Mod {
            key: path.display().to_string(),
            file_name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            jar: ModJar::read(path),
            path: path.clone(),
            fixed: false,
        }));
        self.outcome.add.extend(more.add);
        self.outcome.log.extend(more.log);
        self.outcome.notices.extend(more.notices);
    }
}

/// Where mods come from that aren't there yet
pub trait Source: Sync {
    fn versions(&self, project: &str, game: Game<'_>) -> impl Future<Output = Option<Vec<Release>>> + Send;
    fn version_of(&self, sha1: &str) -> impl Future<Output = Option<Release>> + Send;
    fn download(&self, release: &Release) -> impl Future<Output = Option<Vec<u8>>> + Send;
}

/// Modrinth itself. `None` is "couldn't", whatever the reason, which is in the launcher's log.
pub struct Online<'a>(pub &'a RequestClient);

/// A launch waits for these, so a connection that hangs is one that failed
const LOOK_UP: Duration = Duration::from_secs(20);
const DOWNLOAD: Duration = Duration::from_secs(180);

async fn or_log<T>(what: &str, limit: Duration, request: impl Future<Output = Result<T, modrinth::ModrinthError>>) -> Option<T> {
    match tokio::time::timeout(limit, request).await {
        Ok(Ok(got)) => Some(got),
        Ok(Err(err)) => {
            tracing::warn!(error = %err, what, "Modrinth request failed");
            None
        }
        Err(_) => {
            tracing::warn!(what, "Modrinth took too long");
            None
        }
    }
}

impl Source for Online<'_> {
    async fn versions(&self, project: &str, game: Game<'_>) -> Option<Vec<Release>> {
        let request = modrinth::versions(self.0, project, game.loader.modrinth_names(), game.mc_version);
        or_log(project, LOOK_UP, request).await
    }

    async fn version_of(&self, sha1: &str) -> Option<Release> {
        or_log(sha1, LOOK_UP, modrinth::version_of_file(self.0, sha1)).await
    }

    async fn download(&self, release: &Release) -> Option<Vec<u8>> {
        or_log(&release.name, DOWNLOAD, modrinth::download(self.0, release)).await
    }
}

/// Jars we made or downloaded, shared between instances
pub struct Cache {
    pub dir: PathBuf,
}

impl Cache {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Writes `data` as `name`, unless it's already there. The name has to stand for the contents.
    pub fn store(&self, name: &str, data: &[u8]) -> std::io::Result<PathBuf> {
        let target = self.dir.join(name);
        if std::fs::read(&target).is_ok_and(|have| have == data) {
            return Ok(target);
        }
        std::fs::create_dir_all(&self.dir)?;
        let part = polyio::temp_sibling(&target);
        let written = std::fs::write(&part, data).and_then(|()| std::fs::rename(&part, &target));
        if written.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        written.map(|()| target)
    }

    /// A bundled mod as a file. `what` is its name in the bundle.
    pub fn bundled(&self, what: &str) -> Result<PathBuf, String> {
        let data = crate::bundled::get(what).ok_or("the bundled mod is missing from this build")?;
        let name = modrinth::plain_name(what);
        let stem = name.strip_suffix(".jar").unwrap_or(name);
        let hash = polyio::to_hex(&Sha256::digest(data));
        self.store(&format!("{stem}-{}.jar", &hash[..12]), data)
            .map_err(|err| format!("couldn't write to {}: {err}", self.dir.display()))
    }

    fn name_for(release: &Release) -> Option<(String, &str)> {
        let file = release.file()?;
        let name = modrinth::plain_name(&file.filename);
        let sha512 = file.hashes.sha512.as_str();
        (name.ends_with(".jar") && sha512.len() == 128 && sha512.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| (format!("{}-{name}", &sha512[..12]), sha512))
    }

    /// A version from Modrinth: from here when it was fetched before
    pub async fn fetch(&self, source: &impl Source, release: &Release) -> Option<PathBuf> {
        let (name, sha512) = Self::name_for(release)?;
        let target = self.dir.join(&name);
        if std::fs::read(&target).is_ok_and(|data| modrinth::sha512(&data).eq_ignore_ascii_case(sha512)) {
            return Some(target);
        }
        let data = source.download(release).await?;
        self.store(&name, &data)
            .inspect_err(|err| tracing::warn!(error = %err, name, "couldn't keep a download"))
            .ok()
    }

    /// What was worked out before under this name
    pub fn recall<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        serde_json::from_slice(&std::fs::read(self.dir.join(name)).ok()?).ok()
    }

    pub fn remember<T: serde::Serialize>(&self, name: &str, value: &T) {
        let result = serde_json::to_vec(value)
            .map_err(std::io::Error::from)
            .and_then(|data| self.store(name, &data));
        if let Err(err) = result {
            tracing::warn!(error = %err, name, "couldn't keep a result");
        }
    }

    /// What a jar says about itself, by the SHA-1 of the jar. Fabric API alone has fifty more inside, so it's read once.
    pub fn describe(&self, sha1: &str, path: &Path) -> ModJar {
        let name = format!("about/{sha1}.json");
        if let Some(known) = self.recall(&name) {
            return known;
        }
        let jar = ModJar::read(path);
        if path.exists() {
            if let Err(err) = std::fs::create_dir_all(self.dir.join("about")) {
                tracing::warn!(error = %err, "couldn't make the mod description cache");
            }
            self.remember(&name, &jar);
        }
        jar
    }
}

/// The JVM arguments that hand jars to the loader. Whatever the player adds this way themselves stays.
pub fn add_mods_arguments(loader: Loader, jars: &[PathBuf], jvm_args: &mut Vec<String>) {
    if jars.is_empty() {
        return;
    }
    let separator = if cfg!(windows) { ";" } else { ":" };
    let ours = jars.iter().map(|jar| jar.display().to_string()).collect::<Vec<_>>().join(separator);
    let property = match loader {
        Loader::Fabric => "-Dfabric.addMods=",
        Loader::Quilt => "-Dloader.addMods=",
    };
    if let Some(theirs) = jvm_args.iter_mut().find(|arg| arg.starts_with(property)) {
        if theirs.len() > property.len() {
            theirs.push_str(separator);
        }
        theirs.push_str(&ours);
    } else {
        jvm_args.push(format!("{property}{ours}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_the_player_adds() {
        let jars = [PathBuf::from("/a.jar"), PathBuf::from("/b c.jar")];
        let separator = if cfg!(windows) { ";" } else { ":" };
        let mut args = vec!["-Xmx1G".to_owned()];
        add_mods_arguments(Loader::Fabric, &jars, &mut args);
        assert_eq!(args[1], format!("-Dfabric.addMods=/a.jar{separator}/b c.jar"));

        let mut args = vec!["-Dfabric.addMods=/mine.jar".to_owned()];
        add_mods_arguments(Loader::Fabric, &jars[..1], &mut args);
        assert_eq!(args, [format!("-Dfabric.addMods=/mine.jar{separator}/a.jar")]);

        let mut args = Vec::new();
        add_mods_arguments(Loader::Quilt, &[], &mut args);
        assert!(args.is_empty());
        add_mods_arguments(Loader::Quilt, &jars[..1], &mut args);
        assert_eq!(args, ["-Dloader.addMods=/a.jar"]);
    }

    #[test]
    fn plans_one_after_the_other() {
        let of = |key: &str, fixed| Mod { key: key.into(), file_name: key.into(), fixed, ..Mod::default() };
        let mut plan = Plan::new(vec![of("a.jar", false), of("b.jar", true), of("c.jar", false)]);
        let step = |add: &[&str], out: &[&str]| Outcome {
            add: add.iter().map(PathBuf::from).collect(),
            leave_out: out.iter().map(|s| (*s).to_owned()).collect(),
            ..Outcome::default()
        };
        plan.take("First", step(&["/x.jar", "/y.jar"], &["a.jar"]));
        plan.take("Stuck", step(&["/z.jar"], &["b.jar", "c.jar"]));
        plan.take("Third", step(&[], &["/x.jar", "c.jar"]));
        assert_eq!(plan.outcome.add, [PathBuf::from("/y.jar")]);
        assert_eq!(plan.outcome.leave_out, ["a.jar".to_owned(), "c.jar".to_owned()].into());
        assert_eq!(plan.mods.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["b.jar", "/y.jar"]);
        assert!(plan.outcome.log[0].starts_with("Stuck was left out: b.jar"));
    }

    #[test]
    fn stores_each_jar_once() {
        let dir = polyio::testing::ScratchDir::new("brthrhd_cache");
        let cache = Cache::new(dir.path().join("mods"));
        let a = cache.store("a.jar", b"one").unwrap();
        let before = std::fs::metadata(&a).unwrap().modified().unwrap();
        assert_eq!(cache.store("a.jar", b"one").unwrap(), a);
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), before);
        cache.store("a.jar", b"two").unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(dir.path().join("mods")).unwrap().count(), 1);
    }
}
