//! The files that come with the launcher: V Config and its libraries, Emotecraft, the cosmetics mod with its models and
//! pictures, and our own artwork.

mod files {
    include!(concat!(env!("OUT_DIR"), "/bundled.rs"));
}

/// The contents of a bundled file, by the name `build.rs` gives it ("vconfig/vconfig.json")
#[must_use]
pub fn get(name: &str) -> Option<&'static [u8]> {
    files::FILES
        .binary_search_by(|(have, _)| (*have).cmp(name))
        .ok()
        .map(|i| files::FILES[i].1)
}

/// Names of the bundled files that start with this
pub fn names(prefix: &str) -> impl Iterator<Item = &'static str> {
    files::FILES
        .iter()
        .map(|(name, _)| *name)
        .filter(move |name| name.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    #[test]
    fn everything_that_ships_is_there() {
        assert!(super::get("vconfig/vconfig.json").is_some());
        assert!(super::get("emotes/emotes.json").is_some());
        assert!(super::get("cosmetics/wearables.json").is_some());
        assert!(super::get("cosmetics/loadout.json").is_some());
        assert!(super::get("cosmetics/mods/brthrhd-cosmetics-mc26.jar").is_some());
        assert!(super::get("cosmetics/mods/brthrhd-cosmetics-mc1.21.11.jar").is_some());
        assert!(super::get("art/emblem-normal.png").is_some());
        assert!(super::get("nope").is_none());
        assert!(super::names("vconfig/libs/").count() > 40);
    }
}
