#![recursion_limit = "256"]

//! What happens to an instance when Brthrhd's own mods come along to its game

use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use brthrhd::jar::ModJar;
use brthrhd::launch::Outcome;
use brthrhd::settings::{OwnMod, Settings};
use oneclient_common::domain::{ContentType, GameLoader};
use oneclient_content::packages::PackageStore;
use oneclient_core::LauncherState;
use oneclient_core::clusters::{Cluster, CreateClusterOptions};
use oneclient_core::game::{materialize_content, own_mods};

const ACCOUNT: &str = "8667ba71b85a4004af54457a9734eed7";

fn jar(id: &str, version: &str, depends: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    write!(
        zip,
        r#"{{"schemaVersion":1,"id":"{id}","name":"{id}","version":"{version}","depends":{depends}}}"#
    )
    .unwrap();
    zip.finish().unwrap().into_inner()
}

/// What V Config needs, and OneConfig itself
fn bundle() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("fabric-api.jar", jar("fabric-api", "0.169.4+26.2", "{}")),
        (
            "fabric-language-kotlin.jar",
            jar("fabric-language-kotlin", "1.14.4+kotlin.2.5.0", "{}"),
        ),
        ("polycompose.jar", jar("polycompose", "3.3.0", "{}")),
        ("OneConfig.jar", jar("oneconfig", "1.13.0", "{}")),
        (
            "polysprint.jar",
            jar("polysprint", "1.3.9", r#"{"oneconfigv1":">=1.11.2"}"#),
        ),
    ]
}

async fn instance(state: &Arc<LauncherState>, name: &str, mc: &str, loader: GameLoader) -> Cluster {
    let global = state.settings.read().global_game_settings.clone();
    state
        .clusters
        .create(&global, CreateClusterOptions::new(name, mc, loader))
        .await
        .unwrap()
}

async fn install(state: &Arc<LauncherState>, cluster: &Cluster, from: &Path) {
    std::fs::create_dir_all(from).unwrap();
    for (name, data) in bundle() {
        let file = from.join(name);
        std::fs::write(&file, data).unwrap();
        PackageStore::import_local_file(
            &file,
            None,
            ContentType::Mod,
            cluster.id,
            &state.services.content(),
        )
        .await
        .unwrap();
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".jar"))
        .collect();
    names.sort();
    names
}

fn ids(outcome: &Outcome) -> Vec<String> {
    outcome
        .add
        .iter()
        .map(|path| ModJar::read(path).meta.id)
        .collect()
}

#[tokio::test]
async fn one_config_steps_aside_for_the_launch_only() {
    let state = oneclient_core::dev::ephemeral_state().await.unwrap();
    let scratch = polyio::testing::ScratchDir::new("own_mods");

    for (name, mods_in_cluster) in [("Own folder", true), ("Shared folder", false)] {
        let cluster = instance(&state, name, "26.2", GameLoader::Fabric).await;
        install(&state, &cluster, &scratch.path().join("downloads")).await;
        let game_dir = scratch.path().join(name);
        let mods_dir = if mods_in_cluster {
            cluster.dir().unwrap().join("mods")
        } else {
            game_dir.join("mods")
        };
        let place = || {
            materialize_content(
                &state.services,
                &state.bundles,
                &cluster,
                &game_dir,
                mods_in_cluster,
                false,
            )
        };
        let add = |settings: Settings| {
            let (state, cluster, game_dir) = (&state, &cluster, &game_dir);
            async move {
                own_mods::add_to_launch(
                    &state.services,
                    &settings,
                    cluster,
                    Some("0.20.1"),
                    ACCOUNT,
                    game_dir,
                    mods_in_cluster,
                )
                .await
                .unwrap()
                .unwrap()
                .1
            }
        };
        let everything: Vec<String> = {
            let mut all: Vec<String> = bundle().iter().map(|(n, _)| (*n).to_owned()).collect();
            all.sort();
            all
        };
        let without_one_config: Vec<String> = everything
            .iter()
            .filter(|n| *n != "OneConfig.jar")
            .cloned()
            .collect();

        // twice: the second launch starts from what the first one left
        for launch in 0..2 {
            place().await.unwrap();
            assert_eq!(names(&mods_dir), everything, "{name}, launch {launch}");
            let outcome = add(Settings::default()).await;
            assert_eq!(
                names(&mods_dir),
                without_one_config,
                "{name}, launch {launch}"
            );
            assert!(outcome.notices.is_empty(), "{outcome:?}");
            // Emotecraft wants more of Fabric API than this one has inside
            assert_eq!(
                ids(&outcome),
                ["oneconfig", "brthrhd_cosmetics"],
                "{outcome:?}"
            );
            assert!(game_dir.join("config/brthrhd-cosmetics.json").is_file());
        }

        // nothing was switched off, and nothing was installed
        let linked = PackageStore::list_linked_artifacts(cluster.id, &state.services.content())
            .await
            .unwrap();
        assert_eq!(linked.len(), everything.len());
        assert!(linked.iter().all(|link| link.enabled));

        // with ours switched off, the instance starts as OneClient would start it
        let mut off = Settings::default();
        for which in OwnMod::ALL {
            off.mods.set_in(which, cluster.id, false);
        }
        place().await.unwrap();
        assert_eq!(add(off).await, Outcome::default());
        assert_eq!(names(&mods_dir), everything);
    }
}

#[tokio::test]
async fn a_file_that_is_not_ours_is_left_alone() {
    let state = oneclient_core::dev::ephemeral_state().await.unwrap();
    let scratch = polyio::testing::ScratchDir::new("own_mods_fixed");
    let cluster = instance(&state, "By hand", "26.2", GameLoader::Fabric).await;
    let mods_dir = cluster.dir().unwrap().join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();
    // no manifest: as after an import that failed
    for (name, data) in bundle() {
        std::fs::write(mods_dir.join(name), data).unwrap();
    }
    let before = names(&mods_dir);
    let outcome = own_mods::add_to_launch(
        &state.services,
        &Settings::default(),
        &cluster,
        Some("0.20.1"),
        ACCOUNT,
        scratch.path(),
        true,
    )
    .await
    .unwrap()
    .unwrap()
    .1;
    assert_eq!(names(&mods_dir), before);
    assert_eq!(ids(&outcome), ["brthrhd_cosmetics"]);
    assert!(
        outcome.log.iter().any(|l| l.contains("OneConfig.jar is in its place")),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn only_for_loaders_that_can_load_them() {
    let state = oneclient_core::dev::ephemeral_state().await.unwrap();
    let scratch = polyio::testing::ScratchDir::new("own_mods_loaders");
    for loader in [
        GameLoader::Vanilla,
        GameLoader::Forge,
        GameLoader::NeoForge,
        GameLoader::Ornithe,
    ] {
        let cluster = instance(&state, &format!("{loader}"), "26.2", loader).await;
        let added = own_mods::add_to_launch(
            &state.services,
            &Settings::default(),
            &cluster,
            None,
            ACCOUNT,
            scratch.path(),
            true,
        )
        .await
        .unwrap();
        assert!(added.is_none(), "{loader}");
    }
    assert!(!scratch.path().join("config").exists());
}
