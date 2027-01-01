use super::*;
use crate::jar::tests::make;
use crate::modrinth::{File, Hashes, preferred_order};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex;

const GAME: Game<'static> = Game { mc_version: "26.2", loader: Loader::Fabric, loader_version: "0.20.1" };

fn meta(id: &str, version: &str, depends: &Value) -> ModMeta {
    ModMeta { id: id.into(), name: id.into(), version: version.into(), depends: depends.as_object().unwrap().clone(), ..ModMeta::default() }
}

#[test]
fn bundled_jars() {
    for (mc, file) in [
        ("1.21.1", "v-config-mc1.21.1.jar"),
        ("1.21.11", "v-config-mc1.21.11.jar"),
        ("26.1.2", "v-config-mc26.1.jar"),
        ("26.2", "v-config-mc26.2.jar"),
        ("26.3.1", "v-config-mc26.3.jar"),
        ("26.4", "v-config-mc26.4.jar"),
        ("26.4.1", "v-config-mc26.4.jar"),
    ] {
        let entry = entry_for(mc).expect(mc);
        assert_eq!(entry.file, file);
        assert!(crate::bundled::get(&format!("vconfig/{file}")).is_some());
        assert!(entry.depends.contains_key("polycompose"));
        for lib in entry.nested.values() {
            assert!(crate::bundled::get(&format!("vconfig/{lib}")).is_some(), "{lib}");
        }
    }
    for mc in ["", "1.21.4", "1.20.1", "1.8.9"] {
        assert!(entry_for(mc).is_none(), "{mc}");
    }
}

/// VanillaHUD as published: 3.5.24 works with OneConfig 1.11.2, 3.5.25 and later don't
#[test]
fn too_old_for_a_mod() {
    for (v_config, id, range, version, ok) in [
        ("1.11.2", "oneconfigv1", ">=1.11.3", "3.5.26", false),
        ("1.11.2", "oneconfigv1", ">=1.11.2", "3.5.24", true),
        ("1.12.1", "oneconfigv1", ">=1.11.3", "3.5.26", true),
        ("1.11.2", "oneconfig", ">=1.11.3", "3.5.26", false),
        ("1.11.2", "oneconfig", "*", "3.5.26", true),
        ("1.11.2", "sodium", ">=99", "3.5.26", true),
        ("1.11.2", "oneconfigv1", ">=1.8.0", "3.5.10", false),
    ] {
        let hud = meta("vanillahud", version, &json!({ id: range }));
        let breaks = json!({"vanillahud": "<3.5.11"});
        let why = why_not_with(&hud, v_config, breaks.as_object().unwrap());
        assert_eq!(why.is_none(), ok, "{version} on {v_config}: {why:?}");
        assert!(why.is_none_or(|why| why.contains(v_config)));
    }
}

fn jar_of(meta: &ModMeta) -> Vec<u8> {
    let json = json!({"schemaVersion": 1, "id": meta.id, "name": meta.name, "version": meta.version, "depends": meta.depends});
    make(&[("fabric.mod.json", json.to_string().as_bytes())])
}

/// Stands in for Modrinth
#[derive(Default)]
struct Shelf {
    projects: HashMap<&'static str, Vec<Release>>,
    jars: HashMap<String, Vec<u8>>,
    by_sha1: HashMap<String, Release>,
    offline: bool,
    asked: Mutex<Vec<String>>,
}

impl Shelf {
    fn put(&mut self, project: &'static str, kind: &str, meta: &ModMeta) -> Vec<u8> {
        let jar = jar_of(meta);
        let release = Release {
            id: format!("{project}/{}", meta.version),
            project_id: project.into(),
            name: format!("{} {}", meta.name, meta.version),
            version_number: meta.version.clone(),
            version_type: kind.into(),
            dependencies: Vec::new(),
            files: vec![File {
                url: String::new(),
                filename: format!("{}-{}.jar", meta.id, meta.version),
                primary: true,
                hashes: Hashes { sha1: polyio::sha1_bytes(&jar), sha512: crate::modrinth::sha512(&jar) },
            }],
        };
        self.jars.insert(release.id.clone(), jar.clone());
        self.by_sha1.insert(polyio::sha1_bytes(&jar), release.clone());
        self.projects.entry(project).or_default().push(release);
        jar
    }

    /// The libraries V Config needs
    fn stocked() -> Self {
        let mut shelf = Self::default();
        shelf.put("P7dR8mSH", "release", &meta("fabric-api", "0.161.2+26.2", &json!({})));
        shelf.put("Ha28R6CL", "release", &meta("fabric-language-kotlin", "1.14.4+kotlin.2.5.0", &json!({})));
        shelf.put("eHe8QhtD", "release", &meta("polycompose", "3.4.0", &json!({})));
        shelf.put("eHe8QhtD", "release", &meta("polycompose", "3.3.0", &json!({})));
        shelf
    }
}

impl Source for Shelf {
    async fn versions(&self, project: &str, _: Game<'_>) -> Option<Vec<Release>> {
        self.asked.lock().unwrap().push(project.to_owned());
        (!self.offline).then(|| preferred_order(self.projects.get(project).map_or(&[], Vec::as_slice)))
    }
    async fn version_of(&self, sha1: &str) -> Option<Release> {
        self.asked.lock().unwrap().push("hash".to_owned());
        if self.offline { None } else { self.by_sha1.get(sha1).cloned() }
    }
    async fn download(&self, release: &Release) -> Option<Vec<u8>> {
        self.asked.lock().unwrap().push(release.id.clone());
        if self.offline { None } else { self.jars.get(&release.id).cloned() }
    }
}

struct Bench {
    dir: polyio::testing::ScratchDir,
    cache: Cache,
}

impl Bench {
    fn new(name: &str) -> Self {
        let dir = polyio::testing::ScratchDir::new(name);
        std::fs::create_dir_all(dir.path()).unwrap();
        let cache = Cache::new(dir.path().join("cache"));
        Self { dir, cache }
    }

    fn installed(&self, meta: &ModMeta) -> Mod {
        self.with_jar(meta, &jar_of(meta))
    }

    fn with_jar(&self, meta: &ModMeta, jar: &[u8]) -> Mod {
        let file_name = format!("{}.jar", meta.id);
        let path = self.dir.path().join(&file_name);
        std::fs::write(&path, jar).unwrap();
        Mod { key: meta.id.clone(), jar: ModJar::read(&path), path, file_name, fixed: false }
    }

    /// What OneClient's bundles have
    fn bundle(&self) -> Vec<Mod> {
        vec![
            self.installed(&meta("fabric-api", "0.161.2+26.2", &json!({}))),
            self.installed(&meta("fabric-language-kotlin", "1.14.4+kotlin.2.5.0", &json!({}))),
            self.installed(&meta("polycompose", "3.3.0", &json!({}))),
            self.installed(&meta("oneconfig", "1.13.0", &json!({"polycompose": ">=3.2.2"}))),
            self.installed(&meta("polysprint", "1.3.9", &json!({"oneconfigv1": ">=1.11.2"}))),
        ]
    }
}

fn names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| {
            let jar = ModJar::read(p);
            format!("{} {}", jar.meta.id, jar.meta.version)
        })
        .collect()
}

#[tokio::test]
async fn takes_the_place_of_one_config() {
    let bench = Bench::new("vconfig_bundle");
    let shelf = Shelf { offline: true, ..Shelf::default() };
    let out = prepare(GAME, &bench.bundle(), &shelf, &bench.cache).await;
    assert_eq!(names(&out.add), [format!("oneconfig {}", bundled_version())]);
    assert_eq!(out.leave_out, ["oneconfig".to_owned()].into());
    assert!(out.notices.is_empty());
    // everything needed is there, so Modrinth isn't asked
    assert!(shelf.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_assembled_jar_is_whole() {
    let bench = Bench::new("vconfig_whole");
    for mc in ["1.21.1", "1.21.11", "26.1.2", "26.2", "26.3", "26.4.1"] {
        let entry = entry_for(mc).unwrap();
        let path = assembled(entry, &bench.cache).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        for (inside, file) in &entry.nested {
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut zip.by_name(inside).expect(inside), &mut data).unwrap();
            assert_eq!(Some(data.as_slice()), crate::bundled::get(&format!("vconfig/{file}")), "{inside}");
        }
        for i in 0..zip.len() {
            std::io::copy(&mut zip.by_index(i).unwrap(), &mut std::io::sink()).unwrap();
        }
        let jar = ModJar::read(&path);
        assert!(ONE_CONFIG_IDS.iter().all(|id| jar.goes_by(id)), "{mc}: {:?}", jar.own);
        assert_eq!(jar.meta.version, bundled_version());
        // it's what the manifest says it needs
        assert_eq!(jar.meta.depends.get("polycompose"), entry.depends.get("polycompose"));
        // and it's made once
        assert_eq!(assembled(entry, &bench.cache).unwrap(), path);
    }
}

#[tokio::test]
async fn fetches_the_libraries_it_needs() {
    let bench = Bench::new("vconfig_fetch");
    let mut shelf = Shelf::stocked();
    let out = prepare(GAME, &[], &shelf, &bench.cache).await;
    let v_config = format!("oneconfig {}", bundled_version());
    let all = ["fabric-api 0.161.2+26.2", "fabric-language-kotlin 1.14.4+kotlin.2.5.0", "polycompose 3.4.0", v_config.as_str()];
    assert_eq!(names(&out.add), all);
    // offline the next time
    shelf.offline = true;
    let again = prepare(GAME, &[], &shelf, &bench.cache).await;
    assert_eq!(names(&again.add), all);
}

#[tokio::test]
async fn stays_out_when_a_library_is_missing() {
    let bench = Bench::new("vconfig_missing");
    let shelf = Shelf { offline: true, ..Shelf::default() };
    let theirs = [
        bench.installed(&meta("oneconfig", "1.13.0", &json!({}))),
        bench.installed(&meta("held", "1.1.2", &json!({"oneconfigv1": ">=1.13.0"}))),
    ];
    let out = prepare(GAME, &theirs, &shelf, &bench.cache).await;
    // OneConfig and the mod that needs it stay as they are
    assert!(out.add.is_empty() && out.leave_out.is_empty() && out.notices.is_empty(), "{out:?}");
    assert!(out.log[0].contains("Fabric API, Fabric Language Kotlin, PolyCompose"), "{:?}", out.log);
}

/// HeldItemTweaks 1.1.2 is in OneClient's bundles and needs OneConfig 1.13
#[tokio::test]
async fn swaps_a_mod_that_is_too_new() {
    let bench = Bench::new("vconfig_swap");
    let mut shelf = Shelf::stocked();
    let newest = meta("held", "1.1.2", &json!({"oneconfigv1": ">=1.13.0"}));
    let jar = shelf.put("heldproj", "release", &newest);
    shelf.put("heldproj", "release", &meta("held", "1.1.1", &json!({"oneconfigv1": ">=1.13.0"})));
    shelf.put("heldproj", "release", &meta("held", "1.1.0", &json!({"oneconfigv1": ">=1.12.1"})));
    let mut mods = bench.bundle();
    mods.push(bench.with_jar(&newest, &jar));
    let out = prepare(GAME, &mods, &shelf, &bench.cache).await;
    assert_eq!(names(&out.add)[0], "held 1.1.0");
    assert_eq!(out.leave_out, ["held".to_owned(), "oneconfig".to_owned()].into());
    assert_eq!(out.notices.len(), 1);
    assert!(out.notices[0].contains("1.1.0 is used in its place"), "{:?}", out.notices);

    // remembered: nothing is asked the next time, also offline
    shelf.asked.lock().unwrap().clear();
    shelf.offline = true;
    let again = prepare(GAME, &mods, &shelf, &bench.cache).await;
    assert_eq!(again, out);
    assert!(shelf.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn leaves_out_a_mod_with_no_version_that_works() {
    let bench = Bench::new("vconfig_nothing");
    let shelf = Shelf::stocked();
    let mut mods = bench.bundle();
    mods.push(bench.installed(&meta("held", "1.1.2", &json!({"oneconfigv1": ">=1.13.0"}))));
    let out = prepare(GAME, &mods, &shelf, &bench.cache).await;
    assert_eq!(out.add.len(), 1);
    assert!(out.leave_out.contains("held"));
    assert!(out.notices[0].contains("left out"), "{:?}", out.notices);
}

/// A mod can ask for a newer library than V Config does
#[tokio::test]
async fn brings_a_newer_library_for_a_mod() {
    let bench = Bench::new("vconfig_newer");
    let shelf = Shelf::stocked();
    let mut mods = bench.bundle();
    mods.push(bench.installed(&meta("fancy", "1", &json!({"oneconfigv1": "*", "polycompose": ">=3.4"}))));
    let out = prepare(GAME, &mods, &shelf, &bench.cache).await;
    assert_eq!(names(&out.add)[0], "polycompose 3.4.0");
    assert!(out.leave_out.contains("polycompose"));
    assert!(out.log.iter().any(|l| l.contains("which fancy needs")), "{:?}", out.log);
}

#[tokio::test]
async fn an_old_loader_keeps_one_config() {
    let bench = Bench::new("vconfig_loader");
    let shelf = Shelf::stocked();
    let old = Game { loader_version: "0.18.4", ..GAME };
    let out = prepare(old, &bench.bundle(), &shelf, &bench.cache).await;
    assert!(out.add.is_empty() && out.leave_out.is_empty());
    assert!(out.log[0].contains("needs Fabric Loader 0.19.5"), "{:?}", out.log);
    // Quilt numbers its loader differently
    let quilt = Game { loader: Loader::Quilt, ..old };
    assert_eq!(prepare(quilt, &bench.bundle(), &shelf, &bench.cache).await.add.len(), 1);
}
