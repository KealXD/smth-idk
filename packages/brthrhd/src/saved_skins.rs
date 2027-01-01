//! The skins a Microsoft account keeps. OneClient leaves them on its own service, here they're in the launcher's
//! folder: what Minecraft calls the texture, and how it's worn.

use std::io;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How many an account can keep
pub const LIMIT: usize = 200;
const MAX_NAME: usize = 64;

/// Two tasks may change a shelf at once
static CHANGING: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSkin {
    pub id: i32,
    pub name: String,
    /// The last part of its address on textures.minecraft.net
    pub hash: String,
    pub slim: bool,
    #[serde(default)]
    pub favorite: bool,
}

impl SavedSkin {
    #[must_use]
    pub fn url(&self) -> String {
        format!("https://textures.minecraft.net/texture/{}", self.hash)
    }
}

/// What to change about one
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub name: Option<String>,
    pub slim: Option<bool>,
    pub favorite: Option<bool>,
}

#[derive(Debug, thiserror::Error)]
pub enum ShelfError {
    #[error("no room for another skin")]
    Full,
    #[error("there's no such skin")]
    Missing,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone)]
pub struct Shelf {
    path: PathBuf,
}

impl Shelf {
    #[must_use]
    pub fn new(data_dir: &Path, account: Uuid) -> Self {
        Self { path: data_dir.join("skins").join(format!("{account}.json")) }
    }

    /// The one in the launcher's data folder
    pub fn open(account: Uuid) -> Option<Self> {
        oneclient_common::paths::data_dir().ok().map(|dir| Self::new(&dir, account))
    }

    /// The newest first
    pub fn list(&self) -> Result<Vec<SavedSkin>, ShelfError> {
        let _alone = CHANGING.lock();
        self.read()
    }

    /// Keeps a skin. One that's here already stays as it is and is returned.
    pub fn add(&self, hash: &str, slim: bool, name: Option<&str>) -> Result<SavedSkin, ShelfError> {
        let _alone = CHANGING.lock();
        let mut skins = self.read()?;
        if let Some(known) = skins.iter().find(|skin| skin.hash == hash) {
            return Ok(known.clone());
        }
        if skins.len() >= LIMIT {
            return Err(ShelfError::Full);
        }
        let id = skins.iter().map(|skin| skin.id).max().unwrap_or(0) + 1;
        let name = name.and_then(tidy).unwrap_or_else(|| format!("Skin {id}"));
        let skin = SavedSkin { id, name, hash: hash.to_owned(), slim, favorite: false };
        skins.insert(0, skin.clone());
        self.write(&skins)?;
        Ok(skin)
    }

    pub fn change(&self, id: i32, change: Change) -> Result<SavedSkin, ShelfError> {
        let _alone = CHANGING.lock();
        let mut skins = self.read()?;
        let skin = skins.iter_mut().find(|skin| skin.id == id).ok_or(ShelfError::Missing)?;
        if let Some(name) = change.name.as_deref().and_then(tidy) {
            skin.name = name;
        }
        skin.slim = change.slim.unwrap_or(skin.slim);
        skin.favorite = change.favorite.unwrap_or(skin.favorite);
        let changed = skin.clone();
        self.write(&skins)?;
        Ok(changed)
    }

    pub fn remove(&self, id: i32) -> Result<(), ShelfError> {
        let _alone = CHANGING.lock();
        let mut skins = self.read()?;
        skins.retain(|skin| skin.id != id);
        self.write(&skins)
    }

    fn read(&self) -> Result<Vec<SavedSkin>, ShelfError> {
        let text = match std::fs::read(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        Ok(serde_json::from_slice(&text).or_else(|err| {
            tracing::warn!("{} can't be read, starting a new one: {err}", self.path.display());
            std::fs::rename(&self.path, self.path.with_extension("broken.json")).map(|()| Vec::new())
        })?)
    }

    fn write(&self, skins: &[SavedSkin]) -> Result<(), ShelfError> {
        let text = serde_json::to_vec_pretty(skins).map_err(io::Error::from)?;
        Ok(crate::cosmetics::write_atomic(&self.path, &text)?)
    }
}

fn tidy(name: &str) -> Option<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use polyio::testing::ScratchDir;

    use super::*;

    fn shelf() -> (ScratchDir, Shelf) {
        let dir = ScratchDir::new("brthrhd_skins");
        let shelf = Shelf::new(dir.path(), Uuid::nil());
        (dir, shelf)
    }

    #[test]
    fn skins_are_kept_changed_and_removed() {
        let (_dir, shelf) = shelf();
        assert!(shelf.list().unwrap().is_empty());
        let first = shelf.add("aa", true, None).unwrap();
        assert_eq!((first.id, first.name.as_str(), first.slim), (1, "Skin 1", true));
        let second = shelf.add("bb", false, Some("  Blue\n ")).unwrap();
        assert_eq!((second.id, second.name.as_str()), (2, "Blue"));
        // worn again, it's still the same one
        assert_eq!(shelf.add("aa", false, Some("Other")).unwrap(), first);
        assert_eq!(shelf.list().unwrap(), [second.clone(), first]);

        let renamed = shelf.change(1, Change { name: Some("Red".into()), ..Change::default() }).unwrap();
        assert_eq!((renamed.name.as_str(), renamed.slim), ("Red", true));
        let liked = shelf.change(1, Change { favorite: Some(true), slim: Some(false), ..Change::default() }).unwrap();
        assert_eq!((liked.name.as_str(), liked.slim, liked.favorite), ("Red", false, true));
        // a name can't be taken away
        assert_eq!(shelf.change(1, Change { name: Some(" ".into()), ..Change::default() }).unwrap(), liked);

        shelf.remove(1).unwrap();
        assert_eq!(shelf.list().unwrap(), [second]);
        assert!(matches!(shelf.change(1, Change::default()), Err(ShelfError::Missing)));
    }

    #[test]
    fn a_full_shelf_says_so() {
        let (_dir, shelf) = shelf();
        for i in 0..LIMIT {
            shelf.add(&i.to_string(), false, None).unwrap();
        }
        assert!(matches!(shelf.add("more", false, None), Err(ShelfError::Full)));
        assert!(shelf.add("3", false, None).is_ok());
    }

    #[test]
    fn a_broken_file_is_put_aside() {
        let (dir, shelf) = shelf();
        shelf.add("aa", true, None).unwrap();
        std::fs::write(&shelf.path, "{").unwrap();
        assert!(shelf.list().unwrap().is_empty());
        shelf.add("bb", true, None).unwrap();
        assert_eq!(shelf.list().unwrap().len(), 1);
        let aside = dir.path().join("skins").join(format!("{}.broken.json", Uuid::nil()));
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{");
    }
}
