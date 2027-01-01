//! Puts Brthrhd's own mods into a game that's about to start, once its content is in place.
//!
//! They're handed to the loader from the cache, so the mods folder stays the player's. What can't be loaded next to them is
//! taken out of the folder for this launch the way a package is that was switched off; the next launch puts it back first.

use std::collections::BTreeSet;
use std::path::Path;

use brthrhd::cosmetics::{self, Wardrobe};
use brthrhd::launch::{Cache, Game, Loader, Mod, Online, Outcome, Plan, Source};
use brthrhd::settings::{OwnMod, Settings};
use brthrhd::{emotes, polyplus, vconfig};
use oneclient_common::domain::{ContentType, GameLoader};
use oneclient_common::paths;
use oneclient_content::packages::store::manifest::{self, MaterializedManifest};
use oneclient_content::packages::store::remove_entry;

use crate::LauncherResult;
use crate::clusters::Cluster;
use crate::state::LauncherServices;

/// The folder mods are loaded from, and the note of which of its files are ours
struct ModsFolder<'a> {
    root: &'a Path,
    manifest_name: &'static str,
    cluster_id: i64,
}

impl ModsFolder<'_> {
    async fn manifest(&self) -> Option<MaterializedManifest> {
        manifest::load(self.root, self.manifest_name)
            .await
            .filter(|loaded| loaded.cluster_id == self.cluster_id)
    }

    /// Every mod the loader will find, and what it says about itself
    async fn mods(&self, cache: &Cache) -> Vec<Mod> {
        let manifest = self.manifest().await;
        let dir = self.root.join(ContentType::Mod.folder_name());
        let Ok(mut entries) = tokio::fs::read_dir(&dir).await else {
            return Vec::new();
        };
        let mut found = Vec::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // the loader follows links, so whatever is behind one counts
            let path = entry.path();
            if !name.to_lowercase().ends_with(".jar") || !tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file()) {
                continue;
            }
            let relative = manifest::entry_path(ContentType::Mod.folder_name(), &name);
            let ours = manifest
                .as_ref()
                .and_then(|m| m.entries.iter().find(|entry| entry.path == relative));
            let hash = match ours {
                Some(entry) => entry.hash.clone(),
                None => polyio::sha1_file(&path).await.unwrap_or_default(),
            };
            found.push((name, path, hash, ours.is_none()));
        }
        found.sort();
        let cache = Cache::new(&cache.dir);
        // unpacks jars it hasn't seen before
        tokio::task::spawn_blocking(move || {
            found
                .into_iter()
                .map(|(name, path, hash, fixed)| Mod {
                    key: name.clone(),
                    file_name: name,
                    jar: cache.describe(&hash, &path),
                    path,
                    fixed,
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    /// Takes these out of the folder until the next launch puts them back
    async fn set_aside(&self, names: &BTreeSet<String>) -> LauncherResult<()> {
        if names.is_empty() {
            return Ok(());
        }
        let _guard = manifest::lock().await;
        let Some(mut current) = self.manifest().await else {
            return Ok(());
        };
        let gone: BTreeSet<String> = names
            .iter()
            .map(|name| manifest::entry_path(ContentType::Mod.folder_name(), name))
            .collect();
        // the note goes first: a file that's missing but noted would look like the player had deleted it
        let listed: Vec<String> = current
            .entries
            .iter()
            .filter(|entry| gone.contains(&entry.path))
            .map(|entry| entry.path.clone())
            .collect();
        current.entries.retain(|entry| !gone.contains(&entry.path));
        manifest::save(self.root, self.manifest_name, &current).await;
        for path in listed {
            remove_entry(&self.root.join(path)).await?;
        }
        Ok(())
    }
}

fn game_of<'a>(cluster: &'a Cluster, loader_version: Option<&'a str>) -> Option<Game<'a>> {
    let loader = match cluster.mc_loader {
        GameLoader::Fabric => Loader::Fabric,
        GameLoader::Quilt => Loader::Quilt,
        _ => return None,
    };
    Some(Game { mc_version: &cluster.mc_version, loader, loader_version: loader_version.unwrap_or_default() })
}

async fn plan(
    game: Game<'_>,
    cluster_id: i64,
    mods: Vec<Mod>,
    settings: &Settings,
    account: &str,
    game_dir: &Path,
    cache: &Cache,
    wardrobe: Option<&Wardrobe>,
    source: &impl Source,
) -> Plan {
    let mut plan = Plan::new(mods);
    if settings.mods.wanted(OwnMod::VConfig, cluster_id) {
        let outcome = vconfig::prepare(game, &plan.mods, source, cache).await;
        plan.take("V Config", outcome);
    }
    // after V Config, which brings the Fabric API it needs too
    if settings.mods.wanted(OwnMod::Emotes, cluster_id) {
        let outcome = emotes::prepare(game, &plan.mods, cache, game_dir);
        plan.take("Emotecraft", outcome);
    }
    if settings.mods.wanted(OwnMod::Cosmetics, cluster_id)
        && let Some(wardrobe) = wardrobe
    {
        let outcome = cosmetics::prepare(game, &plan.mods, wardrobe, settings, Some(account), cache, game_dir);
        plan.take("BRTHRHD Cosmetics", outcome);
    }
    plan
}

/// What the player hasn't been told about this instance yet; the same again at every launch helps nobody
fn news<'a>(cache: &Cache, cluster_id: i64, notices: &'a [String]) -> Vec<&'a String> {
    let name = format!("told-{cluster_id}.json");
    let told: Vec<String> = cache.recall(&name).unwrap_or_default();
    if told != notices {
        cache.remember(&name, &notices);
    }
    notices.iter().filter(|notice| !told.contains(notice)).collect()
}

/// Works out what comes along, clears the way for it and adds it to the JVM's arguments
pub async fn add_to_launch(
    services: &LauncherServices,
    settings: &Settings,
    cluster: &Cluster,
    loader_version: Option<&str>,
    account: &str,
    game_dir: &Path,
    mods_in_cluster: bool,
) -> LauncherResult<Option<(Loader, Outcome)>> {
    let game = game_of(cluster, loader_version);
    // nothing of ours comes along to 1.8.9, but Poly+ is there
    if game.is_none() && cluster.mc_loader != GameLoader::Ornithe {
        return Ok(None);
    }
    let cluster_dir = cluster.dir()?;
    let folder = if mods_in_cluster {
        ModsFolder { root: &cluster_dir, manifest_name: manifest::MODS_MANIFEST_NAME, cluster_id: cluster.id }
    } else {
        ModsFolder { root: game_dir, manifest_name: manifest::MANIFEST_NAME, cluster_id: cluster.id }
    };
    let cache = Cache::new(paths::caches_dir()?.join("brthrhd").join("mods"));
    let mods = folder.mods(&cache).await;
    polyplus::prepare(&mods, game_dir);
    let Some(game) = game else {
        return Ok(None);
    };
    let wardrobe = Wardrobe::open();
    let source = Online(&services.requester);
    let plan = plan(game, cluster.id, mods, settings, account, game_dir, &cache, wardrobe.as_ref(), &source).await;
    let outcome = plan.outcome;
    folder.set_aside(&outcome.leave_out).await?;

    for line in &outcome.log {
        tracing::info!(cluster_id = cluster.id, "{line}");
    }
    for notice in news(&cache, cluster.id, &outcome.notices) {
        services.events.notify("A mod was changed for this launch").body(notice.clone()).send();
    }
    Ok(Some((game.loader, outcome)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swapped_mod_is_news_once() {
        let dir = polyio::testing::ScratchDir::new("brthrhd_news");
        let cache = Cache::new(dir.path().to_path_buf());
        let swapped: Vec<String> = ["A 2 can't be used", "B 3 can't be used"].map(str::to_owned).to_vec();
        assert_eq!(news(&cache, 1, &swapped[..1]), [&swapped[0]]);
        assert!(news(&cache, 1, &swapped[..1]).is_empty());
        assert_eq!(news(&cache, 1, &swapped), [&swapped[1]]);
        assert_eq!(news(&cache, 2, &swapped).len(), 2);
        // gone and back again
        assert!(news(&cache, 1, &[]).is_empty());
        assert_eq!(news(&cache, 1, &swapped).len(), 2);
    }
}
