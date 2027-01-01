//! Emotecraft, the emote wheel, which comes along to every game it has a version for.

use crate::launch::{Cache, Game, Loader, Mod, Outcome};
use crate::version::{range_text, satisfies};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::LazyLock;

const EMOTECRAFT: &str = "emotecraft";

/// One of the bundled jars: Emotecraft, or the animation library it needs
#[derive(Debug, Clone, Deserialize)]
pub struct Bundled {
    pub file: String,
    pub id: String,
    pub version: String,
    pub nested: BTreeMap<String, String>,
    pub depends: Map<String, Value>,
    pub breaks: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
pub struct Entry {
    minecraft: Value,
    /// Emotecraft first
    pub jars: Vec<Bundled>,
}

static MANIFEST: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let json = crate::bundled::get("emotes/emotes.json").expect("bundled by build.rs");
    serde_json::from_slice(json).expect("checked by a test")
});

/// The Emotecraft for this Minecraft version
#[must_use]
pub fn entry_for(mc_version: &str) -> Option<&'static Entry> {
    if mc_version.is_empty() {
        return None;
    }
    MANIFEST.iter().find(|e| satisfies(mc_version, &e.minecraft))
}

/// The first time, so that the wheel isn't empty
#[must_use]
pub fn starter_config() -> Value {
    // emotes that every bundled version has, by the ids in their files, from the top left
    const EMOTES: [&str; 8] = [
        "33b912f8-0aa0-45e6-a2d4-9b5677e6f35c", // waving
        "931b2bda-a25e-4e55-957a-88c46f5e9a7b", // point
        "3045b335-12ca-4ddb-aca5-0aef450a5e4c", // here
        "96506a5e-a69c-4a18-9add-d43dfd272fa6", // clap
        "0de63fbe-2f20-44e0-8969-479b76ceeb6b", // palm
        "a2969c42-520f-4c5c-a024-a7d0a2b7b4d1", // crying
        "01a53a42-2fd2-418c-8e46-e4ee1ff9ee6a", // kazotsky kick
        "ebfb1e69-330a-4970-8bca-f5625c90681a", // backflip
    ];
    let page: Map<String, Value> = EMOTES.iter().enumerate().map(|(i, id)| (i.to_string(), json!(id))).collect();
    // version 4 has the ids; later ones have whole emotes there, and read this one too
    json!({ "config_version": 4, "fastmenu": { "0": page } })
}

/// The newest way to save the wheel that this Emotecraft can read: 4 has the emotes' ids, 5 the emotes themselves.
/// Which one came first with 5 isn't known, so those in between are left alone.
fn wheel_format(version: &str) -> Option<u64> {
    if satisfies(version, &json!("<=3.2.0")) {
        Some(4)
    } else if satisfies(version, &json!(">=3.6.0-")) {
        Some(5)
    } else {
        None
    }
}

/// Games of several Minecraft versions share a folder, and an Emotecraft that finds a newer one's wheel there doesn't
/// start. So there's a wheel for each way of saving it, and the one that's about to be read is put in place.
fn put_wheel_in_place(config_dir: &Path, reads: Option<u64>) -> std::io::Result<()> {
    let config = config_dir.join("emotecraft.json");
    let kept = |format: u64| config_dir.join(format!("emotecraft.v{format}.json"));
    let write_starter = || {
        std::fs::create_dir_all(config_dir)?;
        std::fs::write(&config, format!("{:#}\n", starter_config()))
    };
    if !config.exists() {
        return write_starter();
    }
    let there = std::fs::read(&config)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|wheel| wheel.get("config_version")?.as_u64());
    match (there, reads) {
        (Some(5..), Some(4)) => {
            std::fs::rename(&config, kept(5))?;
            if kept(4).exists() { std::fs::rename(kept(4), &config) } else { write_starter() }
        }
        (Some(..=4), Some(5)) => {
            // without one of its own it takes over what's there, and saves it its own way
            std::fs::copy(&config, kept(4))?;
            if kept(5).exists() { std::fs::rename(kept(5), &config) } else { Ok(()) }
        }
        _ => Ok(()),
    }
}

#[derive(Debug, Default)]
struct Plan<'a> {
    /// The instance has its own Emotecraft
    own: bool,
    /// Ids of the bundled jars to use
    add: Vec<&'static str>,
    /// Mods of the instance that would keep the game from starting next to them
    leave_out: Vec<&'a Mod>,
    /// Why it can't come along
    left_out: Option<String>,
}

fn plan<'a>(entry: &'static Entry, mods: &[&'a Mod], loader: Loader, loader_version: &str) -> Plan<'a> {
    let mut plan = Plan::default();
    // the versions there are of each mod, also of those inside others
    let mut there: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut quilted_api = false;
    for m in mods {
        plan.own |= m.jar.goes_by(EMOTECRAFT);
        let name = m.file_name.to_lowercase();
        quilted_api |= name.starts_with("qfapi") || name.contains("quilted-fabric-api");
        for (id, version) in m.jar.own.iter().chain(&m.jar.nested) {
            there.entry(id).or_default().push(version);
        }
    }
    if plan.own {
        return plan;
    }
    let Some(main) = entry.jars.first() else {
        return plan;
    };
    // the libraries first: one that's there and new enough does, an older one makes way (two of them wouldn't start)
    for jar in &entry.jars {
        let id = jar.id.as_str();
        let mut theirs = false;
        for m in mods.iter().filter(|_| id != EMOTECRAFT) {
            let Some(version) = m.jar.own.get(id) else {
                continue;
            };
            if main.depends.get(id).is_none_or(|range| satisfies(version, range)) {
                theirs = true;
            } else {
                plan.leave_out.push(m);
            }
        }
        if theirs {
            continue;
        }
        plan.add.push(id);
        there.entry(id).or_default().push(&jar.version);
        for (inner, version) in &jar.nested {
            there.entry(inner).or_default().push(version);
        }
    }

    let fits = |id: &str, range: &Value| {
        there
            .get(id)
            .is_some_and(|versions| versions.iter().any(|version| satisfies(version, range)))
    };
    let quilt = loader == Loader::Quilt;
    let trouble = entry.jars.iter().filter(|jar| plan.add.contains(&jar.id.as_str())).find_map(|jar| {
        let missing = jar.depends.iter().find_map(|(id, range)| match id.as_str() {
            "minecraft" | "java" => None,
            // Quilt's own numbers say nothing about this
            "fabricloader" => (!quilt && !loader_version.is_empty() && !satisfies(loader_version, range)).then(|| {
                format!("it needs Fabric Loader {} and this instance has {loader_version}", range_text(range))
            }),
            id if quilt && quilted_api && id.starts_with("fabric") => None,
            id if fits(id, range) => None,
            id if id.starts_with("fabric") => Some("it needs a newer Fabric API".to_owned()),
            id => Some(format!("it needs {id} {}", range_text(range))),
        });
        missing.or_else(|| {
            jar.breaks
                .iter()
                .find(|(id, range)| fits(id, range))
                .map(|(id, _)| format!("it doesn't work with the installed {id}"))
        })
    });
    if trouble.is_some() {
        plan.left_out = trouble;
        plan.add.clear();
        plan.leave_out.clear();
    }
    plan
}

/// Works out how Emotecraft can come along. `mods` is what will be there, V Config's libraries included.
pub fn prepare(game: Game<'_>, mods: &[Mod], cache: &Cache, game_dir: &Path) -> Outcome {
    let mc = game.mc_version;
    let Some(entry) = entry_for(mc) else {
        return Outcome::only_say(format!(
            "Emotecraft: not available for Minecraft {mc} yet ({}).",
            crate::vconfig::supported_versions_text()
        ));
    };
    // the old launcher's copies, in an instance that was brought over: ours are newer or the same
    let (ours, mods): (Vec<&Mod>, Vec<&Mod>) = mods.iter().partition(|m| is_our_copy(&m.file_name));
    let todo = plan(entry, &mods, game.loader, game.loader_version);
    let version = mods
        .iter()
        .find_map(|m| m.jar.own.get(EMOTECRAFT))
        .or_else(|| entry.jars.first().map(|jar| &jar.version))
        .map_or("", String::as_str);
    let config_dir = game_dir.join("config");
    // who has their own Emotecraft starts out with its empty wheel
    let comes_to_read = if todo.own { config_dir.join("emotecraft.json").exists() } else { todo.left_out.is_none() };
    if comes_to_read && let Err(err) = put_wheel_in_place(&config_dir, wheel_format(version)) {
        tracing::warn!(error = %err, "couldn't put the emote wheel in place");
    }
    if todo.own {
        return Outcome::only_say("Emotecraft: using the one that's in this instance.");
    }
    if let Some(why) = todo.left_out {
        return Outcome {
            leave_out: ours.iter().map(|m| m.key.clone()).collect(),
            ..Outcome::only_say(format!("Emotecraft was left out: {why}."))
        };
    }

    let mut out = Outcome::default();
    for jar in entry.jars.iter().filter(|jar| todo.add.contains(&jar.id.as_str())) {
        match cache.bundled(&format!("emotes/{}", jar.file)) {
            Ok(path) => out.add.push(path),
            Err(why) => return Outcome::only_say(format!("Emotecraft was left out: {why}.")),
        }
    }
    out.leave_out = ours.iter().chain(&todo.leave_out).map(|m| m.key.clone()).collect();
    for m in &todo.leave_out {
        out.log.push(format!(
            "Emotecraft: left out {}, which is too old for it. A newer one takes its place.",
            m.file_name
        ));
    }

    out.log.push(format!("Emotecraft {version} comes along."));
    out
}

fn is_our_copy(file_name: &str) -> bool {
    let names: BTreeSet<&str> = ["brthrhd-emotecraft.jar", "brthrhd-player-animation-library.jar"].into();
    names.contains(file_name)
}

/// The ids and versions the bundled jars bring, to check them
#[cfg(test)]
fn described(jar: &Bundled) -> crate::jar::ModJar {
    crate::jar::ModJar::from_bytes(crate::bundled::get(&format!("emotes/{}", jar.file)).expect("bundled"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(id: &str, version: &str) -> Mod {
        let mut m = Mod { key: id.into(), file_name: format!("{id}.jar"), ..Mod::default() };
        m.jar.own.insert(id.into(), version.into());
        m
    }

    /// Fabric API with every module the bundled mods ask for
    fn api_with(rendering: &str) -> Mod {
        let mut api = of("fabric-api", "0.169.4+26.4");
        for jar in ["1.21.11", "26.4"].iter().flat_map(|mc| &entry_for(mc).unwrap().jars) {
            for id in jar.depends.keys().filter(|id| id.starts_with("fabric-")) {
                let version = if id == "fabric-rendering-v1" { rendering } else { "9.0.0" };
                api.jar.nested.insert(id.clone(), version.into());
            }
        }
        api
    }
    fn api() -> Mod {
        api_with("99.0.0")
    }

    fn plan_for<'a>(mc: &str, mods: &[&'a Mod], loader_version: &str) -> Plan<'a> {
        plan(entry_for(mc).unwrap(), mods, Loader::Fabric, loader_version)
    }

    #[test]
    fn every_supported_version() {
        for mc in ["1.21.1", "1.21.11", "26.1", "26.1.2", "26.2", "26.3", "26.4", "26.4.1"] {
            let entry = entry_for(mc).expect(mc);
            for jar in &entry.jars {
                let inside = described(jar);
                assert_eq!(inside.meta.id, jar.id);
                assert_eq!(inside.meta.version, jar.version);
                assert_eq!(inside.meta.depends, jar.depends);
            }
            let api = api();
            let p = plan_for(mc, &[&api], "0.20.1");
            assert_eq!(p.left_out, None, "{mc}");
            assert_eq!(p.add[0], "emotecraft");
            assert_eq!(p.add.len(), entry.jars.len());
        }
        for mc in ["", "1.8.9", "1.21", "1.21.10", "26.5"] {
            assert!(entry_for(mc).is_none(), "{mc}");
        }
    }

    #[test]
    fn starter_wheel_is_in_every_version() {
        let config = starter_config();
        let wheel = config["fastmenu"]["0"].as_object().unwrap();
        assert_eq!(wheel.len(), 8);
        for mc in ["1.21.1", "1.21.11", "26.4"] {
            let jar = crate::bundled::get(&format!("emotes/{}", entry_for(mc).unwrap().jars[0].file)).unwrap();
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(jar)).unwrap();
            let mut all = Vec::new();
            for i in 0..zip.len() {
                let mut file = zip.by_index(i).unwrap();
                if file.name().unwrap().starts_with("assets/emotecraft/emotes/") {
                    std::io::Read::read_to_end(&mut file, &mut all).unwrap();
                }
            }
            let all = String::from_utf8_lossy(&all);
            for id in wheel.values() {
                assert!(all.contains(id.as_str().unwrap()), "{id} in {mc}");
            }
        }
    }

    #[test]
    fn their_own() {
        let (api, own) = (api(), of("emotecraft", "3.5.0"));
        let p = plan_for("26.4", &[&api, &own], "0.20.1");
        assert!(p.own);
        assert!(p.add.is_empty() && p.leave_out.is_empty());
    }

    /// A good one does, an old one makes way, and one inside another mod isn't in the way
    #[test]
    fn library() {
        let api = api();
        let good = of("player_animation_library", "1.4.0+mc.26.x");
        let p = plan_for("26.4", &[&api, &good], "0.20.1");
        assert_eq!(p.add, ["emotecraft"]);
        assert!(p.leave_out.is_empty() && p.left_out.is_none());

        let old = of("player_animation_library", "1.2.10+mc.26.2");
        let p = plan_for("26.4", &[&api, &old], "0.20.1");
        assert_eq!(p.add.len(), 2);
        assert_eq!(p.leave_out.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["player_animation_library"]);

        let mut other = of("other", "1");
        other.jar.nested.insert("player_animation_library".into(), "1.2.10".into());
        let p = plan_for("26.4", &[&api, &other], "0.20.1");
        assert_eq!(p.add.len(), 2);
        assert!(p.leave_out.is_empty());
    }

    #[test]
    fn left_out_when_the_game_would_not_start() {
        let api = api();
        assert!(plan_for("26.4", &[], "0.20.1").left_out.is_some());
        assert!(plan_for("26.4", &[&api_with("1.0.0")], "0.20.1").left_out.is_some());
        assert!(plan_for("26.4", &[&api], "0.18.4").left_out.is_some());
        // Quilt has numbers of its own
        assert!(plan(entry_for("26.4").unwrap(), &[&api], Loader::Quilt, "0.18.4").left_out.is_none());
        let (bend, library) = (of("bendable_cuboids", "1.0.0"), of("player_animation_library", "1.0.0"));
        let p = plan_for("26.4", &[&api, &bend, &library], "0.20.1");
        assert!(p.left_out.is_some());
        assert!(p.add.is_empty() && p.leave_out.is_empty());
        let newer = of("bendable_cuboids", "2.1.0");
        assert!(plan_for("26.4", &[&api, &newer], "0.20.1").left_out.is_none());
    }

    #[test]
    fn comes_along_and_keeps_a_wheel_that_is_there() {
        let dir = polyio::testing::ScratchDir::new("brthrhd_emotes");
        let cache = Cache::new(dir.path().join("cache"));
        let game = Game { mc_version: "26.4", loader: Loader::Fabric, loader_version: "0.20.1" };
        let mut old_copy = of("emotecraft", "3.0.0");
        old_copy.file_name = "brthrhd-emotecraft.jar".into();
        let out = prepare(game, &[api(), old_copy], &cache, dir.path());
        assert_eq!(out.add.len(), 2, "{:?}", out.log);
        assert!(out.add.iter().all(|jar| jar.is_file()));
        assert!(out.leave_out.contains("emotecraft"));
        let wheel = dir.path().join("config/emotecraft.json");
        assert!(std::fs::read_to_string(&wheel).unwrap().contains("fastmenu"));
        std::fs::write(&wheel, "mine").unwrap();
        prepare(game, &[api()], &cache, dir.path());
        assert_eq!(std::fs::read_to_string(&wheel).unwrap(), "mine");
    }

    /// 1.21.1's Emotecraft doesn't start with the wheel that 26.4's leaves in the folder they share
    #[test]
    fn a_wheel_for_each_way_of_saving_it() {
        let bundled = |mc| wheel_format(&entry_for(mc).unwrap().jars[0].version);
        assert_eq!([bundled("1.21.1"), bundled("1.21.11"), bundled("26.1"), bundled("26.4")], [4, 4, 5, 5].map(Some));
        assert_eq!(wheel_format("3.4.0"), None);

        let dir = polyio::testing::ScratchDir::new("brthrhd_wheels");
        let wheel = dir.path().join("emotecraft.json");
        let has = || std::fs::read_to_string(&wheel).unwrap();
        let (ids, emotes) = (r#"{"config_version":4,"mine":1}"#, r#"{"config_version":5,"mine":2}"#);

        put_wheel_in_place(dir.path(), Some(4)).unwrap();
        assert!(has().contains("33b912f8-"));
        std::fs::write(&wheel, ids).unwrap();
        // the newer one makes its own from it
        put_wheel_in_place(dir.path(), Some(5)).unwrap();
        assert_eq!(has(), ids);
        std::fs::write(&wheel, emotes).unwrap();
        put_wheel_in_place(dir.path(), None).unwrap();
        assert_eq!(has(), emotes);

        for _ in 0..2 {
            put_wheel_in_place(dir.path(), Some(4)).unwrap();
            assert_eq!(has(), ids);
            put_wheel_in_place(dir.path(), Some(4)).unwrap();
            assert_eq!(has(), ids);
            put_wheel_in_place(dir.path(), Some(5)).unwrap();
            assert_eq!(has(), emotes);
        }

        // only ever played the newer versions
        std::fs::remove_file(dir.path().join("emotecraft.v4.json")).unwrap();
        put_wheel_in_place(dir.path(), Some(4)).unwrap();
        assert!(has().contains("33b912f8-"));
    }
}
