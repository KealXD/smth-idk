//! V Config: our build of OneConfig, which takes OneConfig's place in every game it has a version for.
//!
//! It goes by OneConfig's ids, so mods made for OneConfig use it. The two can't be loaded together, so OneConfig stays
//! behind when V Config comes along. A mod that needs a newer OneConfig than V Config is gets swapped for its newest
//! version that works, and stays behind when there is none.

use crate::jar::{ModJar, ModMeta};
use crate::launch::{Cache, Game, Loader, Mod, Outcome, Source};
use crate::modrinth::{MAX_OLDER_VERSIONS, Release};
use crate::version::{in_range, range_text, satisfies};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::LazyLock;

/// OneConfig's project on Modrinth
pub const ONE_CONFIG_PROJECT: &str = "AibBIVmj";

/// The ids V Config goes by, which mods made for OneConfig depend on
const ONE_CONFIG_IDS: [&str; 2] = ["oneconfig", "oneconfigv1"];

/// The libraries V Config needs that aren't inside it: mod id, Modrinth project, name
const LIBRARIES: [(&str, &str, &str); 3] = [
    ("fabric-api", "P7dR8mSH", "Fabric API"),
    ("fabric-language-kotlin", "Ha28R6CL", "Fabric Language Kotlin"),
    ("polycompose", "eHe8QhtD", "PolyCompose"),
];

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    jars: Vec<Bundled>,
}

/// The V Config for some Minecraft versions
#[derive(Debug, Clone, Deserialize)]
pub struct Bundled {
    pub file: String,
    /// A range of Minecraft versions
    pub minecraft: String,
    /// A range of Fabric Loader versions
    pub fabricloader: String,
    pub depends: Map<String, Value>,
    pub breaks: Map<String, Value>,
    /// Where each library goes in the jar -> the bundled file, which the versions share
    nested: BTreeMap<String, String>,
}

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    let json = crate::bundled::get("vconfig/vconfig.json").expect("bundled by build.rs");
    serde_json::from_slice(json).expect("checked by a test")
});

#[must_use]
pub fn bundled_version() -> &'static str {
    &MANIFEST.version
}

#[must_use]
pub fn supported_versions_text() -> &'static str {
    "Minecraft 1.21.1, 1.21.11 and 26.1–26.4 with Fabric or Quilt"
}

/// The V Config for this Minecraft version
#[must_use]
pub fn entry_for(mc_version: &str) -> Option<&'static Bundled> {
    if mc_version.is_empty() {
        return None;
    }
    MANIFEST.jars.iter().find(|jar| in_range(mc_version, &jar.minecraft))
}

#[must_use]
pub fn is_one_config(mod_id: &str) -> bool {
    ONE_CONFIG_IDS.contains(&mod_id)
}

/// Why this mod can't be used with V Config of this version
#[must_use]
pub fn why_not_with(meta: &ModMeta, v_config: &str, breaks: &Map<String, Value>) -> Option<String> {
    for id in ONE_CONFIG_IDS {
        if let Some(range) = meta.depends.get(id)
            && !satisfies(v_config, range)
        {
            return Some(format!("it needs OneConfig {}, and V Config is {v_config}", range_text(range)));
        }
    }
    let range = breaks.get(&meta.id)?;
    satisfies(&meta.version, range)
        .then(|| format!("V Config {v_config} doesn't work with {} {}", meta.name, range_text(range)))
}

/// The same for the V Config that comes with the launcher
#[must_use]
pub fn why_not(meta: &ModMeta, mc_version: &str) -> Option<String> {
    let none = Map::new();
    why_not_with(meta, bundled_version(), entry_for(mc_version).map_or(&none, |e| &e.breaks))
}

/// The full mod jar, put together from the bundled pieces: the version's own jar (shipped without its nested libraries)
/// plus the libraries it nests, which the versions share. Built once per launcher version.
fn assembled(entry: &Bundled, cache: &Cache) -> Result<PathBuf, String> {
    const MISSING: &str = "the bundled mod is missing from this build";
    let outer = crate::bundled::get(&format!("vconfig/{}", entry.file)).ok_or(MISSING)?;
    let mut key = polyio::Sha1Stream::new();
    key.update(outer);
    for (path, file) in &entry.nested {
        key.update(format!("{path}={file}\n").as_bytes());
    }
    let base = entry.file.strip_suffix(".jar").unwrap_or(&entry.file);
    let name = format!("{base}-{}.jar", &key.finish()[..12]);
    let target = cache.dir.join(&name);
    if std::fs::metadata(&target).is_ok_and(|m| m.len() > outer.len() as u64) {
        return Ok(target);
    }

    let build = || -> zip::result::ZipResult<Vec<u8>> {
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut from = zip::ZipArchive::new(Cursor::new(outer))?;
        for i in 0..from.len() {
            out.raw_copy_file(from.by_index_raw(i)?)?;
        }
        // jars are compressed already
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (path, file) in &entry.nested {
            let data = crate::bundled::get(&format!("vconfig/{file}")).ok_or(zip::result::ZipError::FileNotFound)?;
            out.start_file(path.as_str(), stored)?;
            out.write_all(data)?;
        }
        Ok(out.finish()?.into_inner())
    };
    let jar = build().map_err(|err| format!("couldn't put the mod together: {err}"))?;
    cache
        .store(&name, &jar)
        .map_err(|err| format!("couldn't write to {}: {err}", cache.dir.display()))
}

/// What a mod that can't be used was swapped for, kept so that the next launch needn't ask again
#[derive(Serialize, Deserialize)]
struct Swap {
    file: String,
    version: String,
}

struct Misfit<'a> {
    of: &'a Mod,
    why: String,
}

/// One more library, or a newer one
struct Need<'a> {
    project: &'static str,
    name: &'static str,
    /// What V Config itself asks for
    own_range: &'a Value,
    /// That, and what the mods made for it ask for
    ranges: Vec<&'a Value>,
    asked_by: Vec<&'a str>,
    /// The keys of versions that are there and don't do
    old: Vec<&'a str>,
    /// Is there one that V Config can use?
    own_ok: bool,
}

async fn replacement(misfit: &Misfit<'_>, game: Game<'_>, source: &impl Source, cache: &Cache) -> Option<(PathBuf, ModJar)> {
    let theirs = &misfit.of.jar.meta;
    let good = |path: &PathBuf| {
        let jar = ModJar::read(path);
        (jar.meta.id == theirs.id && why_not(&jar.meta, game.mc_version).is_none()).then_some(jar)
    };
    let data = std::fs::read(&misfit.of.path).ok()?;
    let sha1 = polyio::sha1_bytes(&data);
    let known = format!("swap-{sha1}-{}-{}.json", game.mc_version, bundled_version());
    if let Some(swap) = cache.recall::<Swap>(&known) {
        let path = cache.dir.join(crate::modrinth::plain_name(&swap.file));
        if let Some(jar) = good(&path) {
            return Some((path, jar));
        }
    }
    // not when offline, or when it isn't from Modrinth
    let current = source.version_of(&sha1).await?;
    let versions = source.versions(&current.project_id, game).await?;
    for release in versions.iter().filter(|v| v.id != current.id).take(MAX_OLDER_VERSIONS) {
        let Some(path) = cache.fetch(source, release).await else {
            continue;
        };
        if let Some(jar) = good(&path) {
            let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            cache.remember(&known, &Swap { file, version: jar.meta.version.clone() });
            return Some((path, jar));
        }
    }
    None
}

/// The newest version of a library that's good for everyone, else for V Config itself
fn choose<'a>(versions: &'a [Release], need: &Need<'_>) -> Option<&'a Release> {
    let fits = |v: &&Release, range: &Value| satisfies(&v.version_number, range);
    versions
        .iter()
        .find(|v| need.ranges.iter().all(|range| fits(v, range)))
        .or_else(|| if need.own_ok { None } else { versions.iter().find(|v| fits(v, need.own_range)) })
}

/// Works out how V Config can come along to this game. The instance's OneConfig stays when it can't.
pub async fn prepare(game: Game<'_>, mods: &[Mod], source: &impl Source, cache: &Cache) -> Outcome {
    let mc = game.mc_version;
    let Some(entry) = entry_for(mc) else {
        return Outcome::only_say(format!(
            "V Config: not available for Minecraft {mc} yet ({}).",
            supported_versions_text()
        ));
    };
    // the loader has to be new enough, or the game stops at the mod loading screen
    if game.loader == Loader::Fabric
        && !game.loader_version.is_empty()
        && !in_range(game.loader_version, &entry.fabricloader)
    {
        return Outcome::only_say(format!(
            "V Config needs Fabric Loader {} (this instance has {}). Update it with Optimise or in the instance's settings.",
            entry.fabricloader.replace(">=", ""),
            game.loader_version
        ));
    }

    let mut out = Outcome::default();
    let mut users: Vec<ModMeta> = Vec::new();
    let mut misfits = Vec::new();
    for m in mods {
        // OneConfig itself: V Config is the same mod under our name
        if ONE_CONFIG_IDS.iter().any(|id| m.jar.goes_by(id)) {
            out.leave_out.insert(m.key.clone());
            out.log.push(format!("V Config takes the place of {} (OneConfig {}).", m.file_name, m.jar.meta.version));
            continue;
        }
        let depends = &m.jar.meta.depends;
        if !ONE_CONFIG_IDS.iter().chain(&["polycompose"]).any(|id| depends.contains_key(*id)) {
            continue;
        }
        match why_not(&m.jar.meta, mc) {
            None => users.push(m.jar.meta.clone()),
            Some(why) => misfits.push(Misfit { of: m, why }),
        }
    }

    for misfit in misfits {
        let ModMeta { name, version, .. } = &misfit.of.jar.meta;
        let why = &misfit.why;
        out.leave_out.insert(misfit.of.key.clone());
        let line = if let Some((path, jar)) = replacement(&misfit, game, source, cache).await {
            let now = &jar.meta.version;
            let line = format!("{name} {version} can't be used: {why}. {now} is used in its place, the newest version that works.");
            out.add.push(path);
            users.push(jar.meta);
            line
        } else {
            format!("{name} {version} can't be used: {why}. It's left out, since no version of it that works could be found.")
        };
        out.log.push(format!("V Config: {line}"));
        out.notices.push(line);
    }

    let there: Vec<&Mod> = mods.iter().filter(|m| !out.leave_out.contains(&m.key)).collect();
    let quilted_api = there.iter().any(|m| m.jar.goes_by("quilted_fabric_api"));
    let mut failed = Vec::new();
    for (id, project, name) in LIBRARIES {
        let Some(own_range) = entry.depends.get(id) else {
            continue;
        };
        if id == "fabric-api" && game.loader == Loader::Quilt && quilted_api {
            continue;
        }
        let installed: Vec<(&str, &str)> = there
            .iter()
            .filter_map(|m| Some((m.key.as_str(), m.jar.own.get(id)?.as_str())))
            .collect();
        let mut need = Need {
            project,
            name,
            own_range,
            ranges: vec![own_range],
            asked_by: Vec::new(),
            old: Vec::new(),
            own_ok: installed.iter().any(|(_, version)| satisfies(version, own_range)),
        };
        // Fabric also checks what the mods themselves ask for, which can be newer than what V Config does
        for user in &users {
            if let Some(range) = user.depends.get(id) {
                need.ranges.push(range);
                if !installed.iter().any(|(_, version)| satisfies(version, range)) {
                    need.asked_by.push(&user.name);
                }
            }
        }
        let everyone = |version: &str| need.ranges.iter().all(|range| satisfies(version, range));
        if installed.iter().any(|(_, version)| everyone(version)) {
            continue;
        }
        need.old = installed.iter().filter(|(_, version)| !everyone(version)).map(|(key, _)| *key).collect();

        let known = format!("library-{id}-{mc}-{:?}.json", game.loader).to_lowercase();
        let versions = source.versions(project, game).await;
        if let Some(versions) = &versions {
            cache.remember(&known, versions);
        }
        // offline: what Modrinth had last time, as long as the jar was fetched then
        let versions = versions.or_else(|| cache.recall(&known)).unwrap_or_default();
        let jar = match choose(&versions, &need) {
            Some(release) => cache.fetch(source, release).await.map(|path| (path, release)),
            None => None,
        };
        if let Some((path, release)) = jar {
            let number = &release.version_number;
            out.log.push(if need.own_ok {
                format!("V Config: {name} {number} comes along, which {} needs.", need.asked_by.join(", "))
            } else {
                format!("V Config: {name} {number} comes along, which it needs.")
            });
            out.leave_out.extend(need.old.iter().map(|key| (*key).to_owned()));
            out.add.push(path);
        } else if need.own_ok {
            // V Config can still be used
            out.log.push(format!(
                "V Config: couldn't get the newer {name} that {} needs. The game may not start.",
                need.asked_by.join(", ")
            ));
        } else {
            tracing::warn!(project = need.project, "couldn't get a library V Config needs");
            failed.push(need.name);
        }
    }

    // without its libraries the game wouldn't start, so V Config is left out this time and everything stays as it was
    if !failed.is_empty() {
        return Outcome::only_say(format!(
            "V Config was left out this time: couldn't get {} from Modrinth. It will try again next launch.",
            failed.join(", ")
        ));
    }
    match assembled(entry, cache) {
        Ok(path) => {
            out.add.push(path);
            out.log.push(format!("V Config {} comes along. Open it in game with Right Shift.", bundled_version()));
            out
        }
        Err(why) => Outcome::only_say(format!("V Config was left out this time: {why}.")),
    }
}

#[cfg(test)]
mod tests;
