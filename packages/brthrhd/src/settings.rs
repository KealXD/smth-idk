//! What can be set about our additions. Kept inside OneClient's own settings file as `brthrhd`.

use crate::cosmetics::Selection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub const PARTY_SERVER: &str = "https://brthrhd-party.brthrhd-party-server.workers.dev";

macro_rules! choices {
    ($(#[$meta:meta])* $name:ident { $($(#[$inner:meta])* $variant:ident = $key:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        #[serde(from = "String", into = "&'static str")]
        pub enum $name { $($(#[$inner])* $variant),+ }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// What it's called in the settings file and in language keys
            #[must_use]
            pub const fn key(self) -> &'static str {
                match self { $(Self::$variant => $key),+ }
            }
        }

        impl From<String> for $name {
            /// Something a newer version wrote is the usual, not a settings file that can't be read
            fn from(key: String) -> Self {
                Self::ALL.iter().copied().find(|v| v.key() == key).unwrap_or_default()
            }
        }

        impl From<$name> for &'static str {
            fn from(value: $name) -> Self {
                value.key()
            }
        }
    };
}

choices!(
    /// The whole launcher in another finish
    Look { #[default] Standard = "standard", Tungsten = "tungsten", Platinum = "platinum" }
);
choices!(
    /// How the lobby sends your party into the game
    LaunchStyle {
        #[default] Jet = "jet", Cannon = "cannon", Elevator = "elevator", Strike = "strike", Random = "random", Off = "off",
    }
);
choices!(
    /// The garbage collector the performance flags go for
    GcMode { #[default] Auto = "auto", Zgc = "zgc", G1 = "g1" }
);
choices!(
    /// Who can join a world you play in
    WorldAccess { #[default] Friends = "friends", Party = "party", Nobody = "nobody" }
);
choices!(
    /// What happens when the party leader starts a game
    FollowLeader { #[default] Ask = "ask", Auto = "auto", Ignore = "ignore" }
);
choices!(
    /// The afterimages while sprinting
    SmearStyle { #[default] Classic = "classic", Surge = "surge" }
);

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub look: Look,
    pub splash: Splash,
    pub launch_style: LaunchStyle,
    pub performance: Performance,
    pub mods: Mods,
    pub cosmetics: Cosmetics,
    pub party: Party,
    pub home: Home,
    pub alternate: Alternate,
    pub updates: Updates,
    /// The player knows that the game draws on the CPU and doesn't want to hear about it
    pub ignore_software_gl: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Splash {
    pub enabled: bool,
}

impl Default for Splash {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Performance {
    pub optimized_flags: bool,
    pub gc: GcMode,
    /// Claim the heap up front
    pub pre_touch: bool,
    /// Run the game above normal priority
    pub game_priority: bool,
}

impl Default for Performance {
    fn default() -> Self {
        Self { optimized_flags: true, gc: GcMode::Auto, pre_touch: true, game_priority: true }
    }
}

/// The mods that come along to every game they have a version for
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnMod {
    VConfig,
    Emotes,
    Cosmetics,
}

impl OwnMod {
    pub const ALL: [Self; 3] = [Self::VConfig, Self::Emotes, Self::Cosmetics];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mods {
    pub v_config: bool,
    pub emotes: bool,
    pub cosmetics: bool,
    /// By instance: what stays out of that one
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub off_in: BTreeMap<i64, BTreeSet<OwnMod>>,
}

impl Default for Mods {
    fn default() -> Self {
        Self { v_config: true, emotes: true, cosmetics: true, off_in: BTreeMap::new() }
    }
}

impl Mods {
    #[must_use]
    pub fn everywhere(&self, which: OwnMod) -> bool {
        match which {
            OwnMod::VConfig => self.v_config,
            OwnMod::Emotes => self.emotes,
            OwnMod::Cosmetics => self.cosmetics,
        }
    }

    #[must_use]
    pub fn wanted(&self, which: OwnMod, instance: i64) -> bool {
        self.everywhere(which) && !self.off_in.get(&instance).is_some_and(|off| off.contains(&which))
    }

    pub fn set_everywhere(&mut self, which: OwnMod, on: bool) {
        match which {
            OwnMod::VConfig => self.v_config = on,
            OwnMod::Emotes => self.emotes = on,
            OwnMod::Cosmetics => self.cosmetics = on,
        }
    }

    pub fn set_in(&mut self, which: OwnMod, instance: i64, on: bool) {
        if on {
            if let Some(off) = self.off_in.get_mut(&instance) {
                off.remove(&which);
            }
            self.off_in.retain(|_, off| !off.is_empty());
        } else {
            self.off_in.entry(instance).or_default().insert(which);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cosmetics {
    pub worn: Selection,
    pub show_others: bool,
    pub show_badges: bool,
    /// Sandevistan afterimages while sprinting in game
    pub sprint_smear: bool,
    pub smear_style: SmearStyle,
    /// Only when sprinting with Speed II or so
    pub smear_fast_only: bool,
    /// Quickhacks, from the netrunner implant
    pub hack: Quickhack,
    /// By account, as the party server last told, for games started without it: the badge, and after a space the
    /// colours of the name
    pub badge_of_accounts: BTreeMap<String, String>,
}

impl Default for Cosmetics {
    fn default() -> Self {
        Self {
            worn: Selection::default(),
            show_others: true,
            show_badges: true,
            sprint_smear: true,
            smear_style: SmearStyle::Classic,
            smear_fast_only: false,
            hack: Quickhack::default(),
            badge_of_accounts: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quickhack {
    /// By Minecraft's name for it
    pub key: String,
    /// How long yours black out a screen
    pub seconds: u32,
    /// Whether others' black out yours
    pub allow: bool,
    /// Whether yours show on your HUD what became of them
    pub readout: bool,
    /// Whether you hear it when yours hit
    pub sound: bool,
}

impl Quickhack {
    /// How long one can be set to last
    pub const SECONDS: [u32; 6] = [1, 2, 3, 5, 8, 10];
}

impl Default for Quickhack {
    fn default() -> Self {
        Self { key: "key.keyboard.h".into(), seconds: 3, allow: true, readout: true, sound: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Party {
    /// Someone's own server; ours when there is none
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    pub auto_connect: bool,
    pub share_server: bool,
    pub world_access: WorldAccess,
    /// Let friends connect straight to this computer, which is faster and shows them its address
    pub direct_worlds: bool,
    pub follow_leader: FollowLeader,
    pub toasts: bool,
    /// A desktop notification for friends' messages while the launcher isn't in front
    pub message_desktop: bool,
    /// A toast in the game, from the BRTHRHD Cosmetics mod
    pub message_in_game: bool,
}

impl Default for Party {
    fn default() -> Self {
        Self {
            server: None,
            auto_connect: true,
            share_server: true,
            world_access: WorldAccess::Friends,
            direct_worlds: false,
            follow_leader: FollowLeader::Ask,
            toasts: true,
            message_desktop: true,
            message_in_game: true,
        }
    }
}

impl Party {
    /// The server to use, without a slash at the end
    #[must_use]
    pub fn server_url(&self) -> &str {
        self.server
            .as_deref()
            .map(|s| s.trim().trim_end_matches('/'))
            .filter(|s| !s.is_empty())
            .unwrap_or(PARTY_SERVER)
    }
}

/// The lobby on the home page
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub lobby: bool,
    pub player_model: bool,
    pub animate_model: bool,
    pub party_in_scene: bool,
    pub quick_play: bool,
    pub greeting: bool,
    /// Instead of "Launch"
    pub launch_text: String,
    pub featured_servers: Vec<Server>,
    pub recent_servers: Vec<Server>,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            lobby: true,
            player_model: true,
            animate_model: true,
            party_in_scene: true,
            quick_play: true,
            greeting: true,
            launch_text: String::new(),
            featured_servers: Vec::new(),
            recent_servers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Server {
    pub name: String,
    pub address: String,
}

/// The BRTHRHD Client this one grew out of
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Alternate {
    /// Open it in place of this one
    pub use_it: bool,
    /// Where it is, when the player has their own copy
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    pub mode: UpdateMode,
    /// The version that the player doesn't want to be asked about again
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skipped: String,
}

/// What happens when there is a newer version of the launcher
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMode {
    /// Put it in place without asking
    Install,
    Off,
    #[default]
    #[serde(other)]
    Ask,
}

impl UpdateMode {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Install, Self::Off];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_without_us_gives_the_defaults() {
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap(), Settings::default());
        let written = serde_json::to_string(&Settings::default()).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&written).unwrap(), Settings::default());
    }

    #[test]
    fn a_choice_from_a_newer_version_is_the_usual() {
        let s: Settings = serde_json::from_str(r#"{"look":"copper","launch_style":"cannon"}"#).unwrap();
        assert_eq!((s.look, s.launch_style), (Look::Standard, LaunchStyle::Cannon));
    }

    #[test]
    fn mods_by_instance() {
        let mut mods = Mods::default();
        mods.set_in(OwnMod::Emotes, 7, false);
        assert!(!mods.wanted(OwnMod::Emotes, 7) && mods.wanted(OwnMod::Emotes, 8) && mods.wanted(OwnMod::VConfig, 7));
        let json = serde_json::to_string(&mods).unwrap();
        assert_eq!(serde_json::from_str::<Mods>(&json).unwrap(), mods);
        mods.set_in(OwnMod::Emotes, 7, true);
        assert_eq!(mods, Mods::default());
        mods.set_everywhere(OwnMod::VConfig, false);
        assert!(!mods.wanted(OwnMod::VConfig, 8));
    }

    #[test]
    fn party_server() {
        let mut party = Party::default();
        assert_eq!(party.server_url(), PARTY_SERVER);
        party.server = Some(" https://party.example/ ".into());
        assert_eq!(party.server_url(), "https://party.example");
        party.server = Some(" ".into());
        assert_eq!(party.server_url(), PARTY_SERVER);
    }
}
