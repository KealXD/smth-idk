use super::*;
use crate::modrinth::{Dependency, preferred_order};
use serde_json::json;

#[derive(Clone)]
struct Rel {
    number: String,
    kind: &'static str,
    depends: Value,
    breaks: Value,
    requires: Vec<&'static str>,
    /// When it isn't the number
    version: Option<&'static str>,
    nested: Vec<(&'static str, &'static str)>,
}

fn rel(number: &str, kind: &'static str) -> Rel {
    Rel {
        number: number.to_owned(),
        kind,
        depends: json!({}),
        breaks: json!({}),
        requires: Vec::new(),
        version: None,
        nested: Vec::new(),
    }
}

impl Rel {
    fn needs(mut self, depends: Value, requires: &[&'static str]) -> Self {
        self.depends = depends;
        self.requires = requires.to_vec();
        self
    }
    fn not_with(mut self, breaks: Value) -> Self {
        self.breaks = breaks;
        self
    }
    fn is(mut self, version: &'static str) -> Self {
        self.version = Some(version);
        self
    }
    fn with(mut self, id: &'static str, version: &'static str) -> Self {
        self.nested.push((id, version));
        self
    }
    fn jar(&self, id: &str) -> ModJar {
        let version = self.version.unwrap_or(&self.number).to_owned();
        ModJar {
            meta: ModMeta {
                id: id.into(),
                name: id.into(),
                version: version.clone(),
                depends: self.depends.as_object().unwrap().clone(),
                breaks: self.breaks.as_object().unwrap().clone(),
            },
            own: [(id.to_owned(), version)].into(),
            nested: self.nested.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
        }
    }
}

/// Stands in for Modrinth. A project's id doubles as its mod id.
#[derive(Default)]
struct Modrinth {
    projects: HashMap<&'static str, Vec<Rel>>,
    /// Versions or projects that can't be fetched
    offline: Vec<&'static str>,
    downloads: Vec<String>,
    lookups: Vec<String>,
}

impl Modrinth {
    fn new(projects: &[(&'static str, &[Rel])]) -> Self {
        Self { projects: projects.iter().map(|(id, list)| (*id, list.to_vec())).collect(), ..Self::default() }
    }

    fn versions(&self, project: &str) -> Vec<Release> {
        let list: Vec<Release> = self
            .projects
            .get(project)
            .into_iter()
            .flatten()
            .map(|r| Release {
                id: format!("{project}/{}", r.number),
                project_id: project.into(),
                name: format!("{project} {}", r.number),
                version_number: r.number.clone(),
                version_type: r.kind.into(),
                dependencies: r
                    .requires
                    .iter()
                    .map(|p| Dependency { project_id: Some((*p).into()), dependency_type: "required".into() })
                    .collect(),
                files: Vec::new(),
            })
            .collect();
        preferred_order(&list)
    }

    fn want(&self, plan: &mut ModPlan, project: &str) {
        plan.want(project, project, self.versions(project));
    }

    /// Does what the launcher does; returns what gets installed, as "project version"
    fn run(&mut self, plan: &mut ModPlan) -> Vec<String> {
        for _ in 0..1000 {
            match plan.next() {
                Step::Done => {
                    return plan
                        .picks()
                        .iter()
                        .map(|p| format!("{} {}", p.project, p.version.version_number))
                        .collect();
                }
                Step::LookUp(project) => {
                    self.lookups.push(project.clone());
                    if self.offline.contains(&project.as_str()) {
                        plan.set_lookup_failed(&project);
                    } else {
                        plan.set_versions(&project, self.versions(&project));
                    }
                }
                Step::Download(project, version) => {
                    self.downloads.push(version.id.clone());
                    if self.offline.contains(&version.id.as_str()) {
                        plan.set_download_failed(&project);
                        continue;
                    }
                    let release = self.projects[project.as_str()]
                        .iter()
                        .find(|r| r.number == version.version_number)
                        .unwrap();
                    plan.set_jar(&project, &version, release.jar(&project));
                }
            }
        }
        panic!("never done");
    }
}

fn installed(id: &str, r: &Rel, on_modrinth: bool) -> Installed {
    Installed {
        file: format!("/mods/{id}.jar").into(),
        project: if on_modrinth { id.into() } else { String::new() },
        version_number: if on_modrinth { r.number.clone() } else { String::new() },
        jar: r.jar(id),
    }
}

fn present(plan: &mut ModPlan, projects: &[&str]) {
    plan.set_present(projects.iter().map(|p| (*p).to_owned()));
}

fn v_config(depends: &Value) -> ModMeta {
    ModMeta {
        id: "oneconfig".into(),
        name: "V Config".into(),
        version: "1.12.1".into(),
        depends: depends.as_object().unwrap().clone(),
        ..ModMeta::default()
    }
}

/// Player Animation Library for 26.2 as it was on 2026-12-24
fn animation() -> Vec<Rel> {
    vec![
        rel("1.3.1+mc.26.x", "beta"),
        rel("1.3.0+mc.26.x", "beta"),
        rel("1.2.10", "release").is("1.2.10+mc.26.2"),
        rel("1.2.9", "release").is("1.2.9+mc.26.2"),
    ]
}

fn first_note(plan: &ModPlan) -> String {
    plan.notes().first().cloned().unwrap_or_default()
}

/// Emotecraft 3.6.0 needs a newer Player Animation Library than its newest release
#[test]
fn beta_when_no_release_fits() {
    let mut m = Modrinth::new(&[
        ("emotecraft", &[rel("3.6.0-b.build.182", "beta").needs(json!({"animation": ">=1.3.0"}), &["animation"])]),
        ("animation", &animation()),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "emotecraft");
    assert_eq!(m.run(&mut plan), ["emotecraft 3.6.0-b.build.182", "animation 1.3.1+mc.26.x"]);
    assert!(plan.left_out().is_empty());
    assert_eq!(plan.notes().len(), 1);
    assert!(first_note(&plan).contains("emotecraft needs >=1.3.0"), "{}", first_note(&plan));
    // the older release isn't even tried
    assert!(!m.downloads.contains(&"animation/1.2.9".to_owned()));
}

#[test]
fn release_when_one_fits() {
    let mut m = Modrinth::new(&[
        ("emotecraft", &[rel("3.4.0", "beta").needs(json!({"animation": ">=1.2.6+mc.26.2"}), &["animation"])]),
        ("animation", &animation()),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "emotecraft");
    assert_eq!(m.run(&mut plan), ["emotecraft 3.4.0", "animation 1.2.10"]);
    assert!(plan.notes().is_empty());
}

#[test]
fn fits_every_mod() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"lib": ">=1.3.0"}), &["lib"])]),
        ("b", &[rel("1", "release").needs(json!({"lib": "<1.3.1"}), &["lib"])]),
        ("lib", &[rel("1.3.2", "release"), rel("1.3.1", "beta"), rel("1.3.0", "beta"), rel("1.2.0", "release")]),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    m.want(&mut plan, "b");
    assert_eq!(m.run(&mut plan), ["a 1", "b 1", "lib 1.3.0"]);
}

/// With many releases the beta is far down the list
#[test]
fn beta_after_many_releases() {
    let mut lib = vec![rel("2.0.0", "beta")];
    lib.extend((1..=30).rev().map(|i| rel(&format!("1.{i}.0"), "release")));
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"lib": ">=2.0.0"}), &["lib"])]),
        ("lib", &lib),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1", "lib 2.0.0"]);
    assert_eq!(m.downloads.len(), 3);
}

/// The older mod works with the library's release, which is then used again
#[test]
fn older_mod_when_no_library_fits() {
    let mut m = Modrinth::new(&[
        (
            "a",
            &[
                rel("3", "release").needs(json!({"lib": ">=9"}), &["lib"]),
                rel("2", "release").needs(json!({"lib": ">=8"}), &["lib"]),
                rel("1", "release").needs(json!({"lib": ">=1"}), &["lib"]),
            ],
        ),
        ("lib", &[rel("1.3", "beta"), rel("1.2", "release")]),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1", "lib 1.2"]);
    assert!(plan.left_out().is_empty());
    assert_eq!(plan.notes().len(), 1);
    assert!(first_note(&plan).contains("a 1 was used instead of 3 (it needs lib >=9"), "{}", first_note(&plan));
}

#[test]
fn left_out_when_nothing_fits() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("3", "release").needs(json!({"lib": ">=9"}), &["lib"])]),
        ("b", &[rel("1", "release").needs(json!({"other": "*"}), &["other"])]),
        ("lib", &[rel("1.2", "release")]),
        ("other", &[rel("5", "release")]),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    m.want(&mut plan, "b");
    // and not the library that only it needed
    assert_eq!(m.run(&mut plan), ["b 1", "other 5"]);
    assert_eq!(plan.left_out().len(), 1);
    assert!(plan.left_out()[0].contains("a 3 (it needs lib >=9"), "{:?}", plan.left_out());
}

/// As More Culling and the Cull Fewer Leaves of OneClient's performance mods: the game doesn't start with both
#[test]
fn mods_that_break_each_other() {
    let fewer = rel("1.1.3", "release").not_with(json!({"culling": "*", "iris": "<1.7"}));
    let run = |releases: &[Rel], there: &[Installed]| {
        let mut m = Modrinth::new(&[("culling", releases), ("clumps", &[rel("1", "release")])]);
        let mut plan = ModPlan::default();
        plan.set_installed(there.to_vec());
        m.want(&mut plan, "culling");
        m.want(&mut plan, "clumps");
        (m.run(&mut plan), plan.left_out(), plan.notes())
    };

    // what's there says so
    let (picks, left_out, _) = run(&[rel("1.10", "release")], &[installed("fewer", &fewer, false)]);
    assert_eq!(picks, ["clumps 1"]);
    assert_eq!(left_out, ["culling 1.10 (it doesn't go with fewer)"]);

    // what's to be added says so, about some versions, and there is an older one of it that doesn't mind
    let sodium = installed("sodium", &rel("0.9.3", "release"), true);
    let picky = rel("1.10", "release").not_with(json!({"sodium": ["<0.9", "<=0.9.3"]}));
    let (picks, left_out, notes) = run(&[picky.clone(), rel("1.9", "release")], std::slice::from_ref(&sodium));
    assert_eq!(picks, ["culling 1.9", "clumps 1"]);
    assert!(left_out.is_empty());
    assert_eq!(notes, ["culling 1.9 was used instead of 1.10 (it doesn't go with sodium)."]);

    // and a version it doesn't mind
    let newer = installed("sodium", &rel("0.9.4", "release"), true);
    assert_eq!(run(&[picky], &[newer]).0, ["culling 1.10", "clumps 1"]);
}

#[test]
fn of_two_picked_mods_that_break_each_other_the_first_stays() {
    for (a, b) in [(json!({"b": "*"}), json!({})), (json!({}), json!({"a": "*"}))] {
        let mut m = Modrinth::new(&[("a", &[rel("1", "release").not_with(a)]), ("b", &[rel("1", "release").not_with(b)])]);
        let mut plan = ModPlan::default();
        m.want(&mut plan, "a");
        m.want(&mut plan, "b");
        assert_eq!(m.run(&mut plan), ["a 1"]);
        assert_eq!(plan.left_out(), ["b 1 (it doesn't go with a)"]);
    }
}

/// Each is fine alone, so the first one keeps what it needs
#[test]
fn two_mods_that_dont_go_together() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"lib": ">=2"}), &["lib"])]),
        (
            "b",
            &[
                rel("2", "release").needs(json!({"lib": "<2"}), &["lib"]),
                rel("1", "release").needs(json!({"lib": "*"}), &["lib"]),
            ],
        ),
        ("lib", &[rel("2.0", "release"), rel("1.0", "release")]),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    m.want(&mut plan, "b");
    assert_eq!(m.run(&mut plan), ["a 1", "b 1", "lib 2.0"]);
    assert!(first_note(&plan).contains("it needs lib <2, but a needs >=2"), "{}", first_note(&plan));
}

#[test]
fn installed_library_stays_when_it_fits() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"lib": ">=1.0"}), &["lib"])]),
        ("lib", &[rel("2.0", "release")]),
    ]);
    let mut plan = ModPlan::default();
    plan.set_installed(vec![installed("lib", &rel("1.0", "release"), true)]);
    present(&mut plan, &["lib"]);
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1"]);
    assert!(m.lookups.is_empty());
}

/// ... and otherwise it's replaced, with one that the installed mods can use too
#[test]
fn installed_library_too_old() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"lib": ">=2.0"}), &["lib"])]),
        (
            "lib",
            &[rel("3.0", "release"), rel("2.1", "release"), rel("2.0", "release"), rel("1.0", "release")],
        ),
    ]);
    let mut plan = ModPlan::default();
    plan.set_installed(vec![
        installed("lib", &rel("1.0", "release"), true),
        installed("old", &rel("1", "release").needs(json!({"lib": "<3"}), &[]), true),
        installed("broken", &rel("1", "release").needs(json!({"lib": ">=7"}), &[]), true),
    ]);
    present(&mut plan, &["lib", "old", "broken"]);
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1", "lib 2.1"]);
    assert_eq!(plan.picks().last().unwrap().replaces, Some("/mods/lib.jar".into()));
    assert!(
        first_note(&plan).contains("lib was updated from 1.0 to 2.1, since a needs >=2.0"),
        "{}",
        first_note(&plan)
    );
}

#[test]
fn installed_library_that_cant_be_replaced() {
    for by_hand in [true, false] {
        let mut m = Modrinth::new(&[
            (
                "a",
                &[
                    rel("2", "release").needs(json!({"lib": ">=2.0"}), &["lib"]),
                    rel("1", "release").needs(json!({"lib": ">=1.0"}), &["lib"]),
                ],
            ),
            ("lib", &[rel("2.0", "release")]),
        ]);
        let mut plan = ModPlan::default();
        plan.set_installed(vec![installed("lib", &rel("1.0", "release"), !by_hand)]);
        present(&mut plan, &["lib"]);
        m.offline = if by_hand { vec![] } else { vec!["lib"] };
        m.want(&mut plan, "a");
        assert_eq!(m.run(&mut plan), ["a 1"]);
        assert!(first_note(&plan).contains("it needs lib >=2.0"), "{}", first_note(&plan));
    }
}

/// "mc26.2-0.9" isn't the mod's version, so the jar has to tell
#[test]
fn version_numbers_that_say_nothing() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"lib": ">=0.9"}), &["lib"])]),
        (
            "lib",
            &[
                rel("mc26.2-0.10", "beta").is("0.10"),
                rel("mc26.2-0.9", "beta").is("0.9"),
                rel("mc26.2-0.8", "release").is("0.8"),
                rel("mc26.2-0.7", "release").is("0.7"),
            ],
        ),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1", "lib mc26.2-0.10"]);
}

/// Mods can ask for one of the modules inside Fabric API
#[test]
fn modules_inside_a_library() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"rendering": ">=12.5"}), &[])]),
        ("api", &[rel("0.161", "release").with("rendering", "25.3")]),
    ]);
    let mut plan = ModPlan::default();
    plan.set_installed(vec![installed("api", &rel("0.100", "release").with("rendering", "11.0"), true)]);
    present(&mut plan, &["api"]);
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1", "api 0.161"]);
}

#[test]
fn libraries_need_libraries() {
    let mut m = Modrinth::new(&[
        ("a", &[rel("1", "release").needs(json!({"ui": ">=2"}), &["ui"])]),
        (
            "ui",
            &[
                rel("3", "beta").needs(json!({"kotlin": ">=9"}), &["kotlin"]),
                rel("2", "beta").needs(json!({"kotlin": ">=1.5"}), &["kotlin"]),
                rel("1", "release").needs(json!({}), &["kotlin"]),
            ],
        ),
        ("kotlin", &[rel("1.5", "beta"), rel("1.4", "release")]),
    ]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1", "ui 2", "kotlin 1.5"]);
}

#[test]
fn what_cant_be_fetched() {
    // the mod, its library, its library's versions
    for offline in ["a/1", "lib/1", "lib"] {
        let mut m = Modrinth::new(&[
            ("a", &[rel("1", "release").needs(json!({}), &["lib"])]),
            ("b", &[rel("1", "release")]),
            ("lib", &[rel("1", "release")]),
        ]);
        m.offline = vec![offline];
        let mut plan = ModPlan::default();
        m.want(&mut plan, "a");
        m.want(&mut plan, "b");
        assert_eq!(m.run(&mut plan), ["b 1"], "{offline}");
        assert_eq!(plan.left_out().len(), 1, "{offline}");
        assert!(plan.left_out()[0].starts_with("a "), "{:?}", plan.left_out());
    }
}

/// Modrinth can list a library that has nothing for this version; that didn't stop a mod before either
#[test]
fn library_without_versions() {
    let mut m = Modrinth::new(&[("a", &[rel("1", "release").needs(json!({}), &["lib"])])]);
    let mut plan = ModPlan::default();
    m.want(&mut plan, "a");
    assert_eq!(m.run(&mut plan), ["a 1"]);
    assert_eq!(plan.left_out().len(), 1);
}

/// CrashPatch 2.3.3 on 26.4: its jar needs notenoughcrashes, which has nothing for that version. The game wouldn't start.
#[test]
fn needed_library_without_versions() {
    let newest = rel("2", "release").needs(json!({"crashes": ">=4.5.1", "oneconfigv1": "*"}), &["lib"]);
    let mut m = Modrinth::new(&[("a", std::slice::from_ref(&newest)), ("b", &[rel("1", "release")])]);
    let mut plan = ModPlan::default();
    plan.add_fixed(v_config(&json!({})));
    m.want(&mut plan, "a");
    m.want(&mut plan, "b");
    assert_eq!(m.run(&mut plan), ["b 1"]);
    assert_eq!(plan.left_out().len(), 1);
    assert!(plan.left_out()[0].contains("needs crashes"), "{:?}", plan.left_out());

    // an older version that doesn't need it is used, and what comes with V Config isn't missing
    let mut older =
        Modrinth::new(&[("a", &[newest, rel("1", "release").needs(json!({"oneconfigv1": "*"}), &["lib"])])]);
    let mut second = ModPlan::default();
    second.add_fixed(v_config(&json!({})));
    older.want(&mut second, "a");
    assert_eq!(older.run(&mut second), ["a 1"]);

    // somebody else can bring it too
    let mut third = ModPlan::default();
    third.set_installed(vec![installed("crashes", &rel("4.6", "release"), false)]);
    third.add_fixed(v_config(&json!({})));
    m.want(&mut third, "a");
    assert_eq!(m.run(&mut third), ["a 2"]);
}

/// V Config stands in for OneConfig: mods have to work with it, and libraries have to be new enough for it
#[test]
fn with_v_config() {
    let mut m = Modrinth::new(&[
        (
            "hud",
            &[
                rel("2", "release").needs(json!({"oneconfig": ">=1.13", "compose": "*"}), &["oneconfig", "compose"]),
                rel("1", "release").needs(json!({"oneconfig": ">=1.12", "compose": "<3.3"}), &["oneconfig", "compose"]),
            ],
        ),
        ("compose", &[rel("3.3", "release"), rel("3.1", "release"), rel("3.2", "beta")]),
    ]);
    let mut plan = ModPlan::default();
    present(&mut plan, &["oneconfig"]);
    plan.add_fixed(v_config(&json!({"compose": ">=3.2"})));
    plan.set_check(|meta| crate::vconfig::why_not_with(meta, "1.12.1", &serde_json::Map::new()));
    m.want(&mut plan, "hud");
    assert_eq!(m.run(&mut plan), ["hud 1", "compose 3.2"]);
    assert!(first_note(&plan).contains("V Config is 1.12.1"), "{}", first_note(&plan));
}
