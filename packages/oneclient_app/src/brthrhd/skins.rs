//! Skins of players without a Microsoft account

use brthrhd::party::Person;
use oneclient_core::LauncherState;
use oneclient_mc::PlayerProfileView;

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
