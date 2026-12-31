//! authlib-injector, which makes the game ask Ely.by about accounts, skins and servers instead of Mojang

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use oneclient_net::RequestClient;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

const URL: &str = "https://authlib-injector.yushi.moe/artifact/56/authlib-injector-1.2.8.jar";
const SHA256: &str = "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10";
const ELY_BY: &str = "https://account.ely.by/api/authlib-injector";

#[derive(Debug, thiserror::Error)]
pub enum AuthlibError {
    #[error("{0}")]
    Request(#[from] reqwest::Error),
    #[error("it isn't the file it should be")]
    Checksum,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

async fn get(net: &RequestClient, url: &str) -> Result<Vec<u8>, AuthlibError> {
    let request = net.http().get(url).timeout(Duration::from_secs(60));
    Ok(request.send().await?.error_for_status()?.bytes().await?.to_vec())
}

fn is_the_jar(data: &[u8]) -> bool {
    polyio::to_hex(&Sha256::digest(data)) == SHA256
}

fn store(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = polyio::temp_sibling(path);
    std::fs::write(&part, data)?;
    std::fs::rename(part, path)
}

/// The jar, from `cache` when it was fetched before
pub async fn jar(net: &RequestClient, cache: &Path) -> Result<PathBuf, AuthlibError> {
    let path = cache.join(URL.rsplit('/').next().unwrap_or("authlib-injector.jar"));
    if std::fs::read(&path).is_ok_and(|data| is_the_jar(&data)) {
        return Ok(path);
    }
    let data = get(net, URL).await?;
    if !is_the_jar(&data) {
        return Err(AuthlibError::Checksum);
    }
    store(&path, &data)?;
    Ok(path)
}

/// What Ely.by says about itself. The agent stops the game when it can't get this, so it's handed over, from last time
/// if there's no connection now.
async fn about_ely(net: &RequestClient, cache: &Path) -> Option<Vec<u8>> {
    let path = cache.join("ely-by.json");
    match get(net, ELY_BY).await {
        Ok(data) if serde_json::from_slice::<serde_json::Value>(&data).is_ok_and(|v| v["meta"].is_object()) => {
            if let Err(err) = store(&path, &data) {
                tracing::warn!(error = %err, "couldn't keep Ely.by's description");
            }
            Some(data)
        }
        other => {
            tracing::warn!(error = ?other.err(), "couldn't get Ely.by's description");
            std::fs::read(path).ok()
        }
    }
}

/// The JVM arguments for a game with an Ely.by account
pub async fn arguments(net: &RequestClient, cache: &Path) -> Result<Vec<String>, AuthlibError> {
    let (jar, about) = tokio::join!(jar(net, cache), about_ely(net, cache));
    Ok(build(&jar?, about.as_deref()))
}

fn build(jar: &Path, about: Option<&[u8]>) -> Vec<String> {
    let mut args = vec![format!("-javaagent:{}={ELY_BY}", jar.display())];
    args.extend(about.map(|data| format!("-Dauthlibinjector.yggdrasil.prefetched={}", BASE64.encode(data))));
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        let args = build(Path::new("/c/a.jar"), Some(b"{}"));
        assert_eq!(args, ["-javaagent:/c/a.jar=https://account.ely.by/api/authlib-injector", "-Dauthlibinjector.yggdrasil.prefetched=e30="]);
        assert_eq!(build(Path::new("/c/a.jar"), None).len(), 1);
    }

    #[tokio::test]
    #[ignore = "asks the real servers"]
    async fn from_the_real_servers() {
        let dir = polyio::testing::ScratchDir::new("brthrhd_authlib");
        let net = RequestClient::new(oneclient_net::NetConfig::default()).unwrap();
        let args = super::arguments(&net, dir.path()).await.unwrap();
        assert_eq!(args.len(), 2);
        let jar = super::jar(&net, dir.path()).await.unwrap();
        assert!(is_the_jar(&std::fs::read(jar).unwrap()));
    }
}
