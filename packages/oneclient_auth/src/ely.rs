//! Signing in with Ely.by, by a code entered in the browser. Ely.by has a single token for everything, the game included.

use chrono::{TimeDelta, Utc};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::time::Duration;
use uuid::Uuid;

use crate::data::{AccountKind, DeviceCodeLogin, MinecraftAccount};
use crate::error::{MinecraftAuthError, MinecraftAuthStep};

pub(crate) const ACCOUNT_SERVER: &str = "https://account.ely.by";
/// FreesmLauncher's application at Ely.by, which the BRTHRHD Client signs in with too. A build can bring its own.
const CLIENT_ID: &str = match option_env!("BRTHRHD_ELYBY_CLIENT_ID") {
    Some(id) => id,
    None => "freesmlauncher",
};
const SCOPES: &str = "account_info offline_access minecraft_server_session";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

type Result<T> = std::result::Result<T, MinecraftAuthError>;

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    verification_uri: String,
    verification_uri_complete: Option<String>,
    expires_in: u64,
    #[serde(default)]
    interval: u64,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    /// Stays the same when a refresh doesn't bring one
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct Refused {
    error: String,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct Profile {
    id: Uuid,
    name: String,
}

struct Answer {
    status: StatusCode,
    body: String,
}

impl Answer {
    async fn of(request: reqwest::RequestBuilder, step: MinecraftAuthStep) -> Result<Self> {
        let failed = |source| MinecraftAuthError::RequestError { step, source };
        let response = request
            .header("Accept", "application/json")
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(failed)?;
        let status = response.status();
        let body = response.text().await.map_err(failed)?;
        Ok(Self { status, body })
    }

    fn refused(&self) -> Option<Refused> {
        (!self.status.is_success()).then(|| serde_json::from_str(&self.body).ok()).flatten()
    }

    fn parse<T: DeserializeOwned>(self, step: MinecraftAuthStep) -> Result<T> {
        if !self.status.is_success() {
            return Err(MinecraftAuthError::ServiceError { step, status_code: self.status });
        }
        serde_json::from_str(&self.body).map_err(|source| MinecraftAuthError::DeserializeError {
            step,
            // a token could be in it
            raw: String::new(),
            source,
            status_code: self.status,
        })
    }
}

/// Asks for a code the player enters, or finds filled in, in their browser
pub(crate) async fn begin(client: &Client, server: &str) -> Result<DeviceCodeLogin> {
    let step = MinecraftAuthStep::DeviceCodeRequest;
    let request = client
        .post(format!("{server}/api/oauth2/v1/devicecode"))
        .form(&[("client_id", CLIENT_ID), ("scope", SCOPES)]);
    let code: DeviceCode = Answer::of(request, step).await?.parse(step)?;
    Ok(DeviceCodeLogin {
        user_code: code.user_code,
        device_code: code.device_code,
        verification_uri: code.verification_uri_complete.unwrap_or(code.verification_uri),
        expires_in: code.expires_in,
        interval: code.interval.max(1),
        message: String::new(),
    })
}

/// Waits for the player to say yes, and gets their account
pub(crate) async fn finish(client: &Client, server: &str, login: &DeviceCodeLogin) -> Result<MinecraftAccount> {
    let step = MinecraftAuthStep::DeviceCodePoll;
    let end = tokio::time::Instant::now() + Duration::from_secs(login.expires_in);
    let mut interval = Duration::from_secs(login.interval);
    loop {
        tokio::time::sleep(interval).await;
        if tokio::time::Instant::now() >= end {
            return Err(MinecraftAuthError::DeviceAuthorizationExpired);
        }
        let request = client.post(format!("{server}/api/oauth2/v1/token")).form(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", &login.device_code),
        ]);
        let answer = match Answer::of(request, step).await {
            Ok(answer) => answer,
            // a connection that drops doesn't end a sign-in the player is in the middle of
            Err(err) => {
                tracing::debug!("asking Ely.by again: {err}");
                interval *= 2;
                continue;
            }
        };
        match answer.refused() {
            Some(refused) if refused.error == "authorization_pending" => {}
            Some(refused) if refused.error == "slow_down" => interval += Duration::from_secs(5),
            Some(refused) if refused.error == "expired_token" => {
                return Err(MinecraftAuthError::DeviceAuthorizationExpired);
            }
            Some(Refused { error, error_description }) => {
                let error = error_description.unwrap_or(error);
                return Err(MinecraftAuthError::DeviceAuthorizationFailed { error });
            }
            None if answer.status.is_server_error() => {}
            None => return account(client, server, answer.parse(step)?, None).await,
        }
    }
}

/// Gets a new token for an account that signed in before
pub(crate) async fn refresh(client: &Client, server: &str, account_: &MinecraftAccount) -> Result<MinecraftAccount> {
    let step = MinecraftAuthStep::RefreshToken;
    let request = client.post(format!("{server}/api/oauth2/v1/token")).form(&[
        ("client_id", CLIENT_ID),
        ("grant_type", "refresh_token"),
        ("refresh_token", &account_.refresh_token),
        ("scope", SCOPES),
    ]);
    let answer = Answer::of(request, step).await?;
    if answer.status.is_client_error()
        && let Some(Refused { error, .. }) = answer.refused()
    {
        return Err(MinecraftAuthError::RefreshTokenRevoked { error });
    }
    account(client, server, answer.parse(step)?, Some(&account_.refresh_token)).await
}

async fn account(client: &Client, server: &str, tokens: Tokens, old_refresh: Option<&str>) -> Result<MinecraftAccount> {
    let step = MinecraftAuthStep::MinecraftProfile;
    let request = client
        .get(format!("{server}/api/mojang/services/minecraft/profile"))
        .bearer_auth(&tokens.access_token);
    let profile: Profile = Answer::of(request, step).await?.parse(step)?;
    Ok(MinecraftAccount {
        id: profile.id,
        username: profile.name,
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token.or_else(|| old_refresh.map(Into::into)).unwrap_or_default(),
        expires: Utc::now() + TimeDelta::seconds(tokens.expires_in.unwrap_or(86400).clamp(60, 10 * 365 * 86400)),
        kind: AccountKind::Elyby,
        signed_out: false,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Gives these answers one after the other, and keeps what it was asked
    pub(crate) async fn server(answers: Vec<(u16, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                loop {
                    let mut part = [0; 4096];
                    let n = socket.read(&mut part).await.unwrap();
                    request.extend(&part[..n]);
                    let text = String::from_utf8_lossy(&request).to_lowercase();
                    let Some((head, sent)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |n| n.parse().unwrap());
                    if n == 0 || sent.len() >= length {
                        break;
                    }
                }
                log.lock().unwrap().push(String::from_utf8(request).unwrap());
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        (url, asked)
    }

    const PROFILE: &str = r#"{"id":"ffc8fdc95824509e8a57c99b940fb996","name":"ErickSkrauch","skins":[],"capes":[]}"#;

    fn client() -> Client {
        oneclient_net::RequestClient::new(oneclient_net::NetConfig::default()).unwrap().http().clone()
    }

    #[tokio::test]
    async fn signs_in_when_the_player_said_yes() {
        let (url, asked) = server(vec![
            (200, r#"{"device_code":"dev","user_code":"ABCD","verification_uri":"https://e/code","expires_in":600,"verification_uri_complete":"https://e/code?user_code=ABCD","interval":1}"#),
            (400, r#"{"error":"authorization_pending","error_description":"wait"}"#),
            (502, "<html>"),
            (200, r#"{"token_type":"Bearer","access_token":"acc","expires_in":86399,"refresh_token":"ref"}"#),
            (200, PROFILE),
        ])
        .await;
        let login = begin(&client(), &url).await.unwrap();
        assert_eq!((login.user_code.as_str(), login.verification_uri.as_str()), ("ABCD", "https://e/code?user_code=ABCD"));
        let account = finish(&client(), &url, &login).await.unwrap();
        assert_eq!((account.kind, account.username.as_str()), (AccountKind::Elyby, "ErickSkrauch"));
        assert_eq!((account.access_token.as_str(), account.refresh_token.as_str()), ("acc", "ref"));
        assert_eq!(account.id.simple().to_string(), "ffc8fdc95824509e8a57c99b940fb996");
        assert!(!account.is_expired() && !account.is_offline());
        let asked = asked.lock().unwrap();
        assert!(asked[0].contains("scope=account_info+offline_access+minecraft_server_session"), "{}", asked[0]);
        assert!(asked[3].contains("device_code=dev"));
        assert!(asked[4].to_lowercase().contains("authorization: bearer acc"));
    }

    #[tokio::test]
    async fn stops_when_the_player_said_no() {
        let (url, _) = server(vec![(400, r#"{"error":"access_denied","error_description":"The user said no"}"#)]).await;
        let login = DeviceCodeLogin {
            user_code: String::new(),
            device_code: "dev".into(),
            verification_uri: String::new(),
            expires_in: 60,
            interval: 1,
            message: String::new(),
        };
        let err = finish(&client(), &url, &login).await.unwrap_err();
        assert!(err.to_string().contains("The user said no"), "{err}");
    }

    #[tokio::test]
    async fn renews() {
        let mut old = crate::offline::offline_account("Someone".into());
        old.kind = AccountKind::Elyby;
        old.refresh_token = "ref".into();
        let (url, asked) = server(vec![
            (200, r#"{"token_type":"Bearer","access_token":"new","expires_in":86399}"#),
            (200, PROFILE),
            (400, r#"{"error":"invalid_grant","error_description":"The refresh token is invalid."}"#),
            (503, ""),
        ])
        .await;
        let new = refresh(&client(), &url, &old).await.unwrap();
        // it's good for more than once
        assert_eq!((new.access_token.as_str(), new.refresh_token.as_str()), ("new", "ref"));
        assert!(asked.lock().unwrap()[0].contains("grant_type=refresh_token"));
        let gone = refresh(&client(), &url, &old).await.unwrap_err();
        assert!(matches!(gone, MinecraftAuthError::RefreshTokenRevoked { .. }), "{gone}");
        let down = refresh(&client(), &url, &old).await.unwrap_err();
        assert!(matches!(down, MinecraftAuthError::ServiceError { .. }), "{down}");
    }
}
