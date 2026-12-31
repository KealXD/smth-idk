//! What we ask Modrinth.

use oneclient_net::RequestClient;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

const API: &str = "https://api.modrinth.com/v2";

/// How many older versions of a mod get a look before giving up on it
pub const MAX_OLDER_VERSIONS: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    /// "release", "beta" or "alpha"
    pub version_type: String,
    pub dependencies: Vec<Dependency>,
    pub files: Vec<File>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dependency {
    pub project_id: Option<String>,
    /// "required", "optional", "incompatible" or "embedded"
    pub dependency_type: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    pub hashes: Hashes,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hashes {
    pub sha1: String,
    pub sha512: String,
}

impl Release {
    #[must_use]
    pub fn file(&self) -> Option<&File> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }

    /// Projects of this dependency type
    pub fn related<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a str> {
        self.dependencies
            .iter()
            .filter(move |d| d.dependency_type == kind)
            .filter_map(|d| d.project_id.as_deref())
            .filter(|id| !id.is_empty())
    }
}

/// Releases first, then betas, then alphas, each newest first as Modrinth lists them
#[must_use]
pub fn preferred_order(versions: &[Release]) -> Vec<Release> {
    ["release", "beta", "alpha"]
        .iter()
        .flat_map(|kind| versions.iter().filter(move |v| v.version_type == *kind))
        .cloned()
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum ModrinthError {
    #[error(transparent)]
    Request(#[from] oneclient_net::RequestError),
    #[error(transparent)]
    Url(#[from] url::ParseError),
    #[error("Modrinth has no jar for it")]
    NoFile,
    #[error("the download was damaged")]
    Damaged,
    #[error("Modrinth answered {0}")]
    Status(u16),
}

impl From<reqwest::Error> for ModrinthError {
    fn from(err: reqwest::Error) -> Self {
        Self::Request(err.into())
    }
}

/// Everything a project has for this Minecraft version and one of the loaders, best first
pub async fn versions(
    net: &RequestClient,
    project: &str,
    loaders: &[&str],
    mc_version: &str,
) -> Result<Vec<Release>, ModrinthError> {
    let mut url = url::Url::parse(API)?;
    url.path_segments_mut()
        .map_err(|()| url::ParseError::RelativeUrlWithCannotBeABaseBase)?
        .extend(["project", project, "version"]);
    url.query_pairs_mut()
        .append_pair("loaders", &serde_json::json!(loaders).to_string())
        .append_pair("game_versions", &serde_json::json!([mc_version]).to_string());
    let list: Vec<Release> = net.send_as(reqwest::Request::new(reqwest::Method::GET, url)).await?;
    Ok(preferred_order(&list))
}

/// The version that a jar with this SHA-1 is
pub async fn version_of_file(net: &RequestClient, sha1: &str) -> Result<Release, ModrinthError> {
    let url = format!("{API}/version_file/{sha1}?algorithm=sha1").parse()?;
    Ok(net.send_as(reqwest::Request::new(reqwest::Method::GET, url)).await?)
}

/// The same for many jars at once, by SHA-1
pub async fn versions_of_files(
    net: &RequestClient,
    sha1s: &[String],
) -> Result<std::collections::HashMap<String, Release>, ModrinthError> {
    let url = format!("{API}/version_files").parse()?;
    let body = serde_json::json!({ "hashes": sha1s, "algorithm": "sha1" });
    Ok(net.send_json(reqwest::Method::POST, url, Some(body), &[]).await?)
}

#[must_use]
pub fn sha512(data: &[u8]) -> String {
    polyio::to_hex(&Sha512::digest(data))
}

/// Downloads a version's jar and checks it against Modrinth's SHA-512
pub async fn download(net: &RequestClient, release: &Release) -> Result<Vec<u8>, ModrinthError> {
    let file = release.file().ok_or(ModrinthError::NoFile)?;
    if !file.filename.ends_with(".jar") || file.hashes.sha512.is_empty() {
        return Err(ModrinthError::NoFile);
    }
    let response = net.send(reqwest::Request::new(reqwest::Method::GET, file.url.parse()?)).await?;
    if !response.status().is_success() {
        return Err(ModrinthError::Status(response.status().as_u16()));
    }
    let data = response.bytes().await?.to_vec();
    if sha512(&data) != file.hashes.sha512.to_lowercase() {
        return Err(ModrinthError::Damaged);
    }
    Ok(data)
}

/// A file name from Modrinth without any folders in it
#[must_use]
pub fn plain_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_come_first() {
        let v = |number: &str, kind: &str| Release {
            version_number: number.into(),
            version_type: kind.into(),
            ..Release::default()
        };
        let list = [v("4-beta", "beta"), v("3", "release"), v("3-alpha", "alpha"), v("2", "release")];
        let order: Vec<_> = preferred_order(&list).into_iter().map(|r| r.version_number).collect();
        assert_eq!(order, ["3", "2", "4-beta", "3-alpha"]);
    }

    #[test]
    fn names_have_no_folders() {
        assert_eq!(plain_name("../../evil.jar"), "evil.jar");
        assert_eq!(plain_name("..\\evil.jar"), "evil.jar");
        assert_eq!(plain_name("fine.jar"), "fine.jar");
    }
}
