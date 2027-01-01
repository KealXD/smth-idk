//! Poly+, Polyfrost's own mod that comes with OneClient's bundles. It's what lets players meet OneClient's players in a game,
//! so it stays; only what it would show and send as OneClient is off until the player turns it on.

use crate::launch::Mod;
use serde_json::{Value, json};
use std::path::Path;

const POLYPLUS: &str = "polyplus";

/// Our folders look like OneClient's to it, and OneClient's players have agreed to Polyfrost's terms in the launcher.
/// Nobody did in this one, so the mod has to ask them itself, like it does in every other launcher.
pub const NOT_ONECLIENT: &str = "-Dpolyplus.launcher=standalone";

/// What it starts out with. Everything that isn't here keeps the mod's own default.
#[must_use]
fn first_settings() -> Value {
    json!({
        // the loading screen with OneClient's logo
        "brandedStartup": false,
        "oneClientWindowTitle": false,
        // frame rates, hardware and the list of mods, for Polyfrost
        "performanceTelemetry": false,
    })
}

/// Leaves the mod its first settings, if it's there and hasn't any: what the player chose is never touched
pub fn prepare(mods: &[Mod], game_dir: &Path) {
    let dir = game_dir.join("config");
    let config = dir.join("polyplus.json");
    if config.exists() || !mods.iter().any(|m| m.jar.goes_by(POLYPLUS)) {
        return;
    }
    let written =
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&config, format!("{:#}\n", first_settings())));
    if let Err(err) = written {
        tracing::warn!(error = %err, "couldn't write Poly+'s first settings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jar::ModJar;

    fn a_mod(id: &str) -> Mod {
        let mut jar = ModJar::default();
        jar.own.insert(id.into(), "2.8.1".into());
        Mod { key: id.into(), file_name: format!("{id}.jar"), jar, path: format!("{id}.jar").into(), fixed: false }
    }

    #[test]
    fn only_a_new_game_folder_with_the_mod_gets_them() {
        let dir = std::env::temp_dir().join(format!("brthrhd_polyplus_{}", uuid::Uuid::new_v4()));
        let config = dir.join("config").join("polyplus.json");

        prepare(&[a_mod("sodium")], &dir);
        assert!(!config.exists());

        prepare(&[a_mod("sodium"), a_mod(POLYPLUS)], &dir);
        let read = |path: &Path| serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(read(&config)["brandedStartup"], false);

        std::fs::write(&config, r#"{"brandedStartup":true}"#).unwrap();
        prepare(&[a_mod(POLYPLUS)], &dir);
        assert_eq!(read(&config)["brandedStartup"], true);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
