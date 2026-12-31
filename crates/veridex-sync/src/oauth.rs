//! Google OAuth 2.0 Desktop Loopback PKCE authentication flow.
//!
//! Secrets (client secret & refresh token) are strictly stored via OS keyring
//! and are never written to plaintext files or logged.

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::{Result, SyncError};
use crate::secrets::{load_secret, store_secret, KEY_GDRIVE_REFRESH_TOKEN};

pub const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

#[derive(Debug, Clone)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    #[allow(dead_code)]
    expires_in: Option<u64>,
}

/// Generates a cryptographically random S256 PKCE verifier, challenge, and CSRF state.
pub fn generate_pkce() -> PkceChallenge {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);

    let mut state_raw = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut state_raw);
    let state = URL_SAFE_NO_PAD.encode(state_raw);

    PkceChallenge {
        verifier,
        challenge,
        state,
    }
}

/// Builds the Google OAuth 2.0 authorization URL.
pub fn build_auth_url(client_id: &str, redirect_uri: &str, pkce: &PkceChallenge) -> String {
    format!(
        "{AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
        urlencoding::encode(client_id.trim()),
        urlencoding::encode(redirect_uri),
        urlencoding::encode(DRIVE_SCOPE),
        urlencoding::encode(&pkce.challenge),
        urlencoding::encode(&pkce.state),
    )
}

/// Runs the interactive desktop loopback PKCE flow in a browser and stores the refresh token.
pub async fn authorize_interactive(client_id: &str, client_secret: &str) -> Result<String> {
    if client_id.trim().is_empty() {
        return Err(SyncError::Remote(
            "Google OAuth Client ID가 필요합니다.".into(),
        ));
    }
    let pkce = generate_pkce();
    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| SyncError::Remote(format!("loopback server error: {e}")))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .ok_or_else(|| SyncError::Remote("failed to resolve callback port".into()))?;
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let auth_url = build_auth_url(client_id, &redirect_uri, &pkce);

    open::that(&auth_url).map_err(|e| SyncError::Remote(format!("browser open failed: {e}")))?;

    let expected_state = pkce.state.clone();
    let code = tokio::task::spawn_blocking(move || -> Result<String> {
        let req = server
            .recv_timeout(Duration::from_secs(180))
            .map_err(|e| SyncError::Remote(format!("callback receive error: {e}")))?
            .ok_or_else(|| SyncError::Remote("Google 로그인 대기 시간이 초과되었습니다.".into()))?;

        let url = req.url().to_string();
        let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
        let mut got_code = None;
        let mut got_state = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let decoded = urlencoding::decode(v)
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| v.to_string());
                match k {
                    "code" => got_code = Some(decoded),
                    "state" => got_state = Some(decoded),
                    _ => {}
                }
            }
        }

        let html = "<!doctype html><html><body style='font-family:sans-serif;padding:40px;text-align:center'><h2>VERIDEX Google Drive 연결 완료</h2><p>이 브라우저 창을 닫고 VERIDEX 프로그램으로 돌아가세요.</p></body></html>";
        let resp = tiny_http::Response::from_string(html).with_header(
            tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
                .expect("valid header"),
        );
        let _ = req.respond(resp);

        if got_state.as_deref() != Some(expected_state.as_str()) {
            return Err(SyncError::Remote("OAuth state 검증 실패".into()));
        }
        got_code.ok_or_else(|| SyncError::Remote("OAuth 인증 코드를 받지 못했습니다.".into()))
    })
    .await
    .map_err(|e| SyncError::Remote(format!("callback task join error: {e}")))??;

    // Exchange authorization code for tokens
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| SyncError::Remote(e.to_string()))?;

    let mut form = vec![
        ("code", code.as_str()),
        ("client_id", client_id.trim()),
        ("redirect_uri", redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", pkce.verifier.as_str()),
    ];
    if !client_secret.trim().is_empty() {
        form.push(("client_secret", client_secret.trim()));
    }

    let resp = client
        .post(TOKEN_URL)
        .form(&form)
        .send()
        .await
        .map_err(|e| SyncError::Remote(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(SyncError::Remote(format!(
            "토큰 교환 실패 (HTTP {})",
            resp.status()
        )));
    }
    let tokens: TokenResponse = resp
        .json()
        .await
        .map_err(|e| SyncError::Remote(e.to_string()))?;

    if let Some(refresh) = tokens.refresh_token.as_deref() {
        store_secret(KEY_GDRIVE_REFRESH_TOKEN, refresh)?;
    }
    Ok(tokens.access_token)
}

/// Refreshes a short-lived Google Drive access token using the stored keyring refresh token.
pub async fn refresh_access_token(client_id: &str, client_secret: &str) -> Result<String> {
    let refresh = load_secret(KEY_GDRIVE_REFRESH_TOKEN)
        .ok_or_else(|| SyncError::Remote("Google 계정이 연결되어 있지 않습니다.".into()))?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| SyncError::Remote(e.to_string()))?;

    let mut form = vec![
        ("refresh_token", refresh.as_str()),
        ("client_id", client_id.trim()),
        ("grant_type", "refresh_token"),
    ];
    if !client_secret.trim().is_empty() {
        form.push(("client_secret", client_secret.trim()));
    }

    let resp = client
        .post(TOKEN_URL)
        .form(&form)
        .send()
        .await
        .map_err(|e| SyncError::Remote(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(SyncError::Remote(format!(
            "토큰 갱신 실패 (HTTP {})",
            resp.status()
        )));
    }
    let tokens: TokenResponse = resp
        .json()
        .await
        .map_err(|e| SyncError::Remote(e.to_string()))?;
    Ok(tokens.access_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_and_auth_url_include_s256_challenge() {
        let pkce = generate_pkce();
        assert!(pkce.verifier.len() >= 40);
        assert!(pkce.challenge.len() >= 40);
        let url = build_auth_url("my-client-id", "http://127.0.0.1:9999/callback", &pkce);
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("drive.file"));
        assert!(url.contains(&pkce.state));
    }
}
