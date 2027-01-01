//! The mods that "Optimise" and "Extras" offer, and what they'd change about Java.

use std::collections::BTreeSet;

use crate::jvm::is_collector_flag;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// OneClient's performance set, plus a few well known safe additions
    Optimise,
    /// Emotes and Polyfrost's open-source mods
    Extras,
}

/// The groups they're shown in
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Rendering,
    GameLogic,
    Memory,
    Network,
    Background,
    Emotes,
    Chat,
    Gameplay,
    World,
}

impl Group {
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Rendering => "rendering",
            Self::GameLogic => "logic",
            Self::Memory => "memory",
            Self::Network => "network",
            Self::Background => "background",
            Self::Emotes => "emotes",
            Self::Chat => "chat",
            Self::Gameplay => "gameplay",
            Self::World => "world",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    /// What it's called on Modrinth
    pub slug: &'static str,
    pub title: &'static str,
    pub group: Group,
    /// The ids it goes by in a game
    ids: &'static [&'static str],
    /// Mods that do the same, so it's not needed next to one of them. Their names, which are their ids but for the
    /// spelling.
    instead: &'static [&'static str],
    /// The loaders it's offered for, as Modrinth calls them
    loaders: &'static [&'static str],
    /// Ticked to begin with
    pub on: bool,
}

const ALL: &[&str] = &["fabric", "quilt", "forge", "neoforge"];
const FABRIC: &[&str] = &["fabric", "quilt"];
const NO_FORGE: &[&str] = &["fabric", "quilt", "neoforge"];
const NO_QUILT: &[&str] = &["fabric", "forge", "neoforge"];

const fn it(
    slug: &'static str,
    title: &'static str,
    group: Group,
    ids: &'static [&'static str],
    loaders: &'static [&'static str],
) -> Candidate {
    Candidate { slug, title, group, ids, instead: &[], loaders, on: true }
}

impl Candidate {
    const fn instead(mut self, of: &'static [&'static str]) -> Self {
        self.instead = of;
        self
    }

    const fn off(mut self) -> Self {
        self.on = false;
        self
    }

    /// Whether one of these mods is it
    #[must_use]
    pub fn is_among(&self, ids: &BTreeSet<String>) -> bool {
        self.ids.iter().any(|id| ids.contains(&plain_id(id)))
    }

    /// Which of these mods makes it needless
    #[must_use]
    pub fn covered_by(&self, ids: &BTreeSet<String>) -> Option<&'static str> {
        self.instead.iter().copied().find(|id| ids.contains(&plain_id(id)))
    }
}

const OPTIMISE: &[Candidate] = &[
    it("sodium", "Sodium", Group::Rendering, &["sodium"], NO_FORGE)
        .instead(&["Embeddium", "Rubidium", "OptiFine", "OptiFabric", "Magnesium"]),
    it("embeddium", "Embeddium", Group::Rendering, &["embeddium"], &["forge"])
        .instead(&["Rubidium", "OptiFine", "Sodium"]),
    it("entityculling", "Entity Culling", Group::Rendering, &["entityculling"], ALL),
    it("moreculling", "More Culling", Group::Rendering, &["moreculling"], NO_FORGE)
        .instead(&["Cull Fewer Leaves"]),
    it("immediatelyfast", "ImmediatelyFast", Group::Rendering, &["immediatelyfast"], ALL),
    it("asyncparticles", "Async Particles", Group::Rendering, &["asyncparticles"], NO_QUILT)
        .instead(&["Particle Core"]),
    it("ebe", "Enhanced Block Entities", Group::Rendering, &["enhancedblockentities"], FABRIC),
    it("exordium", "Exordium", Group::Rendering, &["exordium"], NO_QUILT),
    it("lithium", "Lithium", Group::GameLogic, &["lithium"], NO_FORGE).instead(&["Canary", "Radium", "Roadrunner"]),
    it("c2me-fabric", "C2ME", Group::GameLogic, &["c2me"], FABRIC),
    it("scalablelux", "ScalableLux", Group::GameLogic, &["scalablelux"], &["fabric", "neoforge"])
        .instead(&["Starlight", "Moonrise", "Phosphor"]),
    it("noisium", "Noisium", Group::GameLogic, &["noisium"], ALL),
    it("badoptimizations", "BadOptimizations", Group::GameLogic, &["badoptimizations"], ALL),
    it("clumps", "Clumps", Group::GameLogic, &["clumps"], NO_QUILT),
    it("ferrite-core", "FerriteCore", Group::Memory, &["ferritecore"], ALL),
    it("modernfix", "ModernFix", Group::Memory, &["modernfix"], ALL),
    it("krypton", "Krypton", Group::Network, &["krypton"], FABRIC),
    it("dynamic-fps", "Dynamic FPS", Group::Background, &["dynamic_fps", "dynamicfps"], ALL),
    it("fastquit", "FastQuit", Group::Background, &["fastquit"], FABRIC).off(),
];

// Emotecraft is GPL-3.0; Polyfrost's are GPL-3.0 or AGPL-3.0, and their settings live in OneConfig, which Modrinth lists
// as a dependency: where V Config covers the version it stands in for it
const EXTRAS: &[Candidate] = &[
    it("emotecraft", "Emotecraft", Group::Emotes, &["emotecraft"], ALL),
    it("chatting", "Chatting", Group::Chat, &["chatting"], FABRIC),
    it("vanillahud", "VanillaHUD", Group::Chat, &["vanillahud"], FABRIC),
    it("evergreenhud", "EvergreenHUD", Group::Chat, &["evergreenhud"], FABRIC),
    it("polynametag", "PolyNametag", Group::Chat, &["polynametag"], FABRIC),
    it("polysprint", "PolySprint", Group::Gameplay, &["polysprint"], FABRIC),
    it("crashpatch", "CrashPatch", Group::Gameplay, &["crashpatch"], FABRIC),
    it("polyweather", "PolyWeather", Group::World, &["polyweather"], FABRIC).off(),
    it("polytime", "PolyTime", Group::World, &["polytime"], FABRIC).off(),
    it("polyblur", "PolyBlur", Group::World, &["polyblur"], FABRIC).off(),
    it("overflowparticles", "OverflowParticles", Group::World, &["overflowparticles"], FABRIC).off(),
    it("redaction", "Redaction", Group::World, &["redaction"], FABRIC).off(),
];

/// What's offered for these loaders, in groups
#[must_use]
pub fn candidates(kind: Kind, loaders: &[&str]) -> Vec<Candidate> {
    let all = match kind {
        Kind::Optimise => OPTIMISE,
        Kind::Extras => EXTRAS,
    };
    all.iter().filter(|c| c.loaders.iter().any(|l| loaders.contains(l))).copied().collect()
}

/// Mods aren't of one mind about hyphens and underscores
#[must_use]
pub fn plain_id(id: &str) -> String {
    id.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How much memory suits this many mods, in MB, on a computer with this much
#[must_use]
pub fn recommended_memory(mods: usize, total_mb: u32) -> u32 {
    let wanted = match mods {
        0..40 => 4096,
        40..120 => 6144,
        _ => 8192,
    };
    match total_mb {
        0 => wanted,
        total => wanted.min((total / 2 / 512 * 512).max(2048)),
    }
}

/// Far too much makes each garbage collection longer, too little makes them constant
#[must_use]
pub fn memory_is_off(current_mb: u32, recommended_mb: u32) -> bool {
    current_mb < recommended_mb || current_mb > recommended_mb * 2
}

/// Our flags are skipped when the arguments already pick a garbage collector, so this drops the hand-written ones
#[must_use]
pub fn without_collector_flags(args: &str) -> String {
    args.split_whitespace().filter(|arg| !is_collector_flag(arg)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loader_gets_what_is_made_for_it() {
        let slugs = |loaders: &[&str]| candidates(Kind::Optimise, loaders).iter().map(|c| c.slug).collect::<Vec<_>>();
        let forge = slugs(&["forge"]);
        assert!(forge.contains(&"embeddium") && !forge.contains(&"sodium") && !forge.contains(&"krypton"));
        let fabric = slugs(&["fabric"]);
        assert!(fabric.contains(&"sodium") && !fabric.contains(&"embeddium"));
        assert!(slugs(&["quilt", "fabric"]).contains(&"clumps"), "a Fabric mod runs on Quilt too");
        assert!(slugs(&[]).is_empty());
        assert_eq!(candidates(Kind::Extras, &["neoforge"]).len(), 1);
        let on = candidates(Kind::Extras, &["fabric"]).iter().filter(|c| c.on).count();
        assert_eq!(on, 7);
    }

    #[test]
    fn the_same_mod_goes_by_different_spellings() {
        let have: BTreeSet<String> = ["Dynamic-FPS", "particle_core"].map(plain_id).into();
        let of = |slug| *OPTIMISE.iter().find(|c| c.slug == slug).unwrap();
        assert!(of("dynamic-fps").is_among(&have));
        assert_eq!(of("asyncparticles").covered_by(&have), Some("Particle Core"));
        assert_eq!(of("lithium").covered_by(&have), None);
    }

    #[test]
    fn memory_grows_with_the_mods_but_leaves_the_computer_half() {
        assert_eq!(recommended_memory(0, 32768), 4096);
        assert_eq!(recommended_memory(40, 32768), 6144);
        assert_eq!(recommended_memory(120, 32768), 8192);
        assert_eq!(recommended_memory(120, 11_800), 5632);
        assert_eq!(recommended_memory(120, 3000), 2048);
        assert_eq!(recommended_memory(10, 0), 4096);
        assert!(memory_is_off(2048, 4096) && memory_is_off(9000, 4096) && !memory_is_off(8192, 4096));
    }

    #[test]
    fn hand_written_collector_flags_go() {
        let args = "-Dfoo=1 -XX:+UseZGC -XX:+ZGenerational  -XX:MaxGCPauseMillis=20 -XX:G1NewSizePercent=30 \
                    -XX:ConcGCThreads=2 -Xss4M";
        assert_eq!(without_collector_flags(args), "-Dfoo=1 -Xss4M");
    }
}
