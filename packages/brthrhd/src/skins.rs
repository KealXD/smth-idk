//! Skins of players without a Microsoft account, from Ely.by. It goes by their names.

use serde::Deserialize;
use std::time::Duration;

const TEXTURES: &str = "https://skinsystem.ely.by/textures/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skin {
    pub url: String,
    pub slim: bool,
}

#[derive(Deserialize)]
struct Textures {
    #[serde(rename = "SKIN")]
    skin: Option<Texture>,
}

#[derive(Deserialize)]
struct Texture {
    url: String,
    #[serde(default)]
    metadata: Metadata,
}

#[derive(Default, Deserialize)]
struct Metadata {
    #[serde(default)]
    model: String,
}

fn read(textures: &str) -> Option<Skin> {
    let skin = serde_json::from_str::<Textures>(textures).ok()?.skin?;
    let url = skin.url.strip_prefix("http://").map_or_else(|| skin.url.clone(), |rest| format!("https://{rest}"));
    Some(Skin { url, slim: skin.metadata.model == "slim" })
}

/// None for a player that has no skin there
pub async fn from_elyby(http: &reqwest::Client, name: &str) -> Result<Option<Skin>, reqwest::Error> {
    let name = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>().replace('+', "%20");
    let url = format!("{TEXTURES}{name}");
    let answer = http.get(url).timeout(Duration::from_secs(20)).send().await?;
    if !answer.status().is_success() {
        return Ok(None);
    }
    Ok(read(&answer.text().await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_elyby_answers() {
        let steve = read(r#"{"SKIN":{"url":"http://ely.by/storage/skins/a.png"}}"#).unwrap();
        assert_eq!(steve, Skin { url: "https://ely.by/storage/skins/a.png".into(), slim: false });
        let alex = read(r#"{"SKIN":{"url":"https://ely.by/b.png","metadata":{"model":"slim"}},"CAPE":{"url":"x"}}"#).unwrap();
        assert!(alex.slim);
        assert_eq!(read(r#"{"CAPE":{"url":"x"}}"#), None);
        assert_eq!(read(""), None);
    }
}
