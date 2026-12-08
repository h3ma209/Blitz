//! OAuth 2.0 helpers (client_credentials, authorization_code + PKCE, device_code, refresh).
//! Guided by reports/11 re-notes (OAuth2WindowManager / grant_type strings).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use url::Url;

use super::request::{OAuth2Config, OAuth2Grant};

#[derive(Debug, Error)]
pub enum OAuthError {
    #[error("{0}")]
    Msg(String),
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeviceAuthResponse {
    device_code: Option<String>,
    user_code: Option<String>,
    verification_uri: Option<String>,
    verification_uri_complete: Option<String>,
    expires_in: Option<u64>,
    interval: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Generate a PKCE `(code_verifier, code_challenge)` pair using S256.
pub fn generate_pkce_pair() -> (String, String) {
    let mut raw = [0u8; 32];
    let a = uuid::Uuid::new_v4();
    let b = uuid::Uuid::new_v4();
    raw[..16].copy_from_slice(a.as_bytes());
    raw[16..].copy_from_slice(b.as_bytes());
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

/// Returns `true` when `expires_at_epoch_s` is set and within `skew_secs` of expiring.
pub fn is_token_expired(cfg: &OAuth2Config, skew_secs: u64) -> bool {
    match cfg.expires_at_epoch_s {
        Some(exp) => now_epoch_s().saturating_add(skew_secs) >= exp,
        None => false,
    }
}

/// Fetch token into `cfg.access_token`.
pub fn fetch_oauth2_token(cfg: &mut OAuth2Config) -> Result<(), OAuthError> {
    match cfg.grant {
        OAuth2Grant::ClientCredentials => client_credentials(cfg),
        OAuth2Grant::AuthorizationCode => authorization_code(cfg),
        OAuth2Grant::DeviceCode => device_code(cfg),
    }
}

/// Refresh an expired token using `refresh_token` (or re-run `client_credentials` when no refresh token exists).
pub fn refresh_oauth2_token(cfg: &mut OAuth2Config) -> Result<(), OAuthError> {
    if cfg.token_url.trim().is_empty() {
        return Err(OAuthError::Msg("token_url required".into()));
    }
    if cfg.refresh_token.trim().is_empty() {
        if cfg.grant == OAuth2Grant::ClientCredentials {
            return client_credentials(cfg);
        }
        return Err(OAuthError::Msg("refresh_token required".into()));
    }
    let client = reqwest::blocking::Client::new();
    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", cfg.refresh_token.clone()),
        ("client_id", cfg.client_id.clone()),
    ];
    if !cfg.client_secret.is_empty() {
        form.push(("client_secret", cfg.client_secret.clone()));
    }
    if !cfg.scope.is_empty() {
        form.push(("scope", cfg.scope.clone()));
    }
    let resp = client.post(&cfg.token_url).form(&form).send()?;
    apply_token_response(cfg, resp)
}

fn client_credentials(cfg: &mut OAuth2Config) -> Result<(), OAuthError> {
    if cfg.token_url.trim().is_empty() {
        return Err(OAuthError::Msg("token_url required".into()));
    }
    let client = reqwest::blocking::Client::new();
    let mut form = vec![
        ("grant_type", "client_credentials".to_string()),
        ("client_id", cfg.client_id.clone()),
        ("client_secret", cfg.client_secret.clone()),
    ];
    if !cfg.scope.is_empty() {
        form.push(("scope", cfg.scope.clone()));
    }
    let resp = client.post(&cfg.token_url).form(&form).send()?;
    apply_token_response(cfg, resp)
}

fn authorization_code(cfg: &mut OAuth2Config) -> Result<(), OAuthError> {
    if cfg.auth_url.trim().is_empty() || cfg.token_url.trim().is_empty() {
        return Err(OAuthError::Msg("auth_url and token_url required".into()));
    }
    let redirect = if cfg.redirect_uri.trim().is_empty() {
        "http://127.0.0.1:8765/callback".to_string()
    } else {
        cfg.redirect_uri.clone()
    };
    cfg.redirect_uri = redirect.clone();

    let pkce = cfg.use_pkce.then(generate_pkce_pair);

    let mut auth = Url::parse(&cfg.auth_url)
        .map_err(|e| OAuthError::Msg(format!("auth_url: {e}")))?;
    {
        let mut q = auth.query_pairs_mut();
        q.append_pair("response_type", "code");
        q.append_pair("client_id", &cfg.client_id);
        q.append_pair("redirect_uri", &redirect);
        if !cfg.scope.is_empty() {
            q.append_pair("scope", &cfg.scope);
        }
        if let Some((_, ref challenge)) = pkce {
            q.append_pair("code_challenge", challenge);
            q.append_pair("code_challenge_method", "S256");
        }
    }

    // Open system browser (best-effort).
    let _ = open_browser(auth.as_str());

    let code = wait_for_loopback_code(&redirect, Duration::from_secs(120))?;
    let client = reqwest::blocking::Client::new();
    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", cfg.client_id.clone()),
    ];
    if !cfg.client_secret.is_empty() {
        form.push(("client_secret", cfg.client_secret.clone()));
    }
    if let Some((verifier, _)) = pkce {
        form.push(("code_verifier", verifier));
    }
    let resp = client.post(&cfg.token_url).form(&form).send()?;
    apply_token_response(cfg, resp)
}

fn device_code(cfg: &mut OAuth2Config) -> Result<(), OAuthError> {
    if cfg.device_auth_url.trim().is_empty() || cfg.token_url.trim().is_empty() {
        return Err(OAuthError::Msg(
            "device_auth_url and token_url required".into(),
        ));
    }
    if cfg.client_id.trim().is_empty() {
        return Err(OAuthError::Msg("client_id required".into()));
    }
    let client = reqwest::blocking::Client::new();
    let mut init_form = vec![("client_id", cfg.client_id.clone())];
    if !cfg.scope.is_empty() {
        init_form.push(("scope", cfg.scope.clone()));
    }
    let init_resp = client.post(&cfg.device_auth_url).form(&init_form).send()?;
    let init_status = init_resp.status();
    let init: DeviceAuthResponse = init_resp
        .json()
        .map_err(|e| OAuthError::Msg(e.to_string()))?;
    if let Some(err) = init.error {
        return Err(OAuthError::Msg(format!(
            "{err}: {}",
            init.error_description.unwrap_or_default()
        )));
    }
    if !init_status.is_success() {
        return Err(OAuthError::Msg(format!(
            "device auth endpoint HTTP {init_status}"
        )));
    }
    let dev_code = init
        .device_code
        .ok_or_else(|| OAuthError::Msg("missing device_code in response".into()))?;
    let verify_url = init
        .verification_uri_complete
        .or(init.verification_uri)
        .unwrap_or_default();
    if !verify_url.is_empty() {
        let _ = open_browser(&verify_url);
    }
    let _user_code = init.user_code.unwrap_or_default();
    let expires_in = init.expires_in.unwrap_or(300).clamp(10, 900);
    let mut interval_s = init.interval.unwrap_or(5).max(1);
    let deadline = std::time::Instant::now() + Duration::from_secs(expires_in);

    loop {
        if std::time::Instant::now() >= deadline {
            return Err(OAuthError::Msg("device code authorization timed out".into()));
        }
        std::thread::sleep(Duration::from_secs(interval_s));

        let mut poll_form = vec![
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:device_code".to_string(),
            ),
            ("device_code", dev_code.clone()),
            ("client_id", cfg.client_id.clone()),
        ];
        if !cfg.client_secret.is_empty() {
            poll_form.push(("client_secret", cfg.client_secret.clone()));
        }
        let resp = client.post(&cfg.token_url).form(&poll_form).send()?;
        let status = resp.status();
        let body: TokenResponse = resp.json().map_err(|e| OAuthError::Msg(e.to_string()))?;
        if let Some(err) = body.error.as_deref() {
            match err {
                "authorization_pending" => continue,
                "slow_down" => {
                    interval_s = interval_s.saturating_add(5);
                    continue;
                }
                _ => {
                    return Err(OAuthError::Msg(format!(
                        "{err}: {}",
                        body.error_description.unwrap_or_default()
                    )));
                }
            }
        }
        if !status.is_success() {
            return Err(OAuthError::Msg(format!("token endpoint HTTP {status}")));
        }
        cfg.access_token = body
            .access_token
            .ok_or_else(|| OAuthError::Msg("no access_token in response".into()))?;
        if let Some(rt) = body.refresh_token {
            cfg.refresh_token = rt;
        }
        cfg.expires_at_epoch_s = body.expires_in.map(|e| now_epoch_s().saturating_add(e));
        return Ok(());
    }
}

fn apply_token_response(
    cfg: &mut OAuth2Config,
    resp: reqwest::blocking::Response,
) -> Result<(), OAuthError> {
    let status = resp.status();
    let body: TokenResponse = resp.json().map_err(|e| OAuthError::Msg(e.to_string()))?;
    if let Some(err) = body.error {
        return Err(OAuthError::Msg(format!(
            "{err}: {}",
            body.error_description.unwrap_or_default()
        )));
    }
    if !status.is_success() {
        return Err(OAuthError::Msg(format!("token endpoint HTTP {status}")));
    }
    cfg.access_token = body
        .access_token
        .ok_or_else(|| OAuthError::Msg("no access_token in response".into()))?;
    if let Some(rt) = body.refresh_token {
        cfg.refresh_token = rt;
    }
    cfg.expires_at_epoch_s = body.expires_in.map(|e| now_epoch_s().saturating_add(e));
    Ok(())
}

fn wait_for_loopback_code(redirect_uri: &str, timeout: Duration) -> Result<String, OAuthError> {
    let url = Url::parse(redirect_uri).map_err(|e| OAuthError::Msg(e.to_string()))?;
    let host = url.host_str().unwrap_or("127.0.0.1");
    let port = url.port().unwrap_or(8765);
    let listener = TcpListener::bind((host, port))
        .map_err(|e| OAuthError::Msg(format!("bind {host}:{port}: {e}")))?;
    listener
        .set_nonblocking(false)
        .map_err(|e| OAuthError::Msg(e.to_string()))?;
    let _ = listener.set_nonblocking(true);

    let start = std::time::Instant::now();
    loop {
        if start.elapsed() > timeout {
            return Err(OAuthError::Msg("OAuth callback timed out".into()));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let parse_res = parse_loopback_response(first);
                let error_html_storage: String;
                let html = match &parse_res {
                    Ok(_) => "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body style=\"font-family: sans-serif; padding: 2rem;\"><h2>⚡ Blitz</h2><p>Authentication successful — you can close this tab.</p></body></html>",
                    Err(OAuthError::Msg(m)) if m.starts_with("OAuth error:") => {
                        error_html_storage = format!("HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body style=\"font-family: sans-serif; padding: 2rem;\"><h2>⚡ Blitz: Authentication Failed</h2><p>{m}</p></body></html>");
                        &error_html_storage
                    }
                    Err(_) => "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nmissing code",
                };
                let _ = stream.write_all(html.as_bytes());
                return parse_res;
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(OAuthError::Msg(e.to_string())),
        }
    }
}

fn parse_loopback_response(first_line: &str) -> Result<String, OAuthError> {
    let path = first_line.split_whitespace().nth(1).unwrap_or("");
    let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut code = None;
    let mut oauth_error = None;
    let mut oauth_desc = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let with_spaces = v.replace('+', " ");
            let decoded = urlencoding::decode(&with_spaces)
                .unwrap_or_else(|_| with_spaces.clone().into())
                .into_owned();
            match k {
                "code" => code = Some(decoded),
                "error" => oauth_error = Some(decoded),
                "error_description" => oauth_desc = Some(decoded),
                _ => {}
            }
        }
    }
    if let Some(err) = oauth_error {
        let desc = oauth_desc.unwrap_or_default();
        return Err(OAuthError::Msg(if desc.is_empty() {
            format!("OAuth error: {err}")
        } else {
            format!("OAuth error: {err} ({desc})")
        }));
    }
    code.ok_or_else(|| OAuthError::Msg("callback missing code".into()))
}

fn open_browser(url: &str) -> Result<(), OAuthError> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| OAuthError::Msg(e.to_string()))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| OAuthError::Msg(e.to_string()))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        crate::core::background_command("cmd")
            .args(["/C", "start", url])
            .spawn()
            .map_err(|e| OAuthError::Msg(e.to_string()))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = url;
        Err(OAuthError::Msg("cannot open browser on this OS".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_credentials_needs_token_url() {
        let mut cfg = OAuth2Config::default();
        let err = fetch_oauth2_token(&mut cfg).unwrap_err();
        assert!(err.to_string().contains("token_url"));
    }

    #[test]
    fn parse_loopback_extracts_code_and_decodes() {
        let line = "GET /callback?code=splendid%2Ftoken%2B123 HTTP/1.1";
        let code = parse_loopback_response(line).unwrap();
        assert_eq!(code, "splendid/token+123");
    }

    #[test]
    fn parse_loopback_captures_error_and_description() {
        let line = "GET /callback?error=access_denied&error_description=User+cancelled+authorization HTTP/1.1";
        let err = parse_loopback_response(line).unwrap_err();
        assert!(err.to_string().contains("access_denied"));
        assert!(err.to_string().contains("User cancelled authorization"));
    }

    #[test]
    fn parse_loopback_missing_code_reports_error() {
        let line = "GET /callback HTTP/1.1";
        let err = parse_loopback_response(line).unwrap_err();
        assert!(err.to_string().contains("callback missing code"));
    }

    #[test]
    fn pkce_pair_generates_valid_s256() {
        let (verifier, challenge) = generate_pkce_pair();
        assert_eq!(verifier.len(), 43);
        assert_eq!(challenge.len(), 43);
        assert_ne!(verifier, challenge);
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge, expected);
    }

    #[test]
    fn expiry_respects_skew_and_none() {
        let mut cfg = OAuth2Config::default();
        assert!(!is_token_expired(&cfg, 30));
        cfg.expires_at_epoch_s = Some(now_epoch_s() + 120);
        assert!(!is_token_expired(&cfg, 30));
        assert!(is_token_expired(&cfg, 180));
        cfg.expires_at_epoch_s = Some(now_epoch_s().saturating_sub(5));
        assert!(is_token_expired(&cfg, 0));
    }

    #[test]
    fn device_code_requires_device_auth_and_token_urls() {
        let mut cfg = OAuth2Config {
            grant: OAuth2Grant::DeviceCode,
            ..Default::default()
        };
        let err = fetch_oauth2_token(&mut cfg).unwrap_err();
        assert!(err.to_string().contains("device_auth_url"));
    }
}
