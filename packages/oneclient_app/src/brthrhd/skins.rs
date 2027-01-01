//! Skins of players without a Microsoft account

use brthrhd::figure::Picture;
use brthrhd::party::Person;
use bytes::Bytes;
use freya::engine::prelude::{AlphaType, ColorType, ImageInfo, SkData, SkImage, images};
use oneclient_core::LauncherState;
use oneclient_mc::PlayerProfileView;

/// A skin to draw. Old ones, half as high, become what the game makes of them.
#[must_use]
pub fn image(bytes: &Bytes) -> Option<SkImage> {
    let skin = SkImage::from_encoded(SkData::new_copy(bytes))?;
    if skin.width() != 2 * skin.height() {
        return Some(skin.make_raster_image(None, None).unwrap_or(skin));
    }
    let new = Picture::from_png(bytes)?.modern_skin().to_image();
    let size = (new.width() as i32, new.height() as i32);
    let info = ImageInfo::new(size, ColorType::RGBA8888, AlphaType::Unpremul, None);
    images::raster_from_data(&info, SkData::new_copy(&new), info.min_row_bytes())
}

/// The profile of an account of ours that Mojang doesn't know
pub async fn own_profile(state: &LauncherState, uuid: &str) -> Option<PlayerProfileView> {
    let id = uuid::Uuid::parse_str(uuid).ok()?;
    let account = state.auth.get_account(id).await.filter(|a| !a.is_microsoft())?;
    let skin = brthrhd::skins::from_elyby(state.services.requester.http(), &account.username)
        .await
        .inspect_err(|err| tracing::warn!("couldn't get the skin of {}: {err}", account.username))
        .ok()
        .flatten();
    Some(PlayerProfileView {
        uuid: uuid.to_owned(),
        username: account.username,
        is_slim: skin.as_ref().is_some_and(|s| s.slim),
        skin_url: skin.map(|s| s.url),
        ..PlayerProfileView::placeholder()
    })
}

/// Where the skin of someone else is, if it isn't at Mojang
#[must_use]
pub fn of(person: &Person) -> Option<String> {
    let given = person.skin_url.clone().filter(|url| !url.is_empty());
    given.or_else(|| {
        (person.provider != "microsoft" && !person.name.is_empty())
            .then(|| format!("https://skinsystem.ely.by/skins/{}.png", person.name))
    })
}
