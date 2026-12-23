//! Primary request send path (reports/07 pseudocode, simplified).

use std::collections::HashMap;
use std::error::Error as StdError;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use reqwest::blocking::{multipart, Client, Response as BlockingResponse};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use thiserror::Error;

use crate::core::auth_extra::{auth_type_label, inject_extra_auth};
use crate::core::pkcs12_util::load_client_identity_pem;
use crate::core::{
    apply_request_header_removals, apply_request_header_upserts, body_mode_label,
    build_digest_authorization, digest_uri,
    run_script_ex, AuthConfig, AuthType, BodyMode, Cookie, CookieJar, DigestChallenge,
    FormDataField, HttpMethod, KeyValue, RequestDraft, RequestSettings, ResponseView,
    SandboxExtras, SandboxResponse, TestResult, TimingBreakdown, VariableContext,
    AppSettings, ClientCertSettings, ProxyMode, ProxySettings,
};
use crate::runtime::decode_body::finalize_response_body;
use crate::runtime::postman_defaults::{
    inject_postman_system_headers, prepare_raw_body_for_send,
};
use crate::secrets::{self, SecretsStore};

#[derive(Debug, Error)]
pub enum SendError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("HTTP client error: {0}")]
    Http(String),
    #[error("header error: {0}")]
    Header(String),
    #[error("digest auth: {0}")]
    Digest(String),
    #[error("client: {0}")]
    Client(String),
    #[error("cancelled")]
    Cancelled,
}

pub type SendResult = Result<ResponseView, SendError>;

/// Maximum response body bytes retained in memory (50 MB). Protects against OOM crashes.
pub const MAX_RESPONSE_BODY_BYTES: u64 = 50 * 1024 * 1024;

/// reqwest `Display` for Kind::Builder is just `"builder error"` — chain sources.
fn format_reqwest_error(e: &(dyn StdError + 'static)) -> String {
    let mut parts = Vec::new();
    let mut cur: Option<&dyn StdError> = Some(e);
    while let Some(err) = cur {
        let s = err.to_string();
        if parts.last() != Some(&s) {
            parts.push(s);
        }
        cur = err.source();
    }
    parts.join(" — ")
}

fn map_reqwest(e: reqwest::Error) -> SendError {
    SendError::Http(format_reqwest_error(&e))
}

/// The compressed body ended early while the connection itself was fine. Postman and browsers
/// show what could be decoded, so callers do the same.
fn is_truncated_compression(e: &std::io::Error) -> bool {
    e.source()
        .and_then(|s| s.downcast_ref::<std::io::Error>())
        .is_some_and(|s| s.kind() == std::io::ErrorKind::UnexpectedEof)
}

/// Reject unresolved `{{vars}}` / non-http(s) URLs before reqwest (avoids opaque builder error).
/// `raw_before_resolve` is the draft URL before `{{…}}` substitution (for better diagnostics).
fn ensure_absolute_http_url(url: &str, raw_before_resolve: &str) -> Result<(), SendError> {
    let trimmed = url.trim();
    let raw = raw_before_resolve.trim();
    let template_hint = if raw.contains("{{") {
        format!(" (raw URL had templates: {raw})")
    } else {
        String::new()
    };

    if trimmed.is_empty() {
        return Err(SendError::InvalidUrl(format!(
            "empty URL{template_hint}"
        )));
    }
    if trimmed.contains("{{") {
        return Err(SendError::InvalidUrl(format!(
            "unresolved template in URL (missing env/collection var?): {trimmed}"
        )));
    }
    // Missing `{{base}}` resolves to "" → path-only "/auth/login".
    if trimmed.starts_with('/') || !trimmed.contains("://") {
        return Err(SendError::InvalidUrl(format!(
            "not an absolute http(s) URL: {trimmed}{template_hint}"
        )));
    }
    let parsed = url::Url::parse(trimmed).map_err(|e| {
        SendError::InvalidUrl(format!("{e}: {trimmed}{template_hint}"))
    })?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return Err(SendError::InvalidUrl(format!(
                "unsupported scheme '{other}' (need http/https): {trimmed}"
            )));
        }
    }
    if parsed.host_str().is_none() {
        return Err(SendError::InvalidUrl(format!(
            "missing host: {trimmed}{template_hint}"
        )));
    }
    Ok(())
}

/// What actually went out on the wire. Filled just before sending, so callers can still show it
/// when the send ends in a [`SendError`].
#[derive(Debug, Default, Clone)]
pub struct SentRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// Optional inputs for a send (collection auth, cookies, secrets, app settings).
#[derive(Default)]
pub struct SendOptions<'a> {
    pub secrets_store: Option<&'a dyn SecretsStore>,
    pub collection_auth: Option<&'a AuthConfig>,
    /// Hierarchical ancestor auth: (effective AuthConfig, origin name/label e.g. "folder 'Auth'")
    pub ancestor_auth: Option<(&'a AuthConfig, &'a str)>,
    pub cookie_jar: Option<&'a mut CookieJar>,
    pub app_settings: Option<&'a AppSettings>,
    /// Pre-request scripts outside the request (collection → folder), run first.
    pub inherited_pre: Vec<&'a str>,
    /// Post-response scripts outside the request (folder → collection), run after request tests.
    pub inherited_post: Vec<&'a str>,
    /// Extra sandbox bridge: iteration data JSON object string.
    pub iteration_data_json: Option<&'a str>,
    /// Current 0-based iteration index for `pm.info.iteration`.
    pub iteration: usize,
    /// Mutable execution hints from sandbox (`setNextRequest` / `skipRequest`).
    pub execution: Option<&'a mut ExecutionHints>,
    /// Cooperative cancel: set to true to abort (best-effort during blocking HTTP).
    pub cancel: Option<Arc<AtomicBool>>,
    /// Optional workspace root for resolving relative assets paths (e.g. assets/payloads/file.pdf).
    pub workspace_root: Option<&'a std::path::Path>,
    /// Receives the resolved request once it is about to be sent.
    pub sent: Option<&'a mut SentRequest>,
}

fn is_cancelled(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel
        .as_ref()
        .is_some_and(|c| c.load(Ordering::SeqCst))
}

fn check_cancelled(cancel: &Option<Arc<AtomicBool>>) -> Result<(), SendError> {
    if is_cancelled(cancel) {
        Err(SendError::Cancelled)
    } else {
        Ok(())
    }
}

/// Run a blocking HTTP call on a worker thread; poll `cancel` every 50ms.
/// On cancel, return [`SendError::Cancelled`] immediately and abandon the worker
/// (reqwest blocking has no mid-flight abort; the OS call may finish in the background).
fn blocking_http_cancelable<T, F>(
    cancel: &Option<Arc<AtomicBool>>,
    work: F,
) -> Result<T, SendError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, reqwest::Error> + Send + 'static,
{
    check_cancelled(cancel)?;
    let Some(flag) = cancel.clone() else {
        return work().map_err(map_reqwest);
    };
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("blitz-http".into())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .map_err(|e| SendError::Client(format!("spawn http worker: {e}")))?;
    loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(v)) => return Ok(v),
            Ok(Err(e)) => return Err(map_reqwest(e)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if flag.load(Ordering::SeqCst) {
                    return Err(SendError::Cancelled);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(SendError::Client("http worker died".into()));
            }
        }
    }
}

fn send_builder_cancelable(
    builder: reqwest::blocking::RequestBuilder,
    cancel: &Option<Arc<AtomicBool>>,
) -> Result<BlockingResponse, SendError> {
    blocking_http_cancelable(cancel, move || builder.send())
}

/// Filled by `blitz.execution.*` in the sandbox.
#[derive(Debug, Clone, Default)]
pub struct ExecutionHints {
    pub next_request: Option<String>,
    pub skip_request: bool,
}

/// Resolve `{{vars}}` / `{{vault:key}}` across URL, params, headers, body, auth fields.
fn resolve_draft(
    draft: &RequestDraft,
    ctx: &VariableContext,
    secrets: Option<&dyn SecretsStore>,
) -> RequestDraft {
    let resolve = |s: &str| ctx.resolve_string_with_secrets(s, secrets);
    let resolve_kv = |rows: &[KeyValue]| -> Vec<KeyValue> {
        rows.iter()
            .map(|kv| KeyValue {
                key: resolve(&kv.key),
                value: resolve(&kv.value),
                enabled: kv.enabled,
            })
            .collect()
    };
    let resolve_fd = |rows: &[FormDataField]| -> Vec<FormDataField> {
        rows.iter()
            .map(|f| FormDataField {
                key: resolve(&f.key),
                value: resolve(&f.value),
                enabled: f.enabled,
                is_file: f.is_file,
                content_type: f.content_type.as_deref().map(&resolve),
            })
            .collect()
    };

    let mut out = draft.clone();
    out.url = resolve(&draft.url);
    out.path_params = resolve_kv(&draft.path_params);
    out.params = resolve_kv(&draft.params);
    out.headers = resolve_kv(&draft.headers);
    out.body = resolve(&draft.body);
    out.binary_path = resolve(&draft.binary_path);
    out.body_urlencoded = resolve_kv(&draft.body_urlencoded);
    out.body_formdata = resolve_fd(&draft.body_formdata);
    out.auth.token = resolve(&draft.auth.token);
    out.auth.username = resolve(&draft.auth.username);
    out.auth.password = resolve(&draft.auth.password);
    out.auth.api_key_header = resolve(&draft.auth.api_key_header);
    out.auth.extra.key = resolve(&draft.auth.extra.key);
    out.auth.extra.secret = resolve(&draft.auth.extra.secret);
    out.auth.extra.token = resolve(&draft.auth.extra.token);
    out.auth.extra.token_secret = resolve(&draft.auth.extra.token_secret);
    out
}

/// Expand `secret://…` refs in auth fields via the given store.
fn resolve_auth_secrets(
    draft: &mut RequestDraft,
    store: &dyn SecretsStore,
    log: &mut Vec<String>,
) {
    for (label, field) in [
        ("token", &mut draft.auth.token),
        ("username", &mut draft.auth.username),
        ("password", &mut draft.auth.password),
    ] {
        if !secrets::is_secret_ref(field) {
            continue;
        }
        match secrets::resolve_secret_value(store, field) {
            Ok(resolved) => {
                *field = resolved;
                log.push(format!("secrets: resolved auth.{label} from keychain ref"));
            }
            Err(e) => {
                log.push(format!("secrets: auth.{label} resolve failed: {e}"));
            }
        }
    }
}

fn auth_has_secret_refs(draft: &RequestDraft) -> bool {
    secrets::is_secret_ref(&draft.auth.token)
        || secrets::is_secret_ref(&draft.auth.username)
        || secrets::is_secret_ref(&draft.auth.password)
}

fn resolve_inherit_auth(
    draft: &mut RequestDraft,
    ancestor_auth: Option<(&AuthConfig, &str)>,
    collection_auth: Option<&AuthConfig>,
    log: &mut Vec<String>,
) {
    if draft.auth.auth_type != AuthType::Inherit {
        return;
    }
    if let Some((auth, origin)) = ancestor_auth {
        if auth.auth_type != AuthType::Inherit && auth.auth_type != AuthType::NoAuth {
            draft.auth = auth.clone();
            log.push(format!(
                "auth: inherited from {} ({})",
                origin,
                auth_label(auth.auth_type)
            ));
            return;
        }
    }
    match collection_auth {
        Some(ca) if ca.auth_type != AuthType::Inherit => {
            draft.auth = ca.clone();
            log.push(format!(
                "auth: inherited from collection ({})",
                auth_label(ca.auth_type)
            ));
        }
        _ => {
            draft.auth.auth_type = AuthType::NoAuth;
            log.push("auth: inherit → none (no ancestor auth configured)".into());
        }
    }
}

fn auth_label(t: AuthType) -> &'static str {
    auth_type_label(t)
}

/// Inject auth headers (Basic / Bearer / API Key). Digest handled at HTTP layer.
/// As in Postman, the Auth tab replaces an `Authorization` header typed by hand: sending both
/// makes servers pick the stale one.
fn inject_auth(draft: &mut RequestDraft, log: &mut Vec<String>) {
    let typed = draft.headers.len();
    inject_auth_headers(draft, log);
    let is_auth = |h: &KeyValue| h.key.trim().eq_ignore_ascii_case("authorization");
    if draft.headers[typed..].iter().any(is_auth) {
        let mut i = 0;
        draft.headers.retain(|h| {
            i += 1;
            i > typed || !is_auth(h)
        });
        if i > draft.headers.len() {
            log.push("auth: replaced the Authorization header from the Headers tab".into());
        }
    }
}

fn inject_auth_headers(draft: &mut RequestDraft, log: &mut Vec<String>) {
    match draft.auth.auth_type {
        AuthType::NoAuth | AuthType::Inherit => log.push("auth: none".into()),
        AuthType::Bearer => {
            if !draft.auth.token.is_empty() {
                draft.headers.push(KeyValue::new(
                    "Authorization",
                    format!("Bearer {}", draft.auth.token),
                ));
                log.push("auth: bearer injected".into());
            } else {
                log.push("auth: bearer skipped (empty token)".into());
            }
        }
        AuthType::Basic => {
            use std::io::Write;
            let mut buf = Vec::new();
            let _ = write!(
                &mut buf,
                "{}:{}",
                draft.auth.username, draft.auth.password
            );
            let encoded = base64_encode(&buf);
            draft
                .headers
                .push(KeyValue::new("Authorization", format!("Basic {encoded}")));
            log.push("auth: basic injected".into());
        }
        AuthType::ApiKey => {
            let header = if draft.auth.api_key_header.is_empty() {
                "X-Api-Key"
            } else {
                draft.auth.api_key_header.as_str()
            };
            draft
                .headers
                .push(KeyValue::new(header, draft.auth.token.clone()));
            log.push(format!("auth: api-key injected as {header}"));
        }
        AuthType::Digest => {
            log.push("auth: digest — will challenge/respond after 401".into());
        }
        AuthType::Oauth2 => {
            if crate::core::oauth::is_token_expired(&draft.auth.oauth2, 30)
                && (!draft.auth.oauth2.refresh_token.trim().is_empty()
                    || draft.auth.oauth2.grant == crate::core::OAuth2Grant::ClientCredentials)
            {
                match crate::core::oauth::refresh_oauth2_token(&mut draft.auth.oauth2) {
                    Ok(()) => log.push("auth: oauth2 token auto-refreshed".into()),
                    Err(e) => log.push(format!("auth: oauth2 auto-refresh failed ({e})")),
                }
            }
            let token = if !draft.auth.oauth2.access_token.is_empty() {
                draft.auth.oauth2.access_token.clone()
            } else {
                draft.auth.token.clone()
            };
            if !token.is_empty() {
                draft.headers.push(KeyValue::new(
                    "Authorization",
                    format!("Bearer {token}"),
                ));
                log.push("auth: oauth2 bearer injected".into());
            } else {
                log.push("auth: oauth2 skipped (empty access_token — use Get Token)".into());
            }
        }
        AuthType::Oauth1
        | AuthType::Hawk
        | AuthType::Ntlm
        | AuthType::AwsSigV4
        | AuthType::EdgeGrid => {
            inject_extra_auth(draft, log);
        }
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let mut n = (chunk[0] as u32) << 16;
        if chunk.len() > 1 {
            n |= (chunk[1] as u32) << 8;
        }
        if chunk.len() > 2 {
            n |= chunk[2] as u32;
        }
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn build_url(draft: &RequestDraft) -> Result<String, SendError> {
    let mut url = draft.url.trim().to_string();
    if url.is_empty() {
        return Err(SendError::InvalidUrl("empty URL".into()));
    }

    // Substitute path variables (e.g. :cabinetID -> 123)
    url = crate::core::substitute_path_params(&url, &draft.path_params);

    let has_named_params = draft.params.iter().any(|p| !p.key.is_empty());
    if !has_named_params {
        return Ok(url);
    }

    // Separate fragment first (#hash must come after query string per RFC 3986)
    let (base_no_frag, fragment) = match url.split_once('#') {
        Some((b, f)) => (b.to_string(), Some(f.to_string())),
        None => (url, None),
    };

    let enabled: Vec<&KeyValue> = draft
        .params
        .iter()
        .filter(|p| p.enabled && !p.key.is_empty())
        .collect();

    let (mut url_base, params_to_append): (String, Vec<&KeyValue>) =
        if let Some((path_part, existing_qs)) = base_no_frag.split_once('?') {
            let existing_pairs: Vec<(&str, &str)> = existing_qs
                .split('&')
                .filter(|s| !s.is_empty())
                .map(|part| part.split_once('=').unwrap_or((part, "")))
                .collect();

            let all_in_draft = !existing_pairs.is_empty()
                && existing_pairs.iter().all(|(ek, _)| {
                    draft
                        .params
                        .iter()
                        .any(|p| !p.key.is_empty() && (p.key == *ek || urlencoding_encode(&p.key) == *ek))
                });

            if all_in_draft {
                // `draft.url` already mirrors `draft.params` from UI sync; rebuild cleanly so
                // disabled rows are omitted and multi-value keys aren't duplicated.
                (path_part.to_string(), enabled)
            } else {
                // `draft.url` contains extra query params not tracked in `draft.params`.
                // Append only enabled params whose (key, value) isn't already present.
                let missing = enabled
                    .into_iter()
                    .filter(|p| {
                        let enc_k = urlencoding_encode(&p.key);
                        let enc_v = urlencoding_encode(&p.value);
                        !existing_pairs.iter().any(|(ek, ev)| {
                            (*ek == p.key || *ek == enc_k) && (*ev == p.value || *ev == enc_v)
                        })
                    })
                    .collect();
                (base_no_frag, missing)
            }
        } else {
            (base_no_frag, enabled)
        };

    if !params_to_append.is_empty() {
        let query: String = params_to_append
            .iter()
            .map(|p| {
                format!(
                    "{}={}",
                    urlencoding_encode(&p.key),
                    urlencoding_encode(&p.value)
                )
            })
            .collect::<Vec<_>>()
            .join("&");

        if url_base.ends_with('?') || url_base.ends_with('&') {
            // Already has delimiter
        } else if url_base.contains('?') {
            url_base.push('&');
        } else {
            url_base.push('?');
        }
        url_base.push_str(&query);
    }

    if let Some(f) = fragment {
        url_base.push('#');
        url_base.push_str(&f);
    }
    Ok(url_base)
}

fn urlencoding_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn build_urlencoded_body(rows: &[KeyValue]) -> String {
    rows.iter()
        .filter(|p| p.enabled && !p.key.is_empty())
        .map(|p| {
            format!(
                "{}={}",
                urlencoding_encode(&p.key),
                urlencoding_encode(&p.value)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn has_header(draft: &RequestDraft, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    draft.headers
        .iter()
        .any(|h| h.enabled && h.key.eq_ignore_ascii_case(&lower) && !h.key.is_empty())
}

fn build_headers(draft: &RequestDraft) -> Result<HeaderMap, SendError> {
    let mut map = HeaderMap::new();
    let url_host = reqwest::Url::parse(&draft.url).ok().and_then(|u| {
        let h = u.host_str()?.to_string();
        if let Some(p) = u.port() {
            Some(format!("{h}:{p}"))
        } else {
            Some(h)
        }
    });

    for kv in draft.headers.iter().filter(|h| h.enabled && !h.key.is_empty()) {
        let clean_key = kv.key.trim();
        if clean_key.is_empty() {
            continue;
        }

        // If Host header simply matches the URL's target host, let reqwest / hyper
        // manage the Host header dynamically so redirects (e.g. facebook.com -> www.facebook.com)
        // do not get stuck in infinite redirect loops with a stale Host header.
        if clean_key.eq_ignore_ascii_case("host") {
            if let Some(ref uh) = url_host {
                let kv_host = kv.value.trim();
                let kv_host_clean = kv_host
                    .strip_suffix(":80")
                    .or_else(|| kv_host.strip_suffix(":443"))
                    .unwrap_or(kv_host);
                let uh_clean = uh
                    .strip_suffix(":80")
                    .or_else(|| uh.strip_suffix(":443"))
                    .unwrap_or(uh);
                if kv_host.eq_ignore_ascii_case(uh)
                    || kv_host_clean.eq_ignore_ascii_case(uh_clean)
                {
                    continue;
                }
            }
        }

        // Sanitize CRLF injection from header value to prevent header smuggling
        let clean_val = kv.value.replace(['\r', '\n'], "");

        let name = HeaderName::from_bytes(clean_key.as_bytes())
            .map_err(|e| SendError::Header(format!("invalid header name '{clean_key}': {e}")))?;
        let value = HeaderValue::from_str(&clean_val)
            .map_err(|e| SendError::Header(format!("invalid header value for '{clean_key}': {e}")))?;
        map.append(name, value);
    }
    Ok(map)
}

fn parse_host_path(url: &str) -> (String, String) {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let (host_port, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".into()),
    };
    let host = host_port.split('?').next().unwrap_or(host_port);
    let path = path.split('?').next().unwrap_or(&path).to_string();
    (host.to_string(), path)
}

fn script_cookie_host(url: &str) -> String {
    let (host, _) = parse_host_path(url);
    host.split(':')
        .next()
        .unwrap_or(&host)
        .to_lowercase()
}

#[derive(Default)]
struct ScriptMutations {
    header_upserts: Vec<(String, String)>,
    header_removals: Vec<String>,
    url_override: Option<String>,
    body_raw_override: Option<String>,
}

fn absorb_script_side_effects(
    pre: &crate::core::ScriptRunOutcome,
    extras: &mut SandboxExtras,
    mutations: &mut ScriptMutations,
    cookie_jar: Option<&mut CookieJar>,
    draft_url: &str,
) {
    for rem in &pre.request_header_removals {
        extras
            .request_headers
            .retain(|(ek, _)| !ek.eq_ignore_ascii_case(rem));
        mutations
            .header_upserts
            .retain(|(ek, _)| !ek.eq_ignore_ascii_case(rem));
        if !mutations
            .header_removals
            .iter()
            .any(|r| r.eq_ignore_ascii_case(rem))
        {
            mutations.header_removals.push(rem.clone());
        }
    }
    for (k, v) in &pre.request_header_upserts {
        mutations
            .header_removals
            .retain(|r| !r.eq_ignore_ascii_case(k));
        if let Some((_, existing)) = extras
            .request_headers
            .iter_mut()
            .find(|(ek, _)| ek.eq_ignore_ascii_case(k))
        {
            *existing = v.clone();
        } else {
            extras.request_headers.push((k.clone(), v.clone()));
        }
        if let Some((_, existing)) = mutations
            .header_upserts
            .iter_mut()
            .find(|(ek, _)| ek.eq_ignore_ascii_case(k))
        {
            *existing = v.clone();
        } else {
            mutations.header_upserts.push((k.clone(), v.clone()));
        }
    }
    if let Some(u) = &pre.request_url_override {
        extras.request_url = u.clone();
        mutations.url_override = Some(u.clone());
    }
    if let Some(b) = &pre.request_body_raw_override {
        extras.request_body_raw = b.clone();
        mutations.body_raw_override = Some(b.clone());
    }
    if let Some(cookies) = &pre.cookies {
        extras.cookies = cookies.clone();
        if let Some(jar) = cookie_jar {
            let host = script_cookie_host(mutations.url_override.as_deref().unwrap_or(draft_url));
            if cookies.is_empty() {
                jar.cookies.retain(|c| c.domain != host);
            } else {
                for (name, value) in cookies {
                    jar.upsert(Cookie {
                        domain: host.clone(),
                        name: name.clone(),
                        value: value.clone(),
                        path: "/".into(),
                    });
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ClientKey {
    timeout_ms: u64,
    follow_redirects: bool,
    ssl_verify: bool,
    proxy_mode: u8,
    proxy_url: String,
    cert_enabled: bool,
    cert_path: String,
    cert_pass: String,
    cert_mtime: u64,
}

fn cert_mtime_secs(path: &str) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn client_key(settings: &RequestSettings, app: Option<&AppSettings>) -> ClientKey {
    let (proxy_mode, proxy_url) = match app.map(|a| a.proxy.mode) {
        Some(ProxyMode::None) => (1u8, String::new()),
        Some(ProxyMode::Custom) => (
            3,
            app.and_then(|a| a.custom_proxy_url()).unwrap_or_default(),
        ),
        _ => (2, String::new()),
    };
    let (cert_enabled, cert_path, cert_pass, cert_mtime) = match app {
        Some(app) if app.client_cert.enabled && !app.client_cert.cert_path.trim().is_empty() => {
            let path = app.client_cert.cert_path.trim().to_string();
            let mtime = cert_mtime_secs(&path);
            (true, path, app.client_cert.passphrase.clone(), mtime)
        }
        _ => (false, String::new(), String::new(), 0),
    };
    ClientKey {
        timeout_ms: settings.timeout_ms,
        follow_redirects: settings.follow_redirects,
        ssl_verify: settings.ssl_verify,
        proxy_mode,
        proxy_url,
        cert_enabled,
        cert_path,
        cert_pass,
        cert_mtime,
    }
}

// shortcut: pool drops every client at 8 configs, switch to LRU if cert/proxy rotation is common
const CLIENT_POOL_MAX: usize = 8;
static CLIENT_POOL: LazyLock<Mutex<HashMap<ClientKey, Client>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn pooled_client(
    settings: &RequestSettings,
    app: Option<&AppSettings>,
    log: &mut Vec<String>,
) -> Result<Client, SendError> {
    let key = client_key(settings, app);
    {
        let guard = CLIENT_POOL.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(client) = guard.get(&key) {
            log.push("http: reused pooled client".into());
            return Ok(client.clone());
        }
    }
    let client = build_client(settings, app, log)?;
    let mut guard = CLIENT_POOL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.get(&key) {
        return Ok(existing.clone());
    }
    if guard.len() >= CLIENT_POOL_MAX {
        guard.clear();
    }
    guard.insert(key, client.clone());
    Ok(client)
}

fn build_client(
    settings: &RequestSettings,
    app: Option<&AppSettings>,
    log: &mut Vec<String>,
) -> Result<Client, SendError> {
    // UA also injected as a header (Blitz/<version>); keep client default aligned.
    let mut builder = Client::builder().user_agent(crate::core::BLITZ_USER_AGENT);

    if settings.timeout_ms == 0 {
        builder = builder.pool_idle_timeout(None);
        log.push("settings: timeout=none".into());
    } else {
        builder = builder.timeout(std::time::Duration::from_millis(settings.timeout_ms));
        log.push(format!("settings: timeout={}ms", settings.timeout_ms));
    }

    if settings.follow_redirects {
        builder = builder.redirect(Policy::limited(50));
        log.push("settings: follow_redirects=true (max=50)".into());
    } else {
        builder = builder.redirect(Policy::none());
        log.push("settings: follow_redirects=false".into());
    }

    if !settings.ssl_verify {
        builder = builder.danger_accept_invalid_certs(true);
        log.push("settings: ssl_verify=false (INSECURE)".into());
    }

    // Proxy
    if let Some(app) = app {
        match app.proxy.mode {
            ProxyMode::None => {
                builder = builder.no_proxy();
                log.push("proxy: disabled".into());
            }
            ProxyMode::Env => {
                log.push("proxy: env HTTP(S)_PROXY".into());
            }
            ProxyMode::Custom => {
                if let Some(url) = app.custom_proxy_url() {
                    let proxy = reqwest::Proxy::all(&url).map_err(|e| {
                        SendError::Client(format!("proxy: {}", format_reqwest_error(&e)))
                    })?;
                    builder = builder.proxy(proxy);
                    log.push(format!("proxy: custom {url}"));
                } else {
                    // Custom selected but host empty — do not call Proxy::all("").
                    log.push("proxy: custom empty — ignored".into());
                }
            }
        }

        // Client cert — PEM or PKCS#12 (via openssl conversion). Never fail the builder
        // when path/identity is bad; skip and log so default HTTPS Send still works.
        if app.client_cert.enabled {
            let path = app.client_cert.cert_path.trim();
            if path.is_empty() {
                log.push("client-cert: enabled but path empty — skipped".into());
            } else if !std::path::Path::new(path).is_file() {
                log.push(format!("client-cert: path missing ({path}) — skipped"));
            } else {
                match load_client_identity_pem(path, &app.client_cert.passphrase) {
                    Ok(pem) => match reqwest::Identity::from_pem(&pem) {
                        Ok(id) => {
                            builder = builder.identity(id);
                            log.push(format!("client-cert: loaded {path}"));
                        }
                        Err(e) => {
                            log.push(format!(
                                "client-cert: identity failed ({}) — skipped",
                                format_reqwest_error(&e)
                            ));
                        }
                    },
                    Err(e) => {
                        log.push(format!("client-cert: {e} — skipped"));
                    }
                }
            }
        } else if !app.client_cert.cert_path.trim().is_empty() {
            log.push("client-cert: path set but disabled".into());
        }
    }

    builder
        .build()
        .map_err(|e| SendError::Client(format_reqwest_error(&e)))
}

/// Read a file the request body needs. A missing file fails the send: nothing goes out without it.
fn read_body_file(
    workspace_root: Option<&std::path::Path>,
    path: &str,
    used_by: &str,
) -> Result<(std::path::PathBuf, Vec<u8>), SendError> {
    let resolved = match workspace_root {
        Some(ws) => crate::core::resolve_asset_path(ws, path),
        None => std::path::PathBuf::from(path),
    };
    match fs::read(&resolved) {
        Ok(bytes) => Ok((resolved, bytes)),
        Err(e) => Err(SendError::Client(format!(
            "cannot read the file for {used_by}: {} ({e}). Request not sent.",
            resolved.display()
        ))),
    }
}

fn build_formdata(
    fields: &[FormDataField],
    workspace_root: Option<&std::path::Path>,
    log: &mut Vec<String>,
) -> Result<Option<multipart::Form>, SendError> {
    let enabled: Vec<_> = fields
        .iter()
        .filter(|f| f.enabled && !f.key.is_empty())
        .collect();
    if enabled.is_empty() {
        return Ok(None);
    }
    let mut form = multipart::Form::new();
    let mut text_n = 0usize;
    let mut no_file = 0usize;
    let mut file_n = 0usize;
    for f in enabled {
        if f.is_file {
            let path_str = f.value.trim();
            if path_str.is_empty() {
                no_file += 1;
                continue;
            }
            let (resolved_path, bytes) = read_body_file(
                workspace_root,
                path_str,
                &format!("form-data field '{}'", f.key),
            )?;
            let filename = resolved_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let mut part = multipart::Part::bytes(bytes).file_name(filename);
            if let Some(ct) = f
                .content_type
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                part = part.mime_str(ct).map_err(|e| {
                    SendError::Client(format!("invalid multipart content-type '{ct}': {e}"))
                })?;
            }
            form = form.part(f.key.clone(), part);
            file_n += 1;
        } else {
            form = form.text(f.key.clone(), f.value.clone());
            text_n += 1;
        }
    }
    log.push(format!(
        "body: form-data text={text_n} files={file_n} skipped (no file chosen)={no_file}"
    ));
    Ok(Some(form))
}

fn method_from(m: HttpMethod) -> reqwest::Method {
    match m {
        HttpMethod::Get => reqwest::Method::GET,
        HttpMethod::Post => reqwest::Method::POST,
        HttpMethod::Put => reqwest::Method::PUT,
        HttpMethod::Patch => reqwest::Method::PATCH,
        HttpMethod::Delete => reqwest::Method::DELETE,
        HttpMethod::Head => reqwest::Method::HEAD,
        HttpMethod::Options => reqwest::Method::OPTIONS,
    }
}

/// Full send pipeline (blocking — call from worker thread / spawn_blocking).
///
/// Mutates `ctx` in place so `blitz.environment` / `blitz.collectionVariables` / globals
/// side-effects from scripts are visible to the caller (Postman semantics).
#[cfg(test)]
pub fn send_request(draft: &RequestDraft, ctx: &mut VariableContext) -> SendResult {
    send_request_with_options(draft, ctx, SendOptions::default())
}

pub fn send_request_with_options(
    draft: &RequestDraft,
    ctx: &mut VariableContext,
    mut opts: SendOptions<'_>,
) -> SendResult {
    let mut log = Vec::new();
    let mut console = Vec::new();

    let secrets_owned;
    let secrets_ref: Option<&dyn SecretsStore> = match opts.secrets_store {
        Some(s) => Some(s),
        None => {
            secrets_owned = secrets::open_default_store();
            Some(secrets_owned.as_ref())
        }
    };

    let mut extras = SandboxExtras {
        vault: ctx.vault.entries.clone(),
        cookies: opts
            .cookie_jar
            .as_ref()
            .map(|j| {
                j.cookies
                    .iter()
                    .map(|c| (c.name.clone(), c.value.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        request_url: draft.url.clone(),
        request_method: draft.method.as_str().into(),
        request_headers: draft
            .headers
            .iter()
            .filter(|h| h.enabled && !h.key.is_empty())
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect(),
        request_body_mode: body_mode_label(draft.body_mode).into(),
        request_body_raw: draft.body.clone(),
        iteration_data_json: opts
            .iteration_data_json
            .unwrap_or("{}")
            .to_string(),
        request_name: draft.name.clone(),
        event_name: "prerequest".into(),
        iteration: opts.iteration as u32,
    };

    let mut mutations = ScriptMutations::default();

    // 1. Pre-request: collection → folder → request
    let mut apply_exec = |exec: crate::core::SandboxExecution| {
        if let Some(h) = opts.execution.as_mut() {
            if exec.skip_request {
                h.skip_request = true;
            }
            if exec.next_request.is_some() {
                h.next_request = exec.next_request;
            }
        }
    };
    // First script that throws; the runner reports the request as ERROR.
    let mut script_error: Option<String> = None;
    for (i, script) in opts.inherited_pre.iter().enumerate() {
        let pre = run_script_ex(
            script,
            &format!("pre-request/inherited-{i}"),
            ctx,
            None,
            &extras,
        );
        log.extend(pre.messages.iter().cloned());
        console.extend(pre.messages.iter().cloned());
        if let Some(err) = pre.error.clone() {
            script_error.get_or_insert(err.clone());
            log.push(err);
        }
        apply_exec(pre.execution.clone());
        absorb_script_side_effects(
            &pre,
            &mut extras,
            &mut mutations,
            opts.cookie_jar.as_deref_mut(),
            &draft.url,
        );
    }
    let pre = run_script_ex(
        &draft.pre_request_script,
        "pre-request",
        ctx,
        None,
        &extras,
    );
    log.extend(pre.messages.iter().cloned());
    console.extend(pre.messages.iter().cloned());
    if let Some(err) = pre.error.clone() {
        script_error.get_or_insert(err.clone());
        log.push(err);
    }
    apply_exec(pre.execution.clone());
    absorb_script_side_effects(
        &pre,
        &mut extras,
        &mut mutations,
        opts.cookie_jar.as_deref_mut(),
        &draft.url,
    );
    if opts
        .execution
        .as_ref()
        .map(|e| e.skip_request)
        .unwrap_or(false)
    {
        log.push("execution: skipRequest — aborting send".into());
        return Ok(ResponseView {
            status: 0,
            status_text: "SKIPPED".into(),
            headers: vec![],
            body: String::new(),
            elapsed_ms: 0,
            error: None,
            pipeline_log: log.clone(),
            console_messages: console,
            test_results: vec![],
            resolved_url: String::new(),
            timing: TimingBreakdown::default(),
            visualizer_html: String::new(),
            sent_headers: vec![],
            sent_body: None,
            script_error: None,
        });
    }

    // 2. Inherit auth before {{…}} resolution so collection/folder token templates resolve.
    let mut draft_for_send = draft.clone();
    if let Some(u) = mutations.url_override {
        draft_for_send.url = u;
        log.push("scripts: applied request.url override".into());
    }
    if let Some(b) = mutations.body_raw_override {
        draft_for_send.body = b;
        log.push("scripts: applied request.body override".into());
    }
    resolve_inherit_auth(
        &mut draft_for_send,
        opts.ancestor_auth,
        opts.collection_auth,
        &mut log,
    );

    // 2a. Variable + vault resolution
    let mut resolved = resolve_draft(&draft_for_send, ctx, secrets_ref);
    log.push("vars: resolved {{…}} / {{vault:…}}".into());

    // 2b. Headers from blitz.request.headers.remove / upsert (pre-request scripts)
    if !mutations.header_removals.is_empty() {
        apply_request_header_removals(&mut resolved, &mutations.header_removals);
        log.push(format!(
            "scripts: applied {} request header removal(s)",
            mutations.header_removals.len()
        ));
    }
    if !mutations.header_upserts.is_empty() {
        apply_request_header_upserts(&mut resolved, &mutations.header_upserts);
        log.push(format!(
            "scripts: applied {} request header upsert(s)",
            mutations.header_upserts.len()
        ));
    }

    // 2c. secret:// in auth
    if auth_has_secret_refs(&resolved) {
        if let Some(store) = secrets_ref {
            resolve_auth_secrets(&mut resolved, store, &mut log);
        }
    }

    // 3. Build URL with params & prepare body before signing auth (SigV4/OAuth1/Hawk/EdgeGrid)
    let url = build_url(&resolved)?;
    ensure_absolute_http_url(&url, &draft.url)?;
    resolved.url = url.clone();
    resolved.params.clear();

    // 3a. Raw JSON: strip // comments (Hakki scratchpads) + Content-Type
    if let Err(e) = prepare_raw_body_for_send(&mut resolved, &mut log) {
        log.push(format!("body: {e}"));
    }

    // 4. Body prep
    let use_formdata = resolved.body_mode == BodyMode::FormData;
    let mut body_bytes: Option<Vec<u8>> = None;
    match resolved.body_mode {
        BodyMode::None | BodyMode::FormData => {}
        BodyMode::Raw => {
            if !resolved.body.is_empty() {
                body_bytes = Some(resolved.body.as_bytes().to_vec());
            }
        }
        BodyMode::Graphql => {
            let vars: serde_json::Value =
                serde_json::from_str(if resolved.graphql_variables.trim().is_empty() {
                    "{}"
                } else {
                    &resolved.graphql_variables
                })
                .unwrap_or(serde_json::json!({}));
            let payload = serde_json::json!({
                "query": resolved.graphql_query,
                "variables": vars,
            });
            if !has_header(&resolved, "Content-Type") {
                resolved
                    .headers
                    .push(KeyValue::new("Content-Type", "application/json"));
            }
            let payload_str = payload.to_string();
            resolved.body = payload_str.clone();
            body_bytes = Some(payload_str.into_bytes());
            if matches!(resolved.method, HttpMethod::Get) {
                resolved.method = HttpMethod::Post;
            }
            log.push("body: graphql JSON".into());
        }
        BodyMode::Urlencoded => {
            let encoded = build_urlencoded_body(&resolved.body_urlencoded);
            if !encoded.is_empty() {
                if !has_header(&resolved, "Content-Type") {
                    resolved.headers.push(KeyValue::new(
                        "Content-Type",
                        "application/x-www-form-urlencoded",
                    ));
                }
                resolved.body = encoded.clone();
                body_bytes = Some(encoded.into_bytes());
                log.push("body: urlencoded".into());
            }
        }
        BodyMode::Binary => {
            let path_str = resolved.binary_path.trim();
            if path_str.is_empty() {
                log.push("body: binary skipped (empty path)".into());
            } else {
                let (resolved_path, bytes) =
                    read_body_file(opts.workspace_root, path_str, "the binary body")?;
                log.push(format!("body: binary {} bytes from {}", bytes.len(), resolved_path.display()));
                body_bytes = Some(bytes);
                if !has_header(&resolved, "Content-Type") {
                    resolved.headers.push(KeyValue::new(
                        "Content-Type",
                        "application/octet-stream",
                    ));
                }
            }
        }
    }

    // 4a. Auth inject (except Digest) — signs resolved.url (with query) and prepared resolved.body
    inject_auth(&mut resolved, &mut log);

    // 4b. Postman Runtime system headers (Accept, UA, Cache-Control, …)
    inject_postman_system_headers(&mut resolved, &mut log);

    // 4c. Cookies
    let (host, path) = parse_host_path(&url);
    if let Some(jar) = opts.cookie_jar.as_deref() {
        if let Some(cookie_hdr) = jar.header_for(&host, &path) {
            if !has_header(&resolved, "Cookie") {
                resolved
                    .headers
                    .push(KeyValue::new("Cookie", cookie_hdr));
                log.push("cookies: jar header attached".into());
            }
        }
    }

    // 4d. Content-Length for bodies if missing
    if !use_formdata {
        if let Some(b) = &body_bytes {
            if matches!(
                resolved.method,
                HttpMethod::Post | HttpMethod::Put | HttpMethod::Patch | HttpMethod::Delete
            ) && !has_header(&resolved, "Content-Length") {
                resolved.headers.push(KeyValue::new("Content-Length", b.len().to_string()));
                log.push(format!("headers: default Content-Length {}", b.len()));
            }
        }
    }

    // 5. HTTP client
    check_cancelled(&opts.cancel)?;
    let client = pooled_client(&resolved.settings, opts.app_settings, &mut log)?;
    let method = method_from(resolved.method);
    let headers = build_headers(&resolved)?;

    let mut sent_headers: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_string(),
                String::from_utf8_lossy(v.as_bytes()).to_string(),
            )
        })
        .collect();

    let sent_body: Option<String> = if use_formdata {
        let active_fields = resolved.body_formdata.iter().filter(|f| f.enabled).count();
        Some(format!("[multipart form-data: {active_fields} field(s)]"))
    } else if let Some(b) = &body_bytes {
        String::from_utf8(b.clone())
            .ok()
            .or_else(|| Some(format!("[binary body: {} bytes]", b.len())))
    } else {
        None
    };

    if let Some(sent) = opts.sent.as_deref_mut() {
        *sent = SentRequest {
            url: url.clone(),
            headers: sent_headers.clone(),
            body: sent_body.clone(),
        };
    }

    console.push(format!("→ {} {}", resolved.method.as_str(), url));

    let attach_body = |builder: reqwest::blocking::RequestBuilder,
                       form_fields: &[FormDataField],
                       bytes: &Option<Vec<u8>>,
                       log: &mut Vec<String>|
     -> Result<reqwest::blocking::RequestBuilder, SendError> {
        if use_formdata {
            if let Some(f) = build_formdata(form_fields, opts.workspace_root, log)? {
                return Ok(builder.multipart(f));
            }
        } else if let Some(b) = bytes {
            if matches!(
                resolved.method,
                HttpMethod::Post | HttpMethod::Put | HttpMethod::Patch | HttpMethod::Delete
            ) {
                return Ok(builder.body(b.clone()));
            }
        }
        Ok(builder)
    };

    let started = Instant::now();
    let ttfb_mark = Instant::now();
    let mut response = {
        let builder = client.request(method.clone(), &url).headers(headers.clone());
        let builder =
            attach_body(builder, &resolved.body_formdata, &body_bytes, &mut log)?;
        send_builder_cancelable(builder, &opts.cancel)?
    };
    let ttfb_ms = ttfb_mark.elapsed().as_millis();
    check_cancelled(&opts.cancel)?;

    // Digest challenge/response
    if resolved.auth.auth_type == AuthType::Digest && response.status().as_u16() == 401 {
        let www = response
            .headers()
            .get_all(reqwest::header::WWW_AUTHENTICATE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|s| s.to_ascii_lowercase().contains("digest"))
            .map(|s| s.to_string());

        if let Some(www) = www {
            let challenge = DigestChallenge::parse(&www)
                .ok_or_else(|| SendError::Digest("failed to parse WWW-Authenticate".into()))?;
            let uri = digest_uri(&url);
            let cnonce = format!("{:08x}", uuid::Uuid::new_v4().as_u128() as u32);
            let auth_val = build_digest_authorization(
                &challenge,
                &resolved.auth.username,
                &resolved.auth.password,
                resolved.method.as_str(),
                &uri,
                1,
                &cnonce,
            )
            .map_err(SendError::Digest)?;

            log.push("auth: digest Authorization built".into());
            let mut headers2 = headers;
            headers2.insert(
                reqwest::header::AUTHORIZATION,
                HeaderValue::from_str(&auth_val)
                    .map_err(|e| SendError::Header(format!("Authorization: {e}")))?,
            );

            sent_headers = headers2
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_string(),
                        String::from_utf8_lossy(v.as_bytes()).to_string(),
                    )
                })
                .collect();
            if let Some(sent) = opts.sent.as_deref_mut() {
                sent.headers = sent_headers.clone();
            }

            let builder = client.request(method, &url).headers(headers2);
            let builder =
                attach_body(builder, &resolved.body_formdata, &body_bytes, &mut log)?;
            response = send_builder_cancelable(builder, &opts.cancel)?;
            check_cancelled(&opts.cancel)?;
        } else {
            log.push("auth: digest 401 but no Digest WWW-Authenticate".into());
        }
    }

    let elapsed_ms = started.elapsed().as_millis();

    let status = response.status().as_u16();
    let status_text = response
        .status()
        .canonical_reason()
        .unwrap_or("")
        .to_string();
    let resp_headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();

    if let Some(jar) = opts.cookie_jar.as_mut() {
        let set_cookies: Vec<String> = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
            .collect();
        if !set_cookies.is_empty() {
            jar.store_from_set_cookie(&host, &set_cookies);
            log.push(format!("cookies: stored {} Set-Cookie", set_cookies.len()));
        }
    }

    let (raw_bytes, truncated, incomplete) = blocking_http_cancelable(&opts.cancel, move || {
        use std::io::Read;
        let mut buf = Vec::new();
        let mut reader = response.take(MAX_RESPONSE_BODY_BYTES + 1);
        let mut incomplete = false;
        if let Err(e) = reader.read_to_end(&mut buf) {
            incomplete = is_truncated_compression(&e);
            if !incomplete {
                return Ok(Err(format!(
                    "got HTTP {status}, but reading the response body failed: {}",
                    format_reqwest_error(&e)
                )));
            }
        }
        let is_truncated = buf.len() as u64 > MAX_RESPONSE_BODY_BYTES;
        if is_truncated {
            buf.truncate(MAX_RESPONSE_BODY_BYTES as usize);
        }
        Ok(Ok((buf, is_truncated, incomplete)))
    })?
    .map_err(SendError::Http)?;
    if incomplete {
        console.push("⚠️ The compressed response body ended early — it may be incomplete".into());
    }
    if truncated {
        log.push(format!(
            "response: payload exceeded {} MB limit — truncated",
            MAX_RESPONSE_BODY_BYTES / (1024 * 1024)
        ));
        console.push(format!(
            "⚠️ Response body exceeded {} MB limit — truncated to protect memory",
            MAX_RESPONSE_BODY_BYTES / (1024 * 1024)
        ));
    }
    check_cancelled(&opts.cancel)?;
    let body = finalize_response_body(&raw_bytes, &resp_headers, &mut log);
    let download_ms = started.elapsed().as_millis().saturating_sub(ttfb_ms);
    log.push(format!("http: {status} in {elapsed_ms}ms"));
    console.push(format!(
        "← {status} {status_text} ({elapsed_ms} ms, {} bytes)",
        body.len()
    ));

    // Approximate timing waterfall (reqwest blocking lacks fine DNS/connect hooks).
    let timing = TimingBreakdown {
        dns_ms: (ttfb_ms / 10).min(30),
        connect_ms: (ttfb_ms / 5).min(80),
        tls_ms: if url.starts_with("https") {
            (ttfb_ms / 4).min(100)
        } else {
            0
        },
        ttfb_ms,
        download_ms,
        total_ms: elapsed_ms,
    };

    // 6. Post-response / tests: declarative captures → request → folder → collection
    check_cancelled(&opts.cancel)?;
    if !draft.captures.is_empty() {
        let capture_logs = crate::core::apply_captures(&draft.captures, &body, &resp_headers, ctx);
        for line in capture_logs {
            log.push(line.clone());
            console.push(line);
        }
    }
    let assertion_script = crate::core::assertions_to_script(&draft.assertions);
    let has_post_scripts = !assertion_script.is_empty()
        || !draft.test_script.trim().is_empty()
        || opts.inherited_post.iter().any(|s| !s.trim().is_empty());

    let mut test_results: Vec<TestResult> = Vec::new();
    let mut visualizer_html = String::new();
    if has_post_scripts {
        extras.request_url = resolved.url.clone();
        extras.request_method = resolved.method.as_str().into();
        extras.request_headers = resolved
            .headers
            .iter()
            .filter(|h| h.enabled && !h.key.is_empty())
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect();
        extras.request_body_raw = resolved.body.clone();
        let sandbox_resp = SandboxResponse {
            status,
            status_text: status_text.clone(),
            body: body.clone(),
            headers: resp_headers.clone(),
            response_time: elapsed_ms as u64,
        };
        extras.event_name = "test".into();
        extras.vault = ctx.vault.entries.clone();
        let mut run_post = |script: &str, phase: &str| {
            let tests = run_script_ex(script, phase, ctx, Some(&sandbox_resp), &extras);
            log.extend(tests.messages.iter().cloned());
            console.extend(tests.messages.iter().cloned());
            if let Some(err) = tests.error {
                script_error.get_or_insert(err.clone());
                log.push(err);
            }
            test_results.extend(tests.tests);
            if !tests.visualizer_html.is_empty() {
                visualizer_html = tests.visualizer_html;
            }
            if let Some(h) = opts.execution.as_mut() {
                if tests.execution.skip_request {
                    h.skip_request = true;
                }
                if tests.execution.next_request.is_some() {
                    h.next_request = tests.execution.next_request;
                }
            }
        };
        if !assertion_script.is_empty() {
            run_post(&assertion_script, "assertions");
        }
        run_post(&draft.test_script, "tests");
        for (i, script) in opts.inherited_post.iter().enumerate() {
            run_post(script, &format!("tests/inherited-{i}"));
        }
    }

    // Fallback visualizer: raw HTML response (avoid 50MB lowercase allocation; cap at 512 KiB)
    if visualizer_html.is_empty() && body.len() <= 512 * 1024 {
        let head: String = body
            .trim_start()
            .chars()
            .take(32)
            .collect::<String>()
            .to_ascii_lowercase();
        if head.starts_with("<!doctype html") || head.starts_with("<html") {
            visualizer_html = body.clone();
        }
    }

    Ok(ResponseView {
        status,
        status_text,
        headers: resp_headers,
        body,
        elapsed_ms,
        error: None,
        pipeline_log: log,
        console_messages: console,
        test_results,
        resolved_url: url,
        timing,
        visualizer_html,
        sent_headers,
        sent_body,
        script_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{service_name, InMemorySecrets, SecretsStore, DEFAULT_ACCOUNT};

    #[test]
    fn resolve_auth_secret_refs_from_memory_store() {
        let store = InMemorySecrets::default();
        store
            .set(&service_name("local"), DEFAULT_ACCOUNT, "vault-token")
            .unwrap();

        let mut draft = RequestDraft::default();
        draft.auth.auth_type = AuthType::Bearer;
        draft.auth.token = "secret://local".into();

        let mut log = Vec::new();
        resolve_auth_secrets(&mut draft, &store, &mut log);

        assert_eq!(draft.auth.token, "vault-token");
        assert!(log.iter().any(|l| l.contains("resolved auth.token")));
    }

    #[test]
    fn inherit_auth_from_collection() {
        let mut draft = RequestDraft::default();
        draft.auth.auth_type = AuthType::Inherit;
        let col = AuthConfig {
            auth_type: AuthType::Bearer,
            token: "col-tok".into(),
            ..Default::default()
        };
        let mut log = Vec::new();
        resolve_inherit_auth(&mut draft, None, Some(&col), &mut log);
        assert_eq!(draft.auth.auth_type, AuthType::Bearer);
        assert_eq!(draft.auth.token, "col-tok");

        // Test folder ancestor auth overrides collection
        let mut draft2 = RequestDraft::default();
        draft2.auth.auth_type = AuthType::Inherit;
        let folder_auth = AuthConfig {
            auth_type: AuthType::ApiKey,
            api_key_header: "X-Folder-Key".into(),
            token: "f-123".into(),
            ..Default::default()
        };
        let mut log2 = Vec::new();
        resolve_inherit_auth(&mut draft2, Some((&folder_auth, "folder 'V1'")), Some(&col), &mut log2);
        assert_eq!(draft2.auth.auth_type, AuthType::ApiKey);
        assert_eq!(draft2.auth.api_key_header, "X-Folder-Key");
        assert_eq!(draft2.auth.token, "f-123");
        assert!(log2.iter().any(|l| l.contains("folder 'V1'")));
    }

    #[test]
    fn pooled_client_reuses_same_settings() {
        let settings = RequestSettings::default();
        let mut first = Vec::new();
        let mut second = Vec::new();
        pooled_client(&settings, None, &mut first).expect("first client");
        pooled_client(&settings, None, &mut second).expect("second client");
        assert!(
            second.iter().any(|l| l.contains("reused pooled client")),
            "{second:?}"
        );
    }

    #[test]
    fn inherit_auth_resolves_collection_var_templates() {
        use crate::core::VariableContext;

        let mut draft = RequestDraft::default();
        draft.auth.auth_type = AuthType::Inherit;
        let col_auth = AuthConfig {
            auth_type: AuthType::Bearer,
            token: "{{apiToken}}".into(),
            ..Default::default()
        };
        let mut draft_with_auth = draft.clone();
        let mut log = Vec::new();
        resolve_inherit_auth(&mut draft_with_auth, None, Some(&col_auth), &mut log);

        let mut ctx = VariableContext::default();
        ctx.environment.insert("apiToken".into(), "resolved-bearer".into());
        let resolved = resolve_draft(&draft_with_auth, &ctx, None);
        assert_eq!(resolved.auth.auth_type, AuthType::Bearer);
        assert_eq!(resolved.auth.token, "resolved-bearer");
    }

    #[test]
    fn urlencoded_body_builder() {
        let rows = vec![KeyValue::new("a", "1"), KeyValue::new("b", "x y")];
        let s = build_urlencoded_body(&rows);
        assert_eq!(s, "a=1&b=x%20y");
    }

    #[test]
    fn formdata_builds_text_fields() {
        let mut log = Vec::new();
        let fields = vec![
            FormDataField::text("name", "alice"),
            FormDataField {
                key: "f".into(),
                value: String::new(),
                enabled: true,
                is_file: true,
                content_type: None,
            },
        ];
        let form = build_formdata(&fields, None, &mut log).unwrap();
        assert!(form.is_some());
        assert!(log.iter().any(|l| l.contains("text=1 files=0")), "{log:?}");
    }

    #[test]
    fn missing_body_file_fails_the_send() {
        let file = FormDataField {
            key: "doc".into(),
            value: "assets/payloads/nope.xlsx".into(),
            enabled: true,
            is_file: true,
            content_type: None,
        };
        for body_mode in [BodyMode::FormData, BodyMode::Binary] {
            let draft = RequestDraft {
                method: HttpMethod::Post,
                url: "http://127.0.0.1:1/".into(),
                body_mode,
                body_formdata: vec![file.clone()],
                binary_path: file.value.clone(),
                ..Default::default()
            };
            let err = send_request_with_options(
                &draft,
                &mut VariableContext::default(),
                SendOptions::default(),
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains("nope.xlsx") && err.contains("not sent"), "{err}");
        }
    }

    #[test]
    fn cancel_flag_aborts_before_http() {
        let flag = Arc::new(AtomicBool::new(true));
        let draft = RequestDraft {
            url: "https://example.invalid/slow".into(),
            ..Default::default()
        };
        let mut ctx = VariableContext::default();
        let err = send_request_with_options(
            &draft,
            &mut ctx,
            SendOptions {
                cancel: Some(flag),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, SendError::Cancelled));
    }

    #[test]
    fn blocking_http_cancelable_returns_cancelled() {
        let flag = Arc::new(AtomicBool::new(false));
        let flag2 = flag.clone();
        let handle = thread::spawn(move || {
            blocking_http_cancelable(&Some(flag2), || {
                thread::sleep(Duration::from_secs(30));
                Ok("done".to_string())
            })
        });
        thread::sleep(Duration::from_millis(80));
        flag.store(true, Ordering::SeqCst);
        let err = handle.join().unwrap().unwrap_err();
        assert!(matches!(err, SendError::Cancelled));
    }

    #[test]
    fn ensure_url_rejects_unresolved_templates() {
        let err =
            ensure_absolute_http_url("{{endpoint_rcell_auth}}/auth/login", "{{endpoint_rcell_auth}}/auth/login")
                .unwrap_err();
        match err {
            SendError::InvalidUrl(msg) => {
                assert!(msg.contains("unresolved template"), "{msg}");
                assert!(msg.contains("endpoint_rcell_auth"), "{msg}");
            }
            other => panic!("expected InvalidUrl, got {other}"),
        }
    }

    #[test]
    fn ensure_url_rejects_path_only_after_empty_var() {
        let err = ensure_absolute_http_url(
            "/auth/login",
            "{{endpoint_rcell_auth}}/auth/login",
        )
        .unwrap_err();
        match err {
            SendError::InvalidUrl(msg) => {
                assert!(msg.contains("not an absolute"), "{msg}");
                assert!(msg.contains("endpoint_rcell_auth"), "{msg}");
            }
            other => panic!("expected InvalidUrl, got {other}"),
        }
    }

    #[test]
    fn ensure_url_accepts_https() {
        ensure_absolute_http_url("https://httpbin.org/get", "https://httpbin.org/get").unwrap();
    }

    #[test]
    fn format_reqwest_error_includes_source_chain() {
        let err = reqwest::blocking::Client::new()
            .get("{{endpoint}}/x")
            .build()
            .unwrap_err();
        let msg = format_reqwest_error(&err);
        assert!(msg.contains("builder error"), "{msg}");
        assert!(
            msg.contains("relative URL") || msg.contains("without a base"),
            "{msg}"
        );
    }

    #[test]
    fn body_read_error_names_status_and_cause() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = sock.read(&mut [0u8; 4096]);
            // Promises 50 bytes, sends 7, then closes.
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n{\"a\":1}").unwrap();
        });
        // The error still comes with what was sent: variables filled in, Auth tab applied.
        let mut draft = RequestDraft { url: "{{base}}".into(), ..Default::default() };
        draft.auth.auth_type = AuthType::Bearer;
        draft.auth.token = "{{tok}}".into();
        let mut ctx = VariableContext::default();
        ctx.global.insert("base".into(), url.clone());
        ctx.global.insert("tok".into(), "fresh".into());
        let mut sent = SentRequest::default();
        let opts = SendOptions { sent: Some(&mut sent), ..Default::default() };
        let err = send_request_with_options(&draft, &mut ctx, opts).unwrap_err();
        server.join().unwrap();
        assert_eq!(sent.url, url);
        assert!(sent.headers.contains(&("authorization".into(), "Bearer fresh".into())), "{sent:?}");
        let msg = err.to_string();
        assert!(msg.contains("HTTP 200"), "{msg}");
        assert!(msg.contains("end of file"), "{msg}");
    }

    #[test]
    fn truncated_gzip_body_keeps_the_response() {
        use std::io::{Read, Write};
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(b"{\"error\":\"Unauthorized\"}").unwrap();
        let gz = gz.finish().unwrap();
        let cut = gz[..gz.len() - 8].to_vec();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = sock.read(&mut [0u8; 4096]);
            let head = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
                cut.len()
            );
            sock.write_all(head.as_bytes()).unwrap();
            sock.write_all(&cut).unwrap();
        });
        let draft = RequestDraft { url, ..Default::default() };
        let mut ctx = VariableContext::default();
        let out = send_request_with_options(&draft, &mut ctx, SendOptions::default()).unwrap();
        server.join().unwrap();
        assert_eq!(out.status, 401);
        assert!(out.body.contains("Unauthorized"), "{}", out.body);
    }

    #[test]
    fn build_client_custom_proxy_empty_does_not_fail() {
        let settings = RequestSettings::default();
        let app = AppSettings {
            proxy: ProxySettings {
                mode: ProxyMode::Custom,
                host_port: String::new(),
            },
            ..Default::default()
        };
        let mut log = Vec::new();
        build_client(&settings, Some(&app), &mut log).expect("empty custom proxy must build");
        assert!(log.iter().any(|l| l.contains("custom empty")));
    }

    #[test]
    fn auth_tab_replaces_typed_authorization_header() {
        let mut draft = RequestDraft::default();
        draft.headers = vec![
            KeyValue::new("authorization", "Bearer stale"),
            KeyValue::new("X-Keep", "1"),
        ];
        draft.auth.auth_type = AuthType::Bearer;
        // No token yet: the typed header stays.
        inject_auth(&mut draft, &mut Vec::new());
        assert_eq!(draft.headers.len(), 2);

        draft.auth.token = "fresh".into();
        inject_auth(&mut draft, &mut Vec::new());
        let got: Vec<_> = draft.headers.iter().map(|h| (h.key.as_str(), h.value.as_str())).collect();
        assert_eq!(got, [("X-Keep", "1"), ("Authorization", "Bearer fresh")]);
    }

    #[test]
    fn build_client_missing_cert_path_skips_not_fails() {
        let settings = RequestSettings::default();
        let app = AppSettings {
            client_cert: ClientCertSettings {
                enabled: true,
                cert_path: "/tmp/blitz-missing-cert.pem".into(),
                passphrase: String::new(),
            },
            ..Default::default()
        };
        let mut log = Vec::new();
        build_client(&settings, Some(&app), &mut log).expect("missing cert must not fail builder");
        assert!(log.iter().any(|l| l.contains("path missing") || l.contains("skipped")));
    }

    #[test]
    fn send_unresolved_url_surfaces_invalid_url_not_builder() {
        let draft = RequestDraft {
            url: "{{endpoint_rcell_auth}}/auth/login".into(),
            ..Default::default()
        };
        let mut ctx = VariableContext::default();
        let err = send_request(&draft, &mut ctx).unwrap_err();
        let msg = err.to_string();
        assert!(
            matches!(err, SendError::InvalidUrl(_)),
            "got {err:?} / {msg}"
        );
        // Missing var → "" → "/auth/login"; message must keep raw template hint.
        assert!(msg.contains("endpoint_rcell_auth") || msg.contains("not an absolute"), "{msg}");
        assert!(!msg.contains("HTTP client error: builder error"), "{msg}");
    }

    #[test]
    fn build_headers_skips_matching_host_to_prevent_redirect_loops() {
        let mut draft = RequestDraft {
            url: "https://facebook.com/".into(),
            ..Default::default()
        };
        draft.headers.push(KeyValue::new("Host", "facebook.com"));
        draft.headers.push(KeyValue::new("X-Custom", "val"));

        let headers = build_headers(&draft).unwrap();
        // Matching host is skipped so hyper manages dynamic host across redirects (e.g. to www.facebook.com)
        assert!(!headers.contains_key("host"));
        assert_eq!(headers.get("x-custom").unwrap(), "val");

        // Custom override host (e.g. virtual host / IP routing) IS preserved
        let mut custom_draft = RequestDraft {
            url: "http://127.0.0.1:8080/".into(),
            ..Default::default()
        };
        custom_draft.headers.push(KeyValue::new("Host", "internal.api.local"));
        let custom_headers = build_headers(&custom_draft).unwrap();
        assert_eq!(custom_headers.get("host").unwrap(), "internal.api.local");
    }

    #[test]
    fn build_headers_sanitizes_crlf_and_whitespace() {
        let mut draft = RequestDraft::default();
        draft.headers.push(KeyValue::new("  X-Token  ", "Bearer secret\r\nInjected: evil\n"));
        let headers = build_headers(&draft).unwrap();
        assert_eq!(
            headers.get("x-token").unwrap(),
            "Bearer secretInjected: evil"
        );
    }

    #[test]
    fn build_url_fragment_and_delimiter_precision() {
        // 1. Fragment preserved after query params
        let mut d1 = RequestDraft {
            url: "https://api.com/items#details".into(),
            ..Default::default()
        };
        d1.params.push(KeyValue::new("page", "2"));
        assert_eq!(build_url(&d1).unwrap(), "https://api.com/items?page=2#details");

        // 2. Trailing question mark does not duplicate with `?&`
        let mut d2 = RequestDraft {
            url: "https://api.com/items?".into(),
            ..Default::default()
        };
        d2.params.push(KeyValue::new("limit", "10"));
        assert_eq!(build_url(&d2).unwrap(), "https://api.com/items?limit=10");

        // 3. Trailing ampersand does not duplicate with `&&`
        let mut d3 = RequestDraft {
            url: "https://api.com/items?sort=desc&".into(),
            ..Default::default()
        };
        d3.params.push(KeyValue::new("limit", "10"));
        assert_eq!(build_url(&d3).unwrap(), "https://api.com/items?sort=desc&limit=10");
    }

    #[test]
    fn build_url_deduplicates_synced_query_params() {
        // 1. UI-synced URL + matching params row -> sent once (GitHub issue #6)
        let d1 = RequestDraft {
            url: "https://example.com/api/endpoint/?test_random_param_name_unique=123".into(),
            params: vec![KeyValue::new("test_random_param_name_unique", "123")],
            ..Default::default()
        };
        assert_eq!(
            build_url(&d1).unwrap(),
            "https://example.com/api/endpoint/?test_random_param_name_unique=123"
        );

        // 2. Intentional multi-value keys in both URL and params -> preserved, not doubled
        let d2 = RequestDraft {
            url: "https://api.com/items?tag=a&tag=b".into(),
            params: vec![KeyValue::new("tag", "a"), KeyValue::new("tag", "b")],
            ..Default::default()
        };
        assert_eq!(build_url(&d2).unwrap(), "https://api.com/items?tag=a&tag=b");

        // 3. Disabled param removed when URL still carried it; all disabled strips query string
        let d3 = RequestDraft {
            url: "https://api.com/items?a=1&b=2".into(),
            params: vec![
                KeyValue::new("a", "1"),
                KeyValue {
                    key: "b".into(),
                    value: "2".into(),
                    enabled: false,
                },
            ],
            ..Default::default()
        };
        assert_eq!(build_url(&d3).unwrap(), "https://api.com/items?a=1");

        let d3_none = RequestDraft {
            url: "https://api.com/items?a=1".into(),
            params: vec![KeyValue {
                key: "a".into(),
                value: "1".into(),
                enabled: false,
            }],
            ..Default::default()
        };
        assert_eq!(build_url(&d3_none).unwrap(), "https://api.com/items");

        // 4. Partial overlap: URL has untracked param + tracked param -> keeps untracked, avoids dup
        let d4 = RequestDraft {
            url: "https://api.com/items?sort=desc&limit=10".into(),
            params: vec![KeyValue::new("limit", "10"), KeyValue::new("page", "2")],
            ..Default::default()
        };
        assert_eq!(
            build_url(&d4).unwrap(),
            "https://api.com/items?sort=desc&limit=10&page=2"
        );

        // 5. Fragment + synced param -> fragment preserved, param sent once
        let d5 = RequestDraft {
            url: "https://api.com/items?a=1#sec".into(),
            params: vec![KeyValue::new("a", "1")],
            ..Default::default()
        };
        assert_eq!(build_url(&d5).unwrap(), "https://api.com/items?a=1#sec");
    }

    #[test]
    fn end_to_end_pre_and_post_scripts_mutate_and_verify_http_request() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test server");
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).expect("read req");
            let req_str = String::from_utf8_lossy(&buf[..n]).to_string();

            let resp_body = r#"{"meta":{"ok":true},"token":"tok_e2e_999"}"#;
            let resp = format!(
                "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nX-Server: blitz-test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            stream.write_all(resp.as_bytes()).expect("write resp");
            req_str
        });

        let mut draft = RequestDraft {
            name: "E2E Script Test".into(),
            method: HttpMethod::Post,
            url: format!("http://{addr}/v1/items"),
            body_mode: BodyMode::Raw,
            body: r#"{"placeholder":true}"#.into(),
            pre_request_script: r#"
                pm.environment.set("uname", "neo");
                pm.request.headers.remove("X-Remove-Me");
                const sig = CryptoJS.HmacSHA256("payload", "secret").toString(CryptoJS.enc.Hex);
                pm.request.headers.upsert({ key: "X-Signed", value: sig });
                pm.request.url.addQueryParams({ role: "admin" });
                pm.request.body.update('{"user":"{{uname}}"}');
            "#
            .into(),
            test_script: r#"
                pm.test("e2e assertions", function () {
                    pm.response.to.be.ok;
                    pm.response.to.have.status(201);
                    pm.response.to.have.header("x-server", "blitz-test");
                    const json = pm.response.json();
                    pm.expect(json).to.have.nested.property("meta.ok", true);
                    pm.environment.set("session_token", json.token);
                });
            "#
            .into(),
            ..Default::default()
        };
        draft.headers.push(KeyValue::new("X-Remove-Me", "secret-leak"));
        draft.headers.push(KeyValue::new("X-Keep", "stay"));

        let mut ctx = VariableContext::default();
        let res = send_request(&draft, &mut ctx).expect("send ok");
        let raw_req = server.join().expect("server join");

        assert!(raw_req.starts_with("POST /v1/items?role=admin HTTP/1.1"), "{raw_req}");
        let lower_req = raw_req.to_ascii_lowercase();
        assert!(!lower_req.contains("x-remove-me"), "removed header leaked: {raw_req}");
        assert!(lower_req.contains("x-signed:"), "missing signed header: {raw_req}");
        assert!(lower_req.contains("x-keep: stay"), "missing kept header: {raw_req}");
        assert!(raw_req.ends_with(r#"{"user":"neo"}"#), "body mismatch: {raw_req}");

        assert_eq!(res.status, 201, "log: {:?}", res.pipeline_log);
        assert_eq!(res.test_results.len(), 1);
        assert!(
            res.test_results[0].passed,
            "{}",
            res.test_results[0].message
        );
        assert_eq!(
            ctx.environment.get("session_token").map(String::as_str),
            Some("tok_e2e_999")
        );
    }

    #[test]
    fn post_script_sees_comment_stripped_and_resolved_request_body_and_headers() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
            stream.write_all(resp.as_bytes()).expect("write");
        });

        let mut draft = RequestDraft {
            method: HttpMethod::Post,
            url: format!("http://127.0.0.1:{port}/login"),
            body_mode: BodyMode::Raw,
            body: "{\n    \"phone\":\"{{msisdn}}\"\n    // scratch comment\n}".into(),
            test_script: r#"
                blitz.test("Barez", function () {
                    var headerPhone = blitz.request.headers.get("x-sub-msisdn");
                    var body = blitz.request.body.raw;
                    var bodyPhone = JSON.parse(body).phone;
                    blitz.expect(headerPhone).to.equal(bodyPhone);
                });
            "#
            .into(),
            ..Default::default()
        };
        draft.headers.push(KeyValue::new("x-sub-msisdn", "{{msisdn}}"));

        let mut ctx = VariableContext::default();
        ctx.environment.insert("msisdn".into(), "+9647771516197".into());
        let res = send_request(&draft, &mut ctx).expect("send ok");
        server.join().expect("server join");

        assert_eq!(res.test_results.len(), 1);
        assert!(
            res.test_results[0].passed,
            "{}",
            res.test_results[0].message
        );
    }
}
