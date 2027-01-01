//! "Optimise" and "Extras": works out which of a set of mods an instance can still use, and puts the picked ones in with
//! the libraries they need, in versions that go together. Nothing is added to the instance before that's known.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use brthrhd::jar::ModJar;
use brthrhd::launch::{Cache, Loader};
use brthrhd::mod_plan::{Installed, ModPlan, Step};
use brthrhd::modrinth::{self, Release};
use brthrhd::optimise::{self, Candidate, Kind, plain_id};
use brthrhd::settings::OwnMod;
use brthrhd::vconfig;
use oneclient_cluster::ProfileUpdate;
use oneclient_common::Patch;
use oneclient_common::domain::{ContentType, GameLoader, ProviderId};
use oneclient_common::paths;
use oneclient_content::packages::PackageStore;
use oneclient_content::packages::local_manifest::{read_jar_bundled_mod_ids, read_jar_mod_id};
use oneclient_content::packages::store::{DownloadMeta, artifact_absolute_path, manifest};
use oneclient_content::packages::types::ProjectDetail;

use crate::clusters::Cluster;
use crate::state::LauncherState;

/// Many small requests at once, but not so many that Modrinth minds
const LOOKUPS_AT_ONCE: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Installed,
    /// The launcher puts it into the game by itself
    Included,
    /// Another mod does the same
    NotNeeded(&'static str),
    /// Nothing for this Minecraft version and loader
    Unavailable,
    Unknown(String),
    /// The version that would be installed
    Available(Box<Release>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub mod_: Candidate,
    pub status: Status,
}

/// What Java has now and should have
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Memory {
    pub mods: usize,
    pub total_mb: u32,
    pub current_mb: u32,
    pub recommended_mb: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoaderUpdate {
    pub current: String,
    /// None when that's the newest
    pub newest: Option<String>,
}

/// How things are with an instance
#[derive(Debug, Clone)]
pub struct Survey {
    pub kind: Kind,
    pub cluster: Cluster,
    pub rows: Vec<Row>,
    pub loader: Option<LoaderUpdate>,
    pub memory: Memory,
    /// Modrinth couldn't be asked
    pub offline: bool,
    versions: HashMap<String, Vec<Release>>,
    /// The mods that are turned on
    installed: Vec<Installed>,
    /// Modrinth projects that are there, turned on or not
    present: BTreeSet<String>,
}

impl PartialEq for Survey {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.cluster.id == other.cluster.id && self.rows == other.rows
    }
}

/// What to do about it
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub mods: Vec<&'static str>,
    pub loader: bool,
    pub memory: bool,
    pub collector: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    Resolving,
    Downloading { name: String, done: usize, of: usize },
    Installing,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub installed: Vec<String>,
    /// Slugs from the list
    pub done: Vec<&'static str>,
    /// What isn't there now and why
    pub failed: Vec<String>,
    /// What was picked otherwise than expected
    pub notes: Vec<String>,
    pub loader: Option<String>,
    pub java: bool,
}

/// The loader as Modrinth calls it, with the ones whose mods it runs too
fn loader_names(loader: GameLoader) -> &'static [&'static str] {
    match loader {
        GameLoader::Fabric => Loader::Fabric.modrinth_names(),
        GameLoader::Quilt => Loader::Quilt.modrinth_names(),
        GameLoader::Forge => &["forge"],
        GameLoader::NeoForge => &["neoforge"],
        GameLoader::Vanilla | GameLoader::Ornithe => &[],
    }
}

/// Only Fabric and Quilt go by what's in fabric.mod.json, which a jar for several loaders can have too
fn reads_fabric_json(loader: GameLoader) -> bool {
    matches!(loader, GameLoader::Fabric | GameLoader::Quilt)
}

struct Jar {
    sha1: String,
    path: PathBuf,
    enabled: bool,
}

/// The instance's mods, including the ones somebody put into its folder by hand
async fn jars_of(state: &LauncherState, cluster: &Cluster) -> anyhow::Result<Vec<Jar>> {
    let content = state.services.content();
    let mut jars = Vec::new();
    for link in PackageStore::list_linked_artifacts(cluster.id, &content).await? {
        if link.content_type != ContentType::Mod {
            continue;
        }
        if let Some(artifact) = PackageStore::cached_artifact(&link.hash, &content).await? {
            jars.push(Jar { sha1: link.hash, path: artifact.path, enabled: link.enabled });
        }
    }
    let known: BTreeSet<String> = jars.iter().map(|jar| jar.sha1.clone()).collect();
    let mut folders = BTreeSet::from([cluster.dir()?]);
    folders.insert(cluster.game_dir()?);
    for root in folders {
        let mut ours = BTreeSet::new();
        for name in [manifest::MANIFEST_NAME, manifest::MODS_MANIFEST_NAME] {
            if let Some(manifest) = manifest::load(&root, name).await {
                ours.extend(manifest.entries.into_iter().map(|entry| entry.path));
            }
        }
        let Ok(mut entries) = tokio::fs::read_dir(root.join(ContentType::Mod.folder_name())).await else {
            continue;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let (name, path) = (entry.file_name().to_string_lossy().into_owned(), entry.path());
            let lower = name.to_lowercase();
            let enabled = lower.ends_with(".jar");
            if !(enabled || lower.ends_with(".jar.disabled"))
                || ours.contains(&manifest::entry_path(ContentType::Mod.folder_name(), &name))
                || !tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file())
            {
                continue;
            }
            let Ok(sha1) = polyio::sha1_file(&path).await else {
                continue;
            };
            if !known.contains(&sha1) {
                jars.push(Jar { sha1, path, enabled });
            }
        }
    }
    Ok(jars)
}

async fn ids_of(jar: &Jar) -> BTreeSet<String> {
    let mut ids: BTreeSet<String> = read_jar_mod_id(&jar.path).await.into_iter().map(|id| plain_id(&id.id)).collect();
    ids.extend(read_jar_bundled_mod_ids(&jar.path).await.into_iter().map(|id| plain_id(&id.id)));
    ids
}

async fn read_jars(cache_dir: PathBuf, jars: Vec<(String, PathBuf)>) -> Vec<ModJar> {
    // unpacks jars it hasn't seen before
    tokio::task::spawn_blocking(move || {
        let cache = Cache::new(cache_dir);
        jars.iter().map(|(sha1, path)| cache.describe(sha1, path)).collect()
    })
    .await
    .unwrap_or_default()
}

fn cache_dir() -> anyhow::Result<PathBuf> {
    Ok(paths::caches_dir()?.join("brthrhd").join("mods"))
}

async fn newest_loader(state: &Arc<LauncherState>, cluster: &Cluster) -> anyhow::Result<Option<LoaderUpdate>> {
    if !reads_fabric_json(cluster.mc_loader) {
        return Ok(None);
    }
    let Some(current) = cluster.mc_loader_version.clone() else {
        return Ok(None);
    };
    let mc_version = oneclient_common::version::normalize_mc_version_input(&cluster.mc_version);
    let offered = {
        let mut metadata = state.metadata.lock().await;
        crate::game::get_loader_versions(&mut metadata, &state.services.mc(), &mc_version, cluster.mc_loader).await?
    };
    let newest = offered
        .into_iter()
        .find(|version| !version.contains('-'))
        .filter(|newest| oneclient_content::modpacks::is_newer_version(newest, &current));
    Ok(Some(LoaderUpdate { current, newest }))
}

/// Looks at the instance and asks Modrinth what there is for it
pub async fn survey(state: &Arc<LauncherState>, cluster_id: i64, kind: Kind) -> anyhow::Result<Survey> {
    let cluster = state.clusters.get(cluster_id).await?;
    let net = &state.services.requester;
    let loaders = loader_names(cluster.mc_loader);
    let jars = jars_of(state, &cluster).await?;
    let mut ids = BTreeSet::new();
    for jar in &jars {
        ids.extend(ids_of(jar).await);
    }

    // which of the jars are Modrinth projects
    let sha1s: Vec<String> = jars.iter().map(|jar| jar.sha1.clone()).collect();
    let mut offline = false;
    let releases = if sha1s.is_empty() || loaders.is_empty() {
        HashMap::new()
    } else {
        modrinth::versions_of_files(net, &sha1s).await.unwrap_or_else(|err| {
            tracing::warn!(cluster_id, %err, "couldn't ask Modrinth about the instance's mods");
            offline = true;
            HashMap::new()
        })
    };
    let mut present: BTreeSet<String> = releases.values().map(|release| release.project_id.clone()).collect();
    let content = state.services.content();
    match oneclient_content::bundles::enabled_bundle_projects(cluster_id, &state.bundles, &content).await {
        Ok(projects) => present.extend(projects),
        Err(err) => tracing::warn!(cluster_id, %err, "couldn't tell what the bundles bring"),
    }
    let mut installed = Vec::new();
    if reads_fabric_json(cluster.mc_loader) {
        let on: Vec<&Jar> = jars.iter().filter(|jar| jar.enabled).collect();
        let read = read_jars(cache_dir()?, on.iter().map(|jar| (jar.sha1.clone(), jar.path.clone())).collect()).await;
        for (jar, description) in on.into_iter().zip(read) {
            let release = releases.get(&jar.sha1);
            installed.push(Installed {
                file: jar.path.clone(),
                project: release.map(|r| r.project_id.clone()).unwrap_or_default(),
                version_number: release.map(|r| r.version_number.clone()).unwrap_or_default(),
                jar: description,
            });
        }
    }

    let global = state.settings.read().global_game_settings.clone();
    let profile = state.clusters.resolve_settings(&global, &cluster).await?;
    let total_mb = u32::try_from(oneclient_common::total_ram_mb()).unwrap_or(u32::MAX);
    let mods = jars.iter().filter(|jar| jar.enabled).count();
    let memory = Memory {
        mods,
        total_mb,
        current_mb: profile.mem_max.unwrap_or_else(oneclient_common::default_mem_max),
        recommended_mb: optimise::recommended_memory(mods, total_mb),
    };

    let mut versions = HashMap::new();
    let mut rows = Vec::new();
    let mut asked = tokio::task::JoinSet::new();
    let places = Arc::new(tokio::sync::Semaphore::new(LOOKUPS_AT_ONCE));
    let emotes_come_along = state.settings.read().brthrhd.mods.wanted(OwnMod::Emotes, cluster_id)
        && brthrhd::emotes::entry_for(&cluster.mc_version).is_some();
    for (at, mod_) in optimise::candidates(kind, loaders).into_iter().enumerate() {
        let status = if mod_.is_among(&ids) {
            Status::Installed
        } else if let Some(other) = mod_.covered_by(&ids) {
            Status::NotNeeded(other)
        } else if mod_.slug == "emotecraft" && emotes_come_along {
            Status::Included
        } else {
            let (net, places, mc_version) = (net.clone(), places.clone(), cluster.mc_version.clone());
            asked.spawn(async move {
                let _place = places.acquire().await;
                (at, modrinth::versions(&net, mod_.slug, loaders, &mc_version).await)
            });
            Status::Unavailable
        };
        rows.push(Row { mod_, status });
    }
    while let Some(answer) = asked.join_next().await {
        let (at, found) = answer?;
        rows[at].status = match found {
            Err(err) => Status::Unknown(err.to_string()),
            Ok(found) => match found.first().cloned() {
                None => Status::Unavailable,
                Some(best) if present.contains(&best.project_id) => Status::Installed,
                Some(best) => {
                    versions.insert(best.project_id.clone(), found);
                    Status::Available(Box::new(best))
                }
            },
        };
    }
    offline |= !rows.is_empty() && rows.iter().all(|row| matches!(row.status, Status::Unknown(_)));

    let loader = newest_loader(state, &cluster).await.unwrap_or_else(|err| {
        tracing::warn!(cluster_id, %err, "couldn't look up the newest loader");
        None
    });
    Ok(Survey { kind, cluster, rows, loader, memory, offline, versions, installed, present })
}

/// What the plan fetches and where it ended up
struct Fetched {
    projects: HashMap<String, ProjectDetail>,
    /// By version id
    hashes: HashMap<String, String>,
}

impl Fetched {
    async fn jar(
        &mut self,
        state: &LauncherState,
        cluster: &Cluster,
        project: &str,
        release: &Release,
    ) -> anyhow::Result<PathBuf> {
        let content = state.services.content();
        let provider = state.services.packages.get(ProviderId::Modrinth)?;
        if !self.projects.contains_key(project) {
            self.projects.insert(project.to_owned(), provider.get_project(project, &content).await?);
        }
        let version = provider.get_version(project, &release.id, &content).await?;
        let meta = DownloadMeta::new(&cluster.mc_version, cluster.mc_loader);
        let artifact = PackageStore::download_and_cache(
            ProviderId::Modrinth,
            &self.projects[project],
            &version,
            false,
            Some(&meta),
            None,
            &content,
        )
        .await?;
        self.hashes.insert(release.id.clone(), artifact.hash);
        Ok(artifact_absolute_path(&artifact.path)?)
    }
}

/// A chosen mod that says it doesn't go with something installed or chosen is dropped
fn without_clashes<'a>(
    chosen: Vec<(&'a Candidate, &'a Release)>,
    present: &BTreeSet<String>,
    failed: &mut Vec<String>,
) -> Vec<(&'a Candidate, &'a Release)> {
    let mut projects: BTreeSet<&str> = present.iter().map(String::as_str).collect();
    projects.extend(chosen.iter().map(|(_, release)| release.project_id.as_str()));
    let mut kept = Vec::new();
    for (mod_, release) in chosen.into_iter().rev() {
        if release.related("incompatible").any(|id| projects.contains(id)) {
            failed.push(format!("{} (incompatible with another mod)", mod_.title));
            projects.remove(release.project_id.as_str());
        } else {
            kept.push((mod_, release));
        }
    }
    kept.reverse();
    kept
}

async fn add_mods(
    state: &Arc<LauncherState>,
    survey: &Survey,
    choice: &Choice,
    report: &mut Report,
    progress: &impl Fn(Progress),
) -> anyhow::Result<()> {
    let cluster = &survey.cluster;
    let chosen = survey.rows.iter().filter(|row| choice.mods.contains(&row.mod_.slug)).filter_map(|row| match &row.status {
        Status::Available(release) => Some((&row.mod_, &**release)),
        _ => None,
    });
    let mut present = survey.present.clone();
    // V Config comes with the launcher and stands in for OneConfig, which isn't fetched as a dependency then
    let wants_v_config = state.settings.read().brthrhd.mods.wanted(OwnMod::VConfig, cluster.id);
    let fabric = reads_fabric_json(cluster.mc_loader);
    let v_config = (fabric && wants_v_config).then(|| vconfig::entry_for(&cluster.mc_version)).flatten();
    if v_config.is_some() {
        present.insert(vconfig::ONE_CONFIG_PROJECT.to_owned());
    }
    let chosen = without_clashes(chosen.collect(), &present, &mut report.failed);
    if chosen.is_empty() {
        return Ok(());
    }

    let mut plan = ModPlan::default();
    plan.set_present(present);
    if fabric {
        // the launch step puts the current V Config in OneConfig's place
        let kept = |jar: &&Installed| v_config.is_none() || !jar.jar.own.contains_key("oneconfig");
        plan.set_installed(survey.installed.iter().filter(kept).cloned().collect());
    }
    if let Some(entry) = v_config {
        let mc_version = cluster.mc_version.clone();
        plan.set_check(move |meta| vconfig::why_not(meta, &mc_version));
        plan.add_fixed(brthrhd::jar::ModMeta {
            id: "oneconfig".to_owned(),
            name: "V Config".to_owned(),
            version: vconfig::bundled_version().to_owned(),
            depends: entry.depends.clone(),
            ..brthrhd::jar::ModMeta::default()
        });
    }
    for (mod_, release) in &chosen {
        let versions = survey.versions.get(&release.project_id).cloned().unwrap_or_default();
        plan.want(&release.project_id, mod_.title, versions);
    }

    progress(Progress::Resolving);
    let loaders = loader_names(cluster.mc_loader);
    let mut fetched = Fetched { projects: HashMap::new(), hashes: HashMap::new() };
    loop {
        match plan.next() {
            Step::LookUp(project) => {
                match modrinth::versions(&state.services.requester, &project, loaders, &cluster.mc_version).await {
                    Ok(versions) => plan.set_versions(&project, versions),
                    Err(err) => {
                        tracing::warn!(project, %err, "couldn't look up a library");
                        plan.set_lookup_failed(&project);
                    }
                }
            }
            Step::Download(project, release) => {
                let (done, of) = plan.progress();
                progress(Progress::Downloading { name: release.name.clone(), done, of });
                match fetched.jar(state, cluster, &project, &release).await {
                    Ok(path) => {
                        let jar = if fabric {
                            let hash = fetched.hashes[&release.id].clone();
                            read_jars(cache_dir()?, vec![(hash, path)]).await.pop().unwrap_or_default()
                        } else {
                            ModJar::default()
                        };
                        plan.set_jar(&project, &release, jar);
                    }
                    Err(err) => {
                        tracing::warn!(project, %err, "couldn't download a mod");
                        plan.set_download_failed(&project);
                    }
                }
            }
            Step::Done => break,
        }
    }

    progress(Progress::Installing);
    report.failed.extend(plan.left_out());
    report.notes.extend(plan.notes());
    let content = state.services.content();
    // libraries first, so no mod is ever there without the ones it needs
    for pick in plan.picks().into_iter().rev() {
        let title = chosen.iter().find(|(_, r)| r.project_id == pick.project).map(|(mod_, _)| *mod_);
        let name = title.map_or_else(|| pick.version.name.clone(), |mod_| mod_.title.to_owned());
        let project = fetched.projects.get(&pick.project);
        let added = async {
            let project = project.ok_or_else(|| anyhow::anyhow!("it was never fetched"))?;
            let provider = state.services.packages.get(ProviderId::Modrinth)?;
            let version = provider.get_version(&pick.project, &pick.version.id, &content).await?;
            // Modrinth has already gone by the version and the loader
            let (artifact, _) = PackageStore::install_to_cluster(
                ProviderId::Modrinth,
                project,
                &version,
                cluster.id,
                true,
                false,
                None,
                &content,
            )
            .await?;
            oneclient_content::bundles::set_artifact_enabled_to(cluster.id, &artifact.hash, true, &content).await?;
            PackageStore::mark_artifact_new(cluster.id, &artifact.hash, &content).await?;
            // two versions of a library side by side are no good
            if let Some(old) = &pick.replaces {
                turn_off(state, cluster, old, &artifact.hash).await?;
            }
            anyhow::Ok(())
        };
        match added.await {
            Ok(()) => {
                report.installed.push(name);
                report.done.extend(title.map(|mod_| mod_.slug));
            }
            Err(err) => {
                tracing::warn!(cluster_id = cluster.id, project = %pick.project, %err, "couldn't add a mod");
                report.failed.push(format!("{name} ({err})"));
            }
        }
    }
    report.installed.reverse();
    Ok(())
}

/// Turns off the jar that another version has taken the place of
async fn turn_off(state: &LauncherState, cluster: &Cluster, old: &std::path::Path, new: &str) -> anyhow::Result<()> {
    let content = state.services.content();
    for link in PackageStore::list_linked_artifacts(cluster.id, &content).await? {
        let Some(artifact) = PackageStore::cached_artifact(&link.hash, &content).await? else {
            continue;
        };
        if artifact.path == old {
            if link.enabled && link.hash != new {
                oneclient_content::bundles::set_artifact_enabled_to(cluster.id, &link.hash, false, &content).await?;
            }
            return Ok(());
        }
    }
    // put into the folder by hand, or no longer linked
    if old.starts_with(cluster.dir()?) || old.starts_with(cluster.game_dir()?) {
        let mut off = old.as_os_str().to_owned();
        off.push(".disabled");
        if tokio::fs::try_exists(old).await? {
            tokio::fs::rename(old, off).await?;
        }
    }
    Ok(())
}

async fn tune_java(state: &Arc<LauncherState>, survey: &Survey, choice: &Choice) -> anyhow::Result<()> {
    let cluster_id = survey.cluster.id;
    let mut update = ProfileUpdate::default();
    if choice.memory {
        update.mem_max = Patch::Set(survey.memory.recommended_mb);
    }
    if choice.collector {
        let global = state.settings.read().global_game_settings.clone();
        let profile = state.clusters.resolve_settings(&global, &survey.cluster).await?;
        let args = profile.launch_args.unwrap_or_default();
        let kept = optimise::without_collector_flags(&args);
        if kept != args.split_whitespace().collect::<Vec<_>>().join(" ") {
            update.launch_args = Patch::Set(kept);
        }
        if !state.settings.read().brthrhd.performance.tunes(cluster_id) {
            crate::additions::change_settings(state, |settings| {
                settings.performance.also_in.insert(cluster_id);
            })
            .await;
        }
    }
    if choice.memory || !update.launch_args.is_unchanged() {
        state.clusters.update_profile(cluster_id, update).await?;
    }
    Ok(())
}

/// Puts the choice into effect
pub async fn apply(
    state: &Arc<LauncherState>,
    survey: &Survey,
    choice: &Choice,
    progress: impl Fn(Progress),
) -> anyhow::Result<Report> {
    let cluster_id = survey.cluster.id;
    let _write = crate::busy::ClusterWrite::take(cluster_id);
    let _instance = oneclient_content::packages::instance_install_guard(cluster_id).await;
    if crate::clusters::is_resetting(cluster_id) {
        anyhow::bail!("this instance is being reset or copied, try again in a moment");
    }
    if state.games.is_running(cluster_id) {
        anyhow::bail!("close the game first");
    }
    let mut report = Report::default();
    if !survey.offline {
        add_mods(state, survey, choice, &mut report, &progress).await?;
    }
    let newest = survey.loader.as_ref().and_then(|loader| loader.newest.clone());
    if let Some(newest) = newest.filter(|_| choice.loader) {
        match crate::clusters::set_loader_version(state, cluster_id, newest.clone()).await {
            Ok(_) => report.loader = Some(newest),
            Err(err) => report.failed.push(format!("{} Loader {newest} ({err})", survey.cluster.mc_loader)),
        }
    }
    if choice.memory || choice.collector {
        match tune_java(state, survey, choice).await {
            Ok(()) => report.java = true,
            Err(err) => report.failed.push(format!("the Java settings ({err})")),
        }
    }
    Ok(report)
}
