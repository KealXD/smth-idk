//! What players wear: the catalogue, capes they made themselves, and handing it all to the BRTHRHD Cosmetics mod.

use crate::game_keys;
use crate::launch::{Cache, Game, Loader, Mod, Outcome};
use crate::settings::{self, Settings, SmearStyle};
use crate::version::{range_text, satisfies};
use image::{ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Drawn and imported capes go from 64x32 up to 4096x2048 ("4K")
pub const MAX_CAPE_WIDTH: u32 = 4096;
pub const MIN_CAPE_WIDTH: u32 = 64;
pub const MAX_CAPE_BYTES: usize = 12 * 1024 * 1024;

const CONFIG: &str = "brthrhd-cosmetics.json";
const FROM_GAME: &str = "brthrhd-cosmetics-ingame.json";
const STATUS: &str = "brthrhd-cosmetics-status.json";
const MESSAGES: &str = "brthrhd-messages.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Cape,
    Head,
    Back,
    Arms,
    Legs,
    Neural,
}

impl Slot {
    /// In display order
    pub const ALL: [Self; 6] = [Self::Cape, Self::Head, Self::Back, Self::Arms, Self::Legs, Self::Neural];

    /// What it's called in everything that's written down: the mod's config, the server, loadout.json
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Cape => "cape",
            Self::Head => "head",
            Self::Back => "back",
            Self::Arms => "arms",
            Self::Legs => "legs",
            Self::Neural => "neural",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub slot: Slot,
    pub id: String,
    pub name: String,
}

/// What someone has on: an item's id by slot, empty for nothing
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Selection {
    pub cape: String,
    pub head: String,
    pub back: String,
    pub arms: String,
    pub legs: String,
    /// An implant under the skin: nobody sees it, or gets told about it
    pub neural: String,
}

impl std::ops::Index<Slot> for Selection {
    type Output = String;
    fn index(&self, slot: Slot) -> &String {
        match slot {
            Slot::Cape => &self.cape,
            Slot::Head => &self.head,
            Slot::Back => &self.back,
            Slot::Arms => &self.arms,
            Slot::Legs => &self.legs,
            Slot::Neural => &self.neural,
        }
    }
}

impl std::ops::IndexMut<Slot> for Selection {
    fn index_mut(&mut self, slot: Slot) -> &mut String {
        match slot {
            Slot::Cape => &mut self.cape,
            Slot::Head => &mut self.head,
            Slot::Back => &mut self.back,
            Slot::Arms => &mut self.arms,
            Slot::Legs => &mut self.legs,
            Slot::Neural => &mut self.neural,
        }
    }
}

impl Selection {
    /// Nothing that can be seen
    #[must_use]
    pub fn is_empty(&self) -> bool {
        Slot::ALL.iter().all(|slot| *slot == Slot::Neural || self[*slot].is_empty())
    }
}

/// The wearables spec, which the mod has too
pub static SPEC: LazyLock<Value> = LazyLock::new(|| {
    let json = crate::bundled::get("cosmetics/wearables.json").expect("bundled by build.rs");
    serde_json::from_slice(json).expect("checked by a test")
});

/// Everything there is, in display order
pub static CATALOGUE: LazyLock<Vec<Item>> = LazyLock::new(|| {
    let mut out = Vec::new();
    for slot in Slot::ALL {
        let group = if slot == Slot::Cape { "capes" } else { slot.key() };
        let ids = SPEC["order"][group].as_array().map_or(&[][..], Vec::as_slice);
        for id in ids.iter().filter_map(Value::as_str) {
            let entry = &SPEC[group][id];
            let name = if slot == Slot::Cape { entry } else { &entry["name"] };
            out.push(Item { slot, id: id.to_owned(), name: name.as_str().unwrap_or(id).to_owned() });
        }
    }
    out
});

pub fn items(slot: Slot) -> impl Iterator<Item = &'static Item> {
    CATALOGUE.iter().filter(move |item| item.slot == slot)
}

#[must_use]
pub fn item(slot: Slot, id: &str) -> Option<&'static Item> {
    items(slot).find(|item| item.id == id)
}

/// A cape someone made: "c_" and the start of the PNG's SHA-256
#[must_use]
pub fn is_custom_cape(id: &str) -> bool {
    id.strip_prefix("c_")
        .is_some_and(|hash| hash.len() == 24 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// Does a texture of this size fit a cape?
#[must_use]
pub fn cape_size_ok(width: u32, height: u32) -> bool {
    width == height * 2 && (MIN_CAPE_WIDTH..=MAX_CAPE_WIDTH).contains(&width)
}

pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = polyio::temp_sibling(path);
    let written = std::fs::write(&part, data).and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// The launcher's folder for it all
#[derive(Debug, Clone)]
pub struct Wardrobe {
    dir: PathBuf,
}

impl Wardrobe {
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self { dir: data_dir.join("cosmetics") }
    }

    /// The one in the launcher's data folder
    pub fn open() -> Option<Self> {
        oneclient_common::paths::data_dir().ok().map(|dir| Self::new(&dir))
    }

    /// The player's own capes, newest first
    #[must_use]
    pub fn custom_capes(&self) -> Vec<String> {
        let mut found: Vec<_> = std::fs::read_dir(self.dir.join("capes"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let id = name.strip_suffix(".png").filter(|id| is_custom_cape(id))?.to_owned();
                Some((entry.metadata().and_then(|m| m.modified()).ok(), id))
            })
            .collect();
        found.sort_by(|a, b| b.cmp(a));
        found.into_iter().map(|(_, id)| id).collect()
    }

    #[must_use]
    pub fn custom_cape_file(&self, id: &str) -> Option<PathBuf> {
        is_custom_cape(id).then(|| self.dir.join("capes").join(format!("{id}.png")))
    }

    fn remote_cape_file(&self, id: &str) -> PathBuf {
        self.dir.join("others").join(format!("{id}.png"))
    }

    /// Saves the image as a cape and gives back its id
    pub fn save_cape(&self, image: &RgbaImage) -> Result<String, String> {
        if !cape_size_ok(image.width(), image.height()) {
            return Err(format!(
                "A cape has to be twice as wide as it's high, from {MIN_CAPE_WIDTH} to {MAX_CAPE_WIDTH} wide."
            ));
        }
        let mut png = Vec::new();
        image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|err| err.to_string())?;
        if png.len() > MAX_CAPE_BYTES {
            return Err("This cape is over 12 MB as a PNG. Try a smaller size.".into());
        }
        let id = format!("c_{}", &polyio::to_hex(&Sha256::digest(&png))[..24]);
        let file = self.custom_cape_file(&id).ok_or("couldn't name the cape")?;
        write_atomic(&file, &png).map_err(|err| format!("Couldn't write {}: {err}", file.display()))?;
        Ok(id)
    }

    pub fn delete_cape(&self, id: &str) {
        if let Some(file) = self.custom_cape_file(id) {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Keeps another player's cape, as the server sent it, so the lobby can show it
    pub fn save_remote_cape(&self, id: &str, png: &[u8]) -> bool {
        if !is_custom_cape(id) || png.len() > MAX_CAPE_BYTES || !png.starts_with(b"\x89PNG") {
            return false;
        }
        let size = image::ImageReader::with_format(Cursor::new(png), ImageFormat::Png).into_dimensions();
        if !size.is_ok_and(|(w, h)| cape_size_ok(w, h)) || image::load_from_memory_with_format(png, ImageFormat::Png).is_err() {
            return false;
        }
        write_atomic(&self.remote_cape_file(id), png).is_ok()
    }

    /// A cape's PNG: from the catalogue, the player's own, or another player's that was kept
    #[must_use]
    pub fn cape_png(&self, id: &str) -> Option<Vec<u8>> {
        if !is_custom_cape(id) {
            return crate::bundled::get(&format!("cosmetics/textures/cape/{id}.png")).map(<[u8]>::to_vec);
        }
        std::fs::read(self.custom_cape_file(id)?)
            .or_else(|_| std::fs::read(self.remote_cape_file(id)))
            .ok()
    }

    /// Only what there is counts: an item that was taken away again drops out
    #[must_use]
    pub fn checked(&self, worn: &Selection) -> Selection {
        let mut out = Selection::default();
        for slot in Slot::ALL {
            let id = &worn[slot];
            let known = if slot == Slot::Cape && is_custom_cape(id) {
                self.custom_cape_file(id).is_some_and(|file| file.exists())
            } else {
                item(slot, id).is_some()
            };
            if known {
                out[slot].clone_from(id);
            }
        }
        out
    }

    fn ticket_file(&self) -> PathBuf {
        self.dir.join("game-ticket")
    }

    /// What lets running games send and receive quickhacks: a ticket from the party server, in a file of its own next to
    /// the launcher's data so it never ends up in an exported instance. `None` takes it away.
    pub fn set_game_ticket(&self, ticket: Option<&str>) {
        let file = self.ticket_file();
        let Some(ticket) = ticket.filter(|t| !t.is_empty()) else {
            let _ = std::fs::remove_file(file);
            return;
        };
        let result = std::fs::create_dir_all(&self.dir).and_then(|()| {
            let part = polyio::temp_sibling(&file);
            std::fs::write(&part, "")?;
            if let Err(err) = polyio::set_owner_only(&part) {
                tracing::debug!(error = %err, "couldn't restrict the game ticket");
            }
            std::fs::write(&part, ticket)?;
            std::fs::rename(&part, &file)
        });
        if let Err(err) = result {
            tracing::warn!(error = %err, "couldn't keep the game ticket");
        }
    }

    /// What the mod gets to read
    #[must_use]
    pub fn game_config(&self, settings: &Settings, account: Option<&str>) -> Value {
        let c = &settings.cosmetics;
        let worn = self.checked(&c.worn);
        let (badge, nametag) = c.name_parts(account);
        let mut config = json!({
            "enabled": true,
            "show_others": c.show_others,
            "show_badges": c.show_badges,
            "badge": badge,
            "nametag": nametag,
            "sprint_smear": c.sprint_smear,
            "smear_style": c.smear_style,
            "smear_fast_only": c.smear_fast_only,
            "server": settings.party.server_url(),
            "self": worn,
            "quickhack": c.hack,
            "ticket_file": self.ticket_file(),
        });
        if let Some(file) = self.custom_cape_file(&worn.cape) {
            config["self_cape_file"] = json!(file);
        }
        // the player's own capes, named as in the launcher, so they can be picked in game too
        config["custom_capes"] = self
            .custom_capes()
            .iter()
            .enumerate()
            .map(|(i, id)| json!({"id": id, "name": format!("Your cape {}", i + 1), "file": self.custom_cape_file(id)}))
            .collect();
        config
    }

    /// Writes it for a game. The mod reads it at start-up and again whenever it changes.
    pub fn write_config(&self, game_dir: &Path, settings: &Settings, account: Option<&str>) {
        let config = format!("{:#}", self.game_config(settings, account));
        if let Err(err) = write_atomic(&game_dir.join("config").join(CONFIG), config.as_bytes()) {
            tracing::warn!(error = %err, "couldn't write the cosmetics config");
        }
    }

    /// Picks up what the player changed in game, on the V Config page. True when it's something new.
    pub fn collect_from_game(&self, game_dir: &Path, settings: &mut Settings) -> bool {
        let path = game_dir.join("config").join(FROM_GAME);
        let Ok(data) = std::fs::read(&path) else {
            return false;
        };
        let _ = std::fs::remove_file(&path);
        let Ok(Value::Object(from)) = serde_json::from_slice(&data) else {
            return false;
        };
        let before = settings.clone();
        self.apply_from_game(&from, &mut settings.cosmetics);
        *settings != before
    }

    fn apply_from_game(&self, from: &Map<String, Value>, c: &mut settings::Cosmetics) {
        if let Some(Value::Object(worn)) = from.get("self") {
            for slot in Slot::ALL {
                let Some(id) = worn.get(slot.key()).and_then(Value::as_str) else {
                    continue;
                };
                let own = || slot == Slot::Cape && self.custom_cape_file(id).is_some_and(|file| file.exists());
                if id.is_empty() || item(slot, id).is_some() || own() {
                    id.clone_into(&mut c.worn[slot]);
                }
            }
        }
        let set = |from: &Map<String, Value>, key: &str, to: &mut bool| {
            if let Some(on) = from.get(key).and_then(Value::as_bool) {
                *to = on;
            }
        };
        set(from, "show_others", &mut c.show_others);
        set(from, "sprint_smear", &mut c.sprint_smear);
        set(from, "smear_fast_only", &mut c.smear_fast_only);
        let style = from.get("smear_style").and_then(Value::as_str);
        if let Some(style) = SmearStyle::ALL.iter().find(|s| Some(s.key()) == style) {
            c.smear_style = *style;
        }
        let Some(Value::Object(hack)) = from.get("quickhack") else {
            return;
        };
        if let Some(key) = hack.get("key").and_then(Value::as_str).filter(|key| game_keys::is_valid(key)) {
            key.clone_into(&mut c.hack.key);
        }
        let seconds = hack.get("seconds").and_then(Value::as_u64).and_then(|s| u32::try_from(s).ok());
        if let Some(seconds) = seconds.filter(|s| (1..=10).contains(s)) {
            c.hack.seconds = seconds;
        }
        set(hack, "sound", &mut c.hack.sound);
        set(hack, "readout", &mut c.hack.readout);
        set(hack, "allow", &mut c.hack.allow);
    }
}

impl settings::Cosmetics {
    fn account_key(uuid: &str) -> String {
        uuid.replace('-', "").to_lowercase()
    }

    /// The badge an account has next to its name in game ("star", "v", "v_stars") and the colours of the name
    #[must_use]
    pub fn name_parts(&self, account: Option<&str>) -> (&str, &str) {
        let kept = account.and_then(|uuid| self.badge_of_accounts.get(&Self::account_key(uuid)));
        kept.map_or(("", ""), |both| both.split_once(' ').unwrap_or((both, "")))
    }

    /// True when that's something new
    pub fn set_name_parts(&mut self, account: &str, badge: &str, nametag: &str) -> bool {
        let key = Self::account_key(account);
        let kept = match (badge, nametag) {
            ("", _) => String::new(),
            (badge, "") => badge.to_owned(),
            (badge, nametag) => format!("{badge} {nametag}"),
        };
        if key.is_empty() || self.badge_of_accounts.get(&key).map_or("", String::as_str) == kept {
            return false;
        }
        if kept.is_empty() {
            self.badge_of_accounts.remove(&key);
        } else {
            self.badge_of_accounts.insert(key, kept);
        }
        true
    }
}

/// How long a quickhack can black out a screen
pub const HACK_SECONDS: [u32; 6] = [1, 2, 3, 5, 8, 10];

static LOADOUT: LazyLock<Value> = LazyLock::new(|| {
    let json = crate::bundled::get("cosmetics/loadout.json").expect("bundled by build.rs");
    serde_json::from_slice(json).expect("a file of ours")
});

/// The words about something to wear, shared with the screen in the game
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Words {
    #[serde(rename = "type")]
    pub kind: String,
    pub about: String,
    pub traits: Vec<String>,
}

#[must_use]
pub fn words(slot: Slot, id: &str) -> Words {
    let words = &LOADOUT["items"][slot.key()][id];
    Words::deserialize(words).unwrap_or_default()
}

/// What a place on the body is called, and a line about it
#[must_use]
pub fn place_words(slot: Slot) -> (&'static str, &'static str) {
    let about = &LOADOUT["slots"][slot.key()];
    let text = |key: &str| about[key].as_str().unwrap_or_default();
    (text("name"), text("caption"))
}

/// The picture of something to wear, as a PNG
#[must_use]
pub fn icon(slot: Slot, id: &str) -> Option<&'static [u8]> {
    crate::bundled::get(&format!("cosmetics/textures/loadout/{}/{id}.png", slot.key()))
}

/// What `mod_for` knows, to be read by people
pub const SUPPORTED_VERSIONS: &str = "Minecraft 1.21.11 and 26.1\u{2013}26.4 with Fabric or Quilt";

/// Is the mod in this game, going by the config we gave it?
#[must_use]
pub fn in_game(game_dir: &Path) -> bool {
    game_dir.join("config").join(CONFIG).is_file()
}

/// What the mod said about the last game here
#[must_use]
pub fn last_game_status(game_dir: &Path) -> Option<Map<String, Value>> {
    let data = std::fs::read(game_dir.join("config").join(STATUS)).ok()?;
    serde_json::from_slice(&data).ok()
}

/// Hands a friend's message to a running game, where the mod shows it as a toast
pub fn deliver_message(game_dir: &Path, id: i64, from: &str, text: &str) -> bool {
    let path = game_dir.join("config").join(MESSAGES);
    let mut messages: Vec<Value> = std::fs::read(&path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
        .and_then(|mut all| serde_json::from_value(all["messages"].take()).ok())
        .unwrap_or_default();
    let text: String = text.chars().take(500).collect();
    messages.push(json!({"id": id, "from": from, "text": text, "at": chrono::Utc::now().timestamp_millis()}));
    let old = messages.len().saturating_sub(20);
    messages.drain(..old);
    write_atomic(&path, json!({ "messages": messages }).to_string().as_bytes()).is_ok()
}

/// The mod for this Minecraft version, by its name in the bundle
#[must_use]
pub fn mod_for(mc_version: &str) -> Option<&'static str> {
    let parts: Vec<u32> = mc_version.split('.').map_while(|part| part.parse().ok()).collect();
    match parts.as_slice() {
        [1, 21, 11, ..] => Some("cosmetics/mods/brthrhd-cosmetics-mc1.21.11.jar"),
        [26, 1..=4, ..] => Some("cosmetics/mods/brthrhd-cosmetics-mc26.jar"),
        _ => None,
    }
}

/// Works out how the mod can come along, and writes its config
pub fn prepare(game: Game<'_>, mods: &[Mod], wardrobe: &Wardrobe, settings: &Settings, account: Option<&str>, cache: &Cache, game_dir: &Path) -> Outcome {
    let mc = game.mc_version;
    let Some(which) = mod_for(mc) else {
        return Outcome::only_say(format!(
            "BRTHRHD Cosmetics: not available for Minecraft {mc} yet ({SUPPORTED_VERSIONS})."
        ));
    };
    let jar = match cache.bundled(which) {
        Ok(jar) => jar,
        Err(why) => return Outcome::only_say(format!("BRTHRHD Cosmetics was left out: {why}.")),
    };
    let meta = crate::jar::ModJar::read(&jar).meta;
    let needs = meta.depends.get("fabricloader").filter(|_| game.loader == Loader::Fabric && !game.loader_version.is_empty());
    if let Some(range) = needs.filter(|range| !satisfies(game.loader_version, range)) {
        return Outcome::only_say(format!(
            "BRTHRHD Cosmetics was left out: it needs Fabric Loader {} and this instance has {}.",
            range_text(range),
            game.loader_version
        ));
    }
    // the old launcher's copy, in an instance that was brought over
    let own = mods.iter().filter(|m| m.jar.goes_by("brthrhd_cosmetics")).map(|m| m.key.clone()).collect();
    wardrobe.write_config(game_dir, settings, account);
    let worn = wardrobe.checked(&settings.cosmetics.worn);
    let mut names: Vec<&str> = Slot::ALL
        .iter()
        .filter_map(|slot| item(*slot, &worn[*slot]).map(|item| item.name.as_str()))
        .collect();
    if is_custom_cape(&worn.cape) {
        names.insert(0, "your own cape");
    }
    let names = if names.is_empty() { "nothing".to_owned() } else { names.join(", ") };
    Outcome {
        add: vec![jar],
        leave_out: own,
        log: vec![format!("BRTHRHD Cosmetics comes along. Wearing: {names}")],
        notices: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyio::testing::ScratchDir;

    fn cape(width: u32, shade: u8) -> RgbaImage {
        RgbaImage::from_pixel(width, width / 2, image::Rgba([shade, 20, 30, 255]))
    }

    #[test]
    fn everything_has_words_and_a_picture() {
        for item in CATALOGUE.iter() {
            let words = words(item.slot, &item.id);
            assert!(!words.kind.is_empty() && !words.about.is_empty(), "{}", item.id);
            assert!(icon(item.slot, &item.id).is_some_and(|png| png.starts_with(b"\x89PNG")), "{}", item.id);
        }
        for slot in Slot::ALL {
            let (name, caption) = place_words(slot);
            assert!(!name.is_empty() && !caption.is_empty());
        }
    }

    #[test]
    fn catalogue() {
        let count = |slot| items(slot).count();
        assert_eq!(Slot::ALL.map(count), [8, 19, 13, 4, 4, 1]);
        for item in CATALOGUE.iter() {
            assert!(!item.name.is_empty() && !is_custom_cape(&item.id));
        }
        let wardrobe = Wardrobe::new(Path::new("/nowhere"));
        for cape in items(Slot::Cape) {
            assert!(wardrobe.cape_png(&cape.id).is_some(), "{}", cape.id);
        }
    }

    #[test]
    fn a_mod_for_each_version() {
        for (mc, jar) in [
            ("1.21.11", Some("1.21.11")),
            ("26.1", Some("26")),
            ("26.4.1", Some("26")),
            ("1.21.1", None),
            ("26.5", None),
            ("1.8.9", None),
            ("", None),
        ] {
            assert_eq!(mod_for(mc), jar.map(|v| format!("cosmetics/mods/brthrhd-cosmetics-mc{v}.jar")).as_deref(), "{mc}");
            assert!(mod_for(mc).is_none_or(|jar| crate::bundled::get(jar).is_some()));
        }
    }

    #[test]
    fn own_capes() {
        let dir = ScratchDir::new("brthrhd_capes");
        let wardrobe = Wardrobe::new(dir.path());
        assert!(wardrobe.save_cape(&RgbaImage::new(64, 64)).is_err());
        assert!(wardrobe.save_cape(&cape(32, 1)).is_err());
        let id = wardrobe.save_cape(&cape(64, 1)).unwrap();
        assert!(is_custom_cape(&id), "{id}");
        assert_eq!(wardrobe.save_cape(&cape(64, 1)).unwrap(), id);
        assert_eq!(wardrobe.custom_capes(), [id.clone()]);
        let worn = Selection { cape: id.clone(), head: "no_such_hat".into(), ..Selection::default() };
        assert_eq!(wardrobe.checked(&worn), Selection { cape: id.clone(), ..Selection::default() });
        let png = wardrobe.cape_png(&id).unwrap();
        wardrobe.delete_cape(&id);
        assert!(wardrobe.checked(&worn).is_empty() && wardrobe.cape_png(&id).is_none());

        // someone else's
        assert!(wardrobe.save_remote_cape(&id, &png));
        assert_eq!(wardrobe.cape_png(&id), Some(png.clone()));
        assert!(wardrobe.custom_capes().is_empty());
        assert!(!wardrobe.save_remote_cape("../../etc/passwd", &png));
        assert!(!wardrobe.save_remote_cape(&id, b"GIF89a"));
        assert!(!wardrobe.save_remote_cape(&id, &png[..png.len() / 2]));
    }

    #[test]
    fn badge_and_name() {
        let mut c = settings::Cosmetics::default();
        let uuid = "A1B2-c3";
        assert_eq!(c.name_parts(Some(uuid)), ("", ""));
        assert!(c.set_name_parts(uuid, "v_stars", "rainbow~"));
        assert!(!c.set_name_parts("a1b2c3", "v_stars", "rainbow~"));
        assert_eq!(c.name_parts(Some("a1b2c3")), ("v_stars", "rainbow~"));
        assert_eq!(c.name_parts(None), ("", ""));
        // no colours without a badge
        assert!(c.set_name_parts(uuid, "", "rainbow"));
        assert!(c.badge_of_accounts.is_empty());
        assert!(!c.set_name_parts("", "star", ""));
    }

    #[test]
    fn into_the_game_and_back() {
        let dir = ScratchDir::new("brthrhd_cosmetics");
        let wardrobe = Wardrobe::new(dir.path());
        let game_dir = dir.path().join("game");
        let mut settings = Settings::default();
        let hat = items(Slot::Head).next().unwrap();
        settings.cosmetics.worn.head.clone_from(&hat.id);
        settings.cosmetics.worn.cape = wardrobe.save_cape(&cape(128, 9)).unwrap();
        settings.cosmetics.set_name_parts("abc", "star", "ff8800");
        let game = Game { mc_version: "26.2", loader: Loader::Fabric, loader_version: "0.20.1" };
        assert!(!in_game(&game_dir));
        let out = prepare(game, &[], &wardrobe, &settings, Some("abc"), &Cache::new(dir.path().join("cache")), &game_dir);
        assert_eq!(out.add.len(), 1);
        assert!(out.log[0].ends_with(&format!("Wearing: your own cape, {}", hat.name)), "{:?}", out.log);
        assert!(in_game(&game_dir));

        let old = Game { loader_version: "0.16.14", ..game };
        let cache = Cache::new(dir.path().join("cache"));
        assert!(prepare(old, &[], &wardrobe, &settings, None, &cache, &game_dir).add.is_empty());

        // the keys the mod reads
        let config: Value = serde_json::from_slice(&std::fs::read(game_dir.join("config").join(CONFIG)).unwrap()).unwrap();
        for key in [
            "enabled", "show_others", "show_badges", "badge", "nametag", "sprint_smear", "smear_style", "smear_fast_only", "server",
            "self", "quickhack", "ticket_file", "self_cape_file", "custom_capes",
        ] {
            assert!(!config[key].is_null(), "{key}");
        }
        assert_eq!(config["self"].as_object().unwrap().len(), Slot::ALL.len());
        assert_eq!(config["smear_style"], "classic");
        assert_eq!(config["quickhack"], json!({"key": "key.keyboard.j", "seconds": 3, "allow": true, "readout": true, "sound": true}));
        assert_eq!((&config["badge"], &config["nametag"]), (&json!("star"), &json!("ff8800")));

        let from_game = game_dir.join("config").join(FROM_GAME);
        assert!(!wardrobe.collect_from_game(&game_dir, &mut settings));
        let changes = json!({"self": {"head": "", "arms": "no_such_arms", "cape": "c_000000000000000000000000"}, "show_others": false,
            "smear_style": "surge", "quickhack": {"key": "key.mouse.4", "seconds": 99, "sound": false}});
        std::fs::write(&from_game, changes.to_string()).unwrap();
        let cape = settings.cosmetics.worn.cape.clone();
        assert!(wardrobe.collect_from_game(&game_dir, &mut settings));
        assert!(!from_game.exists());
        let c = &settings.cosmetics;
        assert_eq!(c.worn, Selection { cape, ..Selection::default() });
        assert!(!c.show_others && c.sprint_smear && !c.hack.sound && c.hack.readout);
        assert_eq!((c.smear_style, c.hack.key.as_str(), c.hack.seconds), (SmearStyle::Surge, "key.mouse.4", 3));
        std::fs::write(&from_game, "{").unwrap();
        assert!(!wardrobe.collect_from_game(&game_dir, &mut settings));
    }

    #[test]
    fn messages() {
        let dir = ScratchDir::new("brthrhd_messages");
        for i in 0..25 {
            assert!(deliver_message(dir.path(), i, "Ann", &"ä".repeat(600)));
        }
        let all: Value = serde_json::from_slice(&std::fs::read(dir.path().join("config").join(MESSAGES)).unwrap()).unwrap();
        let all = all["messages"].as_array().unwrap();
        assert_eq!((all.len(), &all[0]["id"], &all[19]["id"]), (20, &json!(5), &json!(24)));
        assert_eq!(all[0]["text"].as_str().unwrap().chars().count(), 500);
    }

    #[test]
    fn ticket() {
        let dir = ScratchDir::new("brthrhd_ticket");
        let wardrobe = Wardrobe::new(dir.path());
        wardrobe.set_game_ticket(Some("secret"));
        let file = wardrobe.ticket_file();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "secret");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        wardrobe.set_game_ticket(None);
        assert!(!file.exists());
    }
}
