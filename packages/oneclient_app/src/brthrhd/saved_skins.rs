//! The Wardrobe's skins, kept in the launcher's folder in place of OneClient's service

pub use brthrhd::saved_skins::Change;
use brthrhd::saved_skins::{LIMIT, SavedSkin, Shelf, ShelfError};
use oneclient_auth::MinecraftAccount;
use oneclient_polyplus::PlusError;
use oneclient_polyplus::api::{SkinInfo, SkinList, SkinModel};

pub fn list(account: &MinecraftAccount) -> Result<SkinList, PlusError> {
    let skins = shelf(account)?.list().map_err(refusal)?;
    Ok(SkinList { skins: skins.into_iter().map(shown).collect(), limit: LIMIT as u64 })
}

pub fn add(
    account: &MinecraftAccount,
    hash: &str,
    model: SkinModel,
    name: Option<&str>,
) -> Result<SkinInfo, PlusError> {
    shelf(account)?.add(hash, model == SkinModel::Slim, name).map(shown).map_err(refusal)
}

pub fn change(account: &MinecraftAccount, id: i32, change: Change) -> Result<SkinInfo, PlusError> {
    shelf(account)?.change(id, change).map(shown).map_err(refusal)
}

pub fn remove(account: &MinecraftAccount, id: i32) -> Result<(), PlusError> {
    shelf(account)?.remove(id).map_err(refusal)
}

fn shelf(account: &MinecraftAccount) -> Result<Shelf, PlusError> {
    Shelf::open(account.id).ok_or_else(|| refusal(ShelfError::Missing))
}

fn shown(skin: SavedSkin) -> SkinInfo {
    SkinInfo {
        id: skin.id,
        url: skin.url(),
        model: if skin.slim { SkinModel::Slim } else { SkinModel::Classic },
        name: skin.name,
        hash: skin.hash,
        favorite: skin.favorite,
        created_at: String::new(),
    }
}

/// In the words the page has for the service's answers
fn refusal(err: ShelfError) -> PlusError {
    let status = match &err {
        ShelfError::Full => 409,
        ShelfError::Missing => 404,
        ShelfError::Io(_) => 0,
    };
    PlusError::Api { status, body: err.to_string() }
}
