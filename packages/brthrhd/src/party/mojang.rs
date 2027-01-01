//! Proof of a Microsoft account for the party server, which can't ask Mojang: Mojang refuses every request from Cloudflare.
//!
//! The launcher brings what Mojang has signed: the player certificate (a key pair of the account, which the game signs chat
//! with) and the profile. The challenge is signed with the certificate's private key. That key and the access token stay here.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use chrono::{DateTime, Utc};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

/// What the server calls this kind of proof in its list of account types
pub const KIND: &str = "mojang-certificate";

const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Certificate {
    key_pair: KeyPair,
    public_key_signature_v2: String,
    /// Sent on as it is, since it's part of what Mojang signed
    expires_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyPair {
    private_key: String,
    public_key: String,
}

#[derive(Debug, Deserialize)]
struct Profile {
    properties: Vec<Property>,
}

#[derive(Debug, Deserialize)]
struct Property {
    name: String,
    value: String,
    signature: String,
}

impl Certificate {
    /// Whether it lasts long enough to sign in with
    pub fn is_good(&self) -> bool {
        DateTime::parse_from_rfc3339(&self.expires_at).is_ok_and(|end| end.with_timezone(&Utc) > Utc::now() + chrono::Duration::minutes(10))
    }

    /// Signed the way the server checks it; none if the key can't be used
    fn sign(&self, text: &str) -> Option<String> {
        // Mojang calls it "RSA PRIVATE KEY", but it's PKCS #8
        let base64: String = self.key_pair.private_key.lines().filter(|l| !l.starts_with("-----")).flat_map(str::split_whitespace).collect();
        let key = RsaKeyPair::from_pkcs8(&BASE64_STANDARD.decode(base64).ok()?).ok()?;
        let mut signature = vec![0; key.public().modulus_len()];
        key.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), text.as_bytes(), &mut signature).ok()?;
        Some(BASE64_STANDARD.encode(signature))
    }
}

/// The server's address the way both sides write it into the signed text
fn host(base: &str) -> Option<String> {
    let url = url::Url::parse(base).ok()?;
    let host = url.host_str()?;
    Some(url.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")))
}

/// The account's certificate; the HTTP status if there is none, 0 without an answer
pub async fn certificate(http: &reqwest::Client, access_token: &str) -> Result<Certificate, u16> {
    let ask = http
        .post("https://api.minecraftservices.com/player/certificates")
        .bearer_auth(access_token)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .timeout(TIMEOUT);
    read(ask).await
}

/// What to send with the answer to the challenge `server_id`; the HTTP status if Mojang wouldn't give the profile
pub async fn proof(http: &reqwest::Client, certificate: &Certificate, id: Uuid, base: &str, server_id: &str) -> Result<Value, u16> {
    let ask = http
        .get(format!("https://sessionserver.mojang.com/session/minecraft/profile/{}?unsigned=false", id.simple()))
        .timeout(TIMEOUT);
    let profile: Profile = read(ask).await?;
    put_together(certificate, profile, id, base, server_id).ok_or(0)
}

fn put_together(certificate: &Certificate, profile: Profile, id: Uuid, base: &str, server_id: &str) -> Option<Value> {
    let textures = profile.properties.into_iter().find(|p| p.name == "textures")?;
    Some(json!({
        "uuid": id.simple().to_string(),
        "public_key": certificate.key_pair.public_key,
        "expires_at": certificate.expires_at,
        "key_signature": certificate.public_key_signature_v2,
        "signature": certificate.sign(&format!("brthrhd-party sign-in\n{}\n{server_id}", host(base)?))?,
        "profile": textures.value,
        "profile_signature": textures.signature,
    }))
}

async fn read<T: serde::de::DeserializeOwned>(ask: reqwest::RequestBuilder) -> Result<T, u16> {
    let answer = ask.send().await.map_err(|err| {
        tracing::debug!("asking Mojang: {}", oneclient_net::error_chain(&err));
        0u16
    })?;
    let status = answer.status();
    if !status.is_success() {
        return Err(status.as_u16());
    }
    // no body means no such profile
    let text = answer.text().await.map_err(|_| 0u16)?;
    serde_json::from_str(&text).map_err(|err| {
        tracing::warn!("Mojang's answer can't be read: {err}");
        0
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};

    /// Made for this test, in Mojang's format
    const CERTIFICATE: &str = include_str!("test_certificate.json");

    #[test]
    fn signs_the_challenge() {
        let certificate: Certificate = serde_json::from_str(CERTIFICATE).unwrap();
        assert!(certificate.is_good());
        assert!(!Certificate { expires_at: "2020-01-01T00:00:00.123456Z".into(), ..certificate.clone() }.is_good());

        let profile = serde_json::from_str(r#"{"id": "x", "name": "Kim", "properties": [{"name": "textures", "value": "dg==", "signature": "cw=="}]}"#).unwrap();
        let id = Uuid::from_u128(0x4a80);
        let proof = put_together(&certificate, profile, id, "https://party.example", "abc").unwrap();
        assert_eq!((&proof["uuid"], &proof["profile"], &proof["profile_signature"]), (&json!("00000000000000000000000000004a80"), &json!("dg=="), &json!("cw==")));
        assert!(!proof.to_string().contains("PRIVATE"), "the private key stays here");

        let signature = BASE64_STANDARD.decode(proof["signature"].as_str().unwrap()).unwrap();
        let pem = proof["public_key"].as_str().unwrap();
        let spki = BASE64_STANDARD.decode(pem.lines().filter(|l| !l.starts_with("-----")).collect::<String>()).unwrap();
        // 2048 bits: the key itself comes after 24 bytes that say what it is
        let key = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &spki[24..]);
        key.verify(b"brthrhd-party sign-in\nparty.example\nabc", &signature).unwrap();
        key.verify(b"brthrhd-party sign-in\nother.example\nabc", &signature).unwrap_err();
    }

    #[test]
    fn names_the_server() {
        for (base, expected) in [("https://Party.Example/", "party.example"), ("https://a.b:443", "a.b"), ("http://127.0.0.1:8791", "127.0.0.1:8791")] {
            assert_eq!(host(base).as_deref(), Some(expected));
        }
        assert_eq!(host("nonsense"), None);
    }
}
