//! Works out which versions of some mods and their libraries go together, and with what's already installed.
//!
//! It doesn't fetch anything: `next` says what it needs to know, until it says it's done.

use crate::jar::{ModJar, ModMeta};
use crate::modrinth::{MAX_OLDER_VERSIONS, Release};
use crate::version::{in_range, range_text, satisfies};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

/// The game, its loader and Java come with the instance and aren't libraries to pick
const PLATFORM: [&str; 5] = ["minecraft", "java", "fabricloader", "fabric-loader", "quilt_loader"];

/// Two libraries whose needs keep changing each other's version: enough is enough
const MAX_CHANGES: u32 = 50;

#[derive(Debug, Clone, Default)]
pub struct Installed {
    pub file: PathBuf,
    /// Modrinth project id, "" when it isn't from there
    pub project: String,
    /// What Modrinth calls this version
    pub version_number: String,
    pub jar: ModJar,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    LookUp(String),
    Download(String, Box<Release>),
    Done,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub project: String,
    pub version: Release,
    /// The installed jar it takes the place of
    pub replaces: Option<PathBuf>,
    pub wanted: bool,
}

#[derive(Default, Clone)]
struct Entry {
    project: String,
    title: String,
    wanted: bool,
    versions: Vec<Release>,
    /// By version id
    jars: HashMap<String, ModJar>,
    rejected: BTreeSet<usize>,
    /// Index in versions; none (or, for an installed one, that it stays)
    current: Option<usize>,
    /// Index in the installed list
    installed: Option<usize>,
    /// Couldn't be fetched
    broken: String,
    /// The version that was picked first
    passed_over: String,
    /// and what was wrong with it
    why: String,
    /// For a library: who needed this version
    because: String,
}

#[derive(Clone)]
struct Need {
    by: String,
    /// "" for one that's already there
    project: String,
    id: String,
    range: Value,
}

struct Supplier {
    project: String,
    name: String,
    version: String,
}

type Check = Box<dyn Fn(&ModMeta) -> Option<String> + Send>;

#[derive(Default)]
pub struct ModPlan {
    installed: Vec<Installed>,
    present: BTreeSet<String>,
    fixed: Vec<ModMeta>,
    check: Option<Check>,
    entries: BTreeMap<String, Entry>,
    wanted: Vec<String>,
    /// What's going to be installed: the wanted mods first, then their libraries
    reached: Vec<String>,
    /// Library changes since a version was last ruled out
    changes: u32,
}

fn fits(suppliers: &[Supplier], range: &Value) -> bool {
    suppliers.iter().any(|s| satisfies(&s.version, range))
}

fn is_platform(id: &str) -> bool {
    PLATFORM.contains(&id)
}

impl Entry {
    fn picked(&self) -> Option<&Release> {
        self.current.map(|i| &self.versions[i])
    }

    fn jar(&self) -> Option<&ModJar> {
        self.jars.get(&self.picked()?.id)
    }

    fn first_left(&self) -> Option<usize> {
        if self.installed.is_some() || self.rejected.len() > MAX_OLDER_VERSIONS {
            return None;
        }
        (0..self.versions.len()).find(|i| !self.rejected.contains(i))
    }
}

impl ModPlan {
    /// The enabled jars that are there
    pub fn set_installed(&mut self, installed: Vec<Installed>) {
        self.installed = installed;
    }

    /// Projects that never have to be fetched: what's installed, and OneConfig where V Config stands in for it
    pub fn set_present(&mut self, projects: impl IntoIterator<Item = String>) {
        self.present = projects.into_iter().collect();
    }

    /// A mod that will be there too and whose needs count
    pub fn add_fixed(&mut self, meta: ModMeta) {
        self.fixed.push(meta);
    }

    /// Another reason a mod can't be used
    pub fn set_check(&mut self, check: impl Fn(&ModMeta) -> Option<String> + Send + 'static) {
        self.check = Some(Box::new(check));
    }

    /// A mod to install. `versions` as in `preferred_order`.
    pub fn want(&mut self, project: &str, title: &str, versions: Vec<Release>) {
        let current = (!versions.is_empty()).then_some(0);
        self.entries.insert(
            project.to_owned(),
            Entry {
                project: project.to_owned(),
                title: title.to_owned(),
                wanted: true,
                versions,
                current,
                ..Entry::default()
            },
        );
        self.wanted.push(project.to_owned());
    }

    /// An answer to `LookUp`
    pub fn set_versions(&mut self, project: &str, versions: Vec<Release>) {
        let e = self.entries.entry(project.to_owned()).or_default();
        project.clone_into(&mut e.project);
        e.versions = versions;
        e.current = e.first_left();
    }

    pub fn set_lookup_failed(&mut self, project: &str) {
        self.set_versions(project, Vec::new());
        self.break_entry(project, "couldn't be looked up on Modrinth");
    }

    /// An answer to `Download`
    pub fn set_jar(&mut self, project: &str, version: &Release, jar: ModJar) {
        self.entries
            .entry(project.to_owned())
            .or_default()
            .jars
            .insert(version.id.clone(), jar);
    }

    pub fn set_download_failed(&mut self, project: &str) {
        self.break_entry(project, "couldn't be downloaded");
    }

    fn break_entry(&mut self, project: &str, why: &str) {
        why.clone_into(&mut self.entries.entry(project.to_owned()).or_default().broken);
    }

    /// Of a project that's known to be there
    fn entry(&self, project: &str) -> &Entry {
        &self.entries[project]
    }

    fn entry_mut(&mut self, project: &str) -> &mut Entry {
        self.entries.get_mut(project).expect("a known project")
    }

    fn name_of(&self, e: &Entry) -> String {
        if !e.title.is_empty() {
            return e.title.clone();
        }
        if let Some(jar) = e.jars.values().find(|jar| !jar.meta.name.is_empty()) {
            return jar.meta.name.clone();
        }
        if let Some(i) = e.installed {
            return self.installed[i].jar.meta.name.clone();
        }
        e.versions.first().map_or_else(|| e.project.clone(), |v| v.name.clone())
    }

    /// Is another version of this installed jar going to take its place?
    fn superseded(&self, installed: usize) -> bool {
        self.entries
            .get(&self.installed[installed].project)
            .is_some_and(|e| e.installed == Some(installed) && e.current.is_some())
    }

    fn suppliers(&self, id: &str, installed_only: bool) -> Vec<Supplier> {
        let (mut own, mut nested) = (Vec::new(), Vec::new());
        let mut look = |project: &str, jar: &ModJar| {
            let supplier = |version: &String| Supplier {
                project: project.to_owned(),
                name: jar.meta.name.clone(),
                version: version.clone(),
            };
            if let Some(version) = jar.own.get(id) {
                own.push(supplier(version));
            } else if let Some(version) = jar.nested.get(id) {
                nested.push(supplier(version));
            }
        };
        if !installed_only {
            for project in &self.reached {
                if let Some(jar) = self.entry(project).jar() {
                    look(project, jar);
                }
            }
        }
        for (i, there) in self.installed.iter().enumerate() {
            if installed_only || !self.superseded(i) {
                look(&there.project, &there.jar);
            }
        }
        // a mod in the mods folder goes before one inside another mod
        if own.is_empty() { nested } else { own }
    }

    /// Will it be there without us, with V Config?
    fn comes_with_fixed(&self, id: &str) -> bool {
        self.fixed.iter().any(|mods| {
            id == mods.id
                || mods.depends.contains_key(id)
                || (crate::vconfig::is_one_config(&mods.id) && crate::vconfig::is_one_config(id))
        })
    }

    /// Does Modrinth list a library for the picked version that has nothing for this Minecraft version?
    fn has_library_without_versions(&self, e: &Entry) -> bool {
        e.picked().is_some_and(|version| {
            version.related("required").any(|required| {
                self.entries
                    .get(required)
                    .is_some_and(|it| it.installed.is_none() && it.broken.is_empty() && it.versions.is_empty())
            })
        })
    }

    /// What everything else that's going to be there asks of a library
    fn needs_on(&self, project: &str) -> Vec<Need> {
        let library = self.entry(project);
        let mut ids: BTreeSet<&str> = BTreeSet::new();
        for jar in library.jars.values().chain(library.installed.map(|i| &self.installed[i].jar)) {
            ids.extend(jar.own.keys().chain(jar.nested.keys()).map(String::as_str));
        }

        let mut needs = Vec::new();
        let mut collect = |meta: &ModMeta, from: &str, only_if_fits_now: bool| {
            for (id, range) in &meta.depends {
                if !ids.contains(id.as_str()) || is_platform(id) {
                    continue;
                }
                // a mod that was already broken can't be broken by this
                if only_if_fits_now && !fits(&self.suppliers(id, true), range) {
                    continue;
                }
                let mut others = self.suppliers(id, false);
                others.retain(|s| s.project != project);
                if !fits(&others, range) {
                    needs.push(Need {
                        by: meta.name.clone(),
                        project: from.to_owned(),
                        id: id.clone(),
                        range: range.clone(),
                    });
                }
            }
        };
        for other in self.reached.iter().filter(|p| *p != project) {
            if let Some(jar) = self.entry(other).jar() {
                collect(&jar.meta, other, false);
            }
        }
        for meta in &self.fixed {
            collect(meta, "", false);
        }
        for (i, there) in self.installed.iter().enumerate() {
            if Some(i) != library.installed && !self.superseded(i) {
                collect(&there.jar.meta, "", true);
            }
        }
        needs
    }

    fn version_fits(&self, e: &Entry, index: usize, need: &Need) -> bool {
        if let Some(jar) = e.jars.get(&e.versions[index].id) {
            let ids = if jar.goes_by(&need.id) { &jar.own } else { &jar.nested };
            return ids.get(&need.id).is_some_and(|version| satisfies(version, &need.range));
        }
        // Not downloaded yet. Modrinth's version number is only a name, so it counts when it has been the mod's version
        // so far, and otherwise the jar has to tell.
        let mut known = false;
        let mut agrees = |jar: &ModJar, number: &str| {
            known = true;
            // "v1.2.0+mc26.2" and "1.2.0" are the same version
            jar.goes_by(&need.id) && in_range(number, &format!("={}", jar.meta.version))
        };
        for v in &e.versions {
            if let Some(jar) = e.jars.get(&v.id)
                && !agrees(jar, &v.version_number)
            {
                return true;
            }
        }
        if let Some(i) = e.installed
            && !agrees(&self.installed[i].jar, &self.installed[i].version_number)
        {
            return true;
        }
        !known || satisfies(&e.versions[index].version_number, &need.range)
    }

    /// The version to pick for these needs (one that may turn out not to fit once it's downloaded)
    fn newest_for(&self, e: &Entry, needs: &[Need]) -> Option<usize> {
        (0..e.versions.len()).find(|&i| {
            !e.rejected.contains(&i)
                && (e.jars.len() <= MAX_OLDER_VERSIONS || e.jars.contains_key(&e.versions[i].id))
                && needs.iter().all(|need| self.version_fits(e, i, need))
        })
    }

    /// Rules out the picked version of a mod. The libraries start again from their newest, since it may have held them
    /// back.
    fn reject(&mut self, project: &str, why: String) {
        let e = self.entry_mut(project);
        if e.why.is_empty() {
            e.passed_over = match e.jar() {
                Some(jar) if !jar.meta.version.is_empty() => jar.meta.version.clone(),
                _ => e.picked().map(|v| v.version_number.clone()).unwrap_or_default(),
            };
            e.why = why;
        }
        e.rejected.extend(e.current);
        e.current = e.first_left();
        for other in self.entries.values_mut().filter(|other| !other.wanted) {
            other.current = other.first_left();
            other.because.clear();
        }
        self.changes = 0;
    }

    /// Finds the libraries that are needed. `Some` when there's something to do first, `None` when `changed` says so or
    /// everything is known.
    fn reach(&mut self, changed: &mut bool) -> Option<Step> {
        self.reached = self
            .wanted
            .iter()
            .filter(|p| {
                let e = self.entry(p);
                e.current.is_some() && e.broken.is_empty()
            })
            .cloned()
            .collect();
        // installed libraries that are being replaced
        self.reached.extend(
            self.entries
                .values()
                .filter(|e| e.installed.is_some() && e.current.is_some() && e.broken.is_empty())
                .map(|e| e.project.clone()),
        );
        let mut i = 0;
        while i < self.reached.len() {
            let asker = self.reached[i].clone();
            i += 1;
            let required: Vec<String> = self
                .entry(&asker)
                .picked()
                .map(|v| v.related("required").map(str::to_owned).collect())
                .unwrap_or_default();
            for project in required {
                if self.reached.contains(&project)
                    || (self.present.contains(&project) && !self.entries.contains_key(&project))
                {
                    continue;
                }
                let Some(it) = self.entries.get(&project) else {
                    return Some(Step::LookUp(project));
                };
                if it.installed.is_some() && it.current.is_none() {
                    continue; // the installed one stays
                }
                if !it.broken.is_empty() || (it.current.is_none() && !it.versions.is_empty()) {
                    let why = if it.broken.is_empty() { &it.why } else { &it.broken };
                    let why = format!("it needs {}, which can't be used: {why}", self.name_of(it));
                    self.reject(&asker, why);
                    *changed = true;
                    return None;
                }
                if it.current.is_some() {
                    self.reached.push(project);
                }
            }
        }
        self.reached.iter().find_map(|project| {
            let e = self.entry(project);
            let version = e.picked()?;
            e.jar()
                .is_none()
                .then(|| Step::Download(project.clone(), Box::new(version.clone())))
        })
    }

    /// A mod that says the game doesn't start with both it and this one, or about which this one says so. Of two that
    /// are to be installed it's the later one that gives way.
    fn breaks_with(&self, at: usize, project: &str) -> Option<String> {
        let jar = self.entry(project).jar()?;
        let clash = |ours: &ModJar, theirs: &ModJar| {
            let hits = |meta: &ModMeta, of: &ModJar| {
                meta.breaks.iter().any(|(id, range)| {
                    of.own.get(id).or_else(|| of.nested.get(id)).is_some_and(|version| satisfies(version, range))
                })
            };
            (hits(&ours.meta, theirs) || hits(&theirs.meta, ours)).then(|| theirs.meta.name.clone())
        };
        let there = self.installed.iter().enumerate();
        let there = there.filter(|(i, other)| {
            !self.superseded(*i) && (other.project.is_empty() || other.project != project)
        });
        let there = there.map(|(_, other)| &other.jar);
        let added = self.reached[..at].iter().filter_map(|other| self.entry(other).jar());
        let fixed = self.fixed.iter().find_map(|mods| {
            jar.meta
                .breaks
                .get(&mods.id)
                .is_some_and(|range| satisfies(&mods.version, range))
                .then(|| mods.name.clone())
        });
        fixed.or_else(|| there.chain(added).find_map(|other| clash(jar, other)))
    }

    /// Finds one thing that doesn't fit and deals with it. `Some` when it did: with a step when that needs something
    /// first.
    fn settle(&mut self) -> Option<Option<Step>> {
        let reached = self.reached.clone();
        let meta_of = |plan: &Self, project: &str| plan.entry(project).jar().map(|jar| jar.meta.clone()).unwrap_or_default();
        for project in &reached {
            let meta = meta_of(self, project);
            if let Some(why) = self.check.as_ref().and_then(|check| check(&meta)) {
                self.reject(project, why);
                return Some(None);
            }
        }
        for (at, project) in reached.iter().enumerate() {
            if let Some(other) = self.breaks_with(at, project) {
                self.reject(project, format!("it doesn't go with {other}"));
                return Some(None);
            }
        }
        for project in &reached {
            let meta = meta_of(self, project);
            for (id, range) in &meta.depends {
                if is_platform(id) {
                    continue;
                }
                let from = self.suppliers(id, false);
                if from.is_empty() {
                    // The jar insists on something nobody brings. When a library on Modrinth has nothing for this
                    // Minecraft version that's the one, and Fabric wouldn't start the game without it.
                    if self.comes_with_fixed(id) || !self.has_library_without_versions(self.entry(project)) {
                        continue;
                    }
                    self.reject(project, format!("it needs {id}, and there is none for this Minecraft version"));
                    return Some(None);
                }
                if !fits(&from, range) {
                    return Some(self.suit(project, &meta.name, id, range, &from));
                }
            }
        }
        None
    }

    /// Finds a version of a library that suits everyone, or rules out a mod that wants something else
    fn suit(&mut self, project: &str, name: &str, id: &str, range: &Value, from: &[Supplier]) -> Option<Step> {
        let mut library: Option<(String, Vec<Need>)> = None;
        for s in from.iter().filter(|s| !s.project.is_empty() && s.project != project) {
            if !self.entries.contains_key(&s.project) {
                // an installed one
                let mut installed = None;
                for (i, there) in self.installed.iter().enumerate() {
                    if there.project == s.project && (installed.is_none() || there.jar.goes_by(id)) {
                        installed = Some(i);
                    }
                }
                self.entries.insert(
                    s.project.clone(),
                    Entry { project: s.project.clone(), installed, ..Entry::default() },
                );
                return Some(Step::LookUp(s.project.clone()));
            }
            let asked = self.needs_on(&s.project);
            let e = self.entry(&s.project);
            let pick = if e.broken.is_empty() && self.changes < MAX_CHANGES { self.newest_for(e, &asked) } else { None };
            if pick.is_some() && pick != e.current {
                let e = self.entry_mut(&s.project);
                e.current = pick;
                e.because = format!("{name} needs {}", range_text(range));
                self.changes += 1;
                return None;
            }
            library.get_or_insert_with(|| (s.project.clone(), asked));
        }

        // None does. Whoever can't be suited even alone has to give way, else the last one that was added.
        let have = &from[0];
        let range = range_text(range);
        let Some((library, needs)) = library else {
            self.reject(project, format!("it needs {} {range}, and you have {}", have.name, have.version));
            return None;
        };
        let lib = self.entry(&library);
        let lib_name = self.name_of(lib);
        let clash = |own: &Need, other: &Need| {
            format!(
                "it needs {lib_name} {}, but {} needs {}",
                range_text(&own.range),
                other.by,
                range_text(&other.range)
            )
        };
        let mut askers: Vec<&str> = Vec::new();
        for need in &needs {
            if !need.project.is_empty() && !askers.contains(&need.project.as_str()) {
                askers.push(&need.project);
            }
        }
        for asker in &askers {
            let alone: Vec<Need> = needs
                .iter()
                .filter(|n| n.project.is_empty() || n.project == *asker)
                .cloned()
                .collect();
            if self.newest_for(lib, &alone).is_some() {
                continue;
            }
            let hopeless = alone
                .iter()
                .filter(|n| n.project == *asker)
                .find(|n| self.newest_for(lib, std::slice::from_ref(*n)).is_none());
            let why = if let Some(need) = hopeless {
                let what = if lib.broken.is_empty() {
                    "there is none for this Minecraft version".to_owned()
                } else {
                    format!("it {}", lib.broken)
                };
                format!("it needs {lib_name} {}, and {what}", range_text(&need.range))
            } else {
                // fine by itself, but not with what's already there
                let own = alone.iter().rfind(|n| n.project == *asker);
                let other = alone.iter().rfind(|n| n.project != *asker);
                match (own, other) {
                    (Some(own), Some(other)) => clash(own, other),
                    _ => format!("no {lib_name} has everything it needs"),
                }
            };
            let asker = (*asker).to_owned();
            self.reject(&asker, why);
            return None;
        }
        let last = askers.last().map_or(project, |last| *last).to_owned();
        let own = needs.iter().rfind(|n| n.project == last);
        let other = needs.iter().rfind(|n| n.project != last);
        let why = match (own, other) {
            (Some(own), Some(other)) => clash(own, other),
            _ => format!("it needs {lib_name} {range}"),
        };
        self.reject(&last, why);
        None
    }

    /// What it needs to know next
    pub fn next(&mut self) -> Step {
        loop {
            let mut changed = false;
            if let Some(step) = self.reach(&mut changed) {
                return step;
            }
            if changed {
                continue;
            }
            match self.settle() {
                None => return Step::Done,
                Some(Some(step)) => return step,
                Some(None) => {}
            }
        }
    }

    // once next() says Done

    #[must_use]
    pub fn picks(&self) -> Vec<Pick> {
        self.reached
            .iter()
            .filter_map(|project| {
                let e = self.entry(project);
                Some(Pick {
                    project: project.clone(),
                    version: e.picked()?.clone(),
                    replaces: e.installed.map(|i| self.installed[i].file.clone()),
                    wanted: e.wanted,
                })
            })
            .collect()
    }

    /// What was picked otherwise than expected, and why
    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        self.reached
            .iter()
            .filter_map(|project| {
                let e = self.entry(project);
                let name = self.name_of(e);
                let version = &e.jar()?.meta.version;
                if let Some(i) = e.installed {
                    let had = &self.installed[i].jar.meta.version;
                    Some(format!("{name} was updated from {had} to {version}, since {}.", e.because))
                } else if !e.why.is_empty() {
                    Some(format!("{name} {version} was used instead of {} ({}).", e.passed_over, e.why))
                } else if !e.because.is_empty() {
                    Some(format!("{name} {version} was picked, since {}.", e.because))
                } else {
                    None
                }
            })
            .collect()
    }

    /// What isn't installed, and why
    #[must_use]
    pub fn left_out(&self) -> Vec<String> {
        let mut out = Vec::new();
        for project in &self.wanted {
            let e = self.entry(project);
            if !e.broken.is_empty() {
                out.push(format!("{} ({})", self.name_of(e), e.broken));
            } else if e.current.is_none() {
                out.push(format!("{} {} ({})", self.name_of(e), e.passed_over, e.why));
            }
        }
        // Modrinth can list a library that has nothing for this version and isn't needed there, so that alone stops
        // nothing
        for project in &self.reached {
            let Some(version) = self.entry(project).picked() else {
                continue;
            };
            for required in version.related("required") {
                let missing = self
                    .entries
                    .get(required)
                    .is_some_and(|it| it.installed.is_none() && it.versions.is_empty());
                let line = format!("a required library ({required}, nothing for this Minecraft version)");
                if missing && !out.contains(&line) {
                    out.push(line);
                }
            }
        }
        out
    }

    /// How many of the jars it wants have arrived, and how many there are
    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        let have = self.reached.iter().filter(|p| self.entry(p).jar().is_some()).count();
        (have, self.reached.len())
    }
}

#[cfg(test)]
mod tests;
