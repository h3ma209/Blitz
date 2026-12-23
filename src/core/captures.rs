//! Declarative no-code response variable captures (auto-chaining).
//!
//! Each `Capture` rule extracts a value from a response body (JSONPath/dot-path),
//! header, or `Set-Cookie` header and stores it in `VariableContext.environment`
//! right after the response arrives — before post-response scripts run — so
//! downstream requests (standalone or in Collection Runner playlists) can
//! reference `{{userId}}`, `{{token}}`, etc. without writing JS.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::json_query::{query_json, scalar_or_compact_json};
use super::variables::VariableContext;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSource {
    #[default]
    Body,
    Header,
    Cookie,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capture {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Target variable name (without `{{ }}`), e.g. `userId`.
    #[serde(default)]
    pub var_name: String,
    #[serde(default)]
    pub source: CaptureSource,
    /// JSONPath/dot-path for `Body`, header name for `Header`, cookie name for `Cookie`.
    #[serde(default)]
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

impl Capture {
    pub fn new(var_name: impl Into<String>, source: CaptureSource, path: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            enabled: true,
            var_name: var_name.into().trim().to_string(),
            source,
            path: path.into().trim().to_string(),
            description: String::new(),
        }
    }
}

/// Insert a new capture rule or update an existing one with the same `var_name`.
/// Returns `true` when a new rule was added, `false` when an existing rule was updated.
pub fn upsert_capture(
    captures: &mut Vec<Capture>,
    var_name: &str,
    source: CaptureSource,
    path: &str,
) -> bool {
    let var = var_name.trim();
    let p = path.trim();
    if let Some(existing) = captures.iter_mut().find(|c| c.var_name == var) {
        existing.enabled = true;
        existing.source = source;
        existing.path = p.to_string();
        false
    } else {
        captures.push(Capture::new(var, source, p));
        true
    }
}

/// Extract a single capture value from a response body and headers.
pub fn extract_capture(
    capture: &Capture,
    body: &str,
    headers: &[(String, String)],
) -> Result<String, String> {
    let path = capture.path.trim();
    if path.is_empty() {
        return Err("empty capture path".into());
    }
    match capture.source {
        CaptureSource::Body => {
            let root: serde_json::Value =
                serde_json::from_str(body).map_err(|e| format!("response body is not JSON: {e}"))?;
            let normalized = path
                .strip_prefix("$.")
                .or_else(|| path.strip_prefix('$'))
                .unwrap_or(path);
            let val = query_json(&root, normalized)?;
            Ok(scalar_or_compact_json(&val))
        }
        CaptureSource::Header => {
            let target = path.to_ascii_lowercase();
            headers
                .iter()
                .find(|(k, _)| k.to_ascii_lowercase() == target)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| format!("header '{path}' not found"))
        }
        CaptureSource::Cookie => {
            for (k, v) in headers {
                if k.eq_ignore_ascii_case("set-cookie") {
                    if let Some(pair) = v.split(';').next() {
                        if let Some((name, val)) = pair.split_once('=') {
                            if name.trim() == path {
                                return Ok(val.trim().to_string());
                            }
                        }
                    }
                }
            }
            Err(format!("cookie '{path}' not found"))
        }
    }
}

/// Apply all enabled captures to `ctx.environment`, returning log lines describing results.
pub fn apply_captures(
    captures: &[Capture],
    body: &str,
    headers: &[(String, String)],
    ctx: &mut VariableContext,
) -> Vec<String> {
    let mut logs = Vec::new();
    for cap in captures {
        if !cap.enabled {
            continue;
        }
        let var = cap.var_name.trim();
        if var.is_empty() {
            continue;
        }
        match extract_capture(cap, body, headers) {
            Ok(val) => {
                let preview: String = val.chars().take(40).collect();
                let suffix = if val.chars().count() > 40 { "…" } else { "" };
                ctx.environment.insert(var.to_string(), val);
                logs.push(format!("capture: {{{{{var}}}}} ← {preview}{suffix}"));
            }
            Err(err) => {
                logs.push(format!("capture: {{{{{var}}}}} skipped ({err})"));
            }
        }
    }
    logs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_body_header_and_cookie() {
        let body = r#"{"data":{"id":42,"token":"abc-123"}}"#;
        let headers = vec![
            ("X-Request-Id".into(), "req-99".into()),
            ("Set-Cookie".into(), "sid=xyz789; Path=/; HttpOnly".into()),
        ];

        assert_eq!(
            extract_capture(&Capture::new("userId", CaptureSource::Body, "$.data.id"), body, &headers),
            Ok("42".into())
        );
        assert_eq!(
            extract_capture(&Capture::new("token", CaptureSource::Body, "data.token"), body, &headers),
            Ok("abc-123".into())
        );
        assert_eq!(
            extract_capture(&Capture::new("reqId", CaptureSource::Header, "x-request-id"), body, &headers),
            Ok("req-99".into())
        );
        assert_eq!(
            extract_capture(&Capture::new("sid", CaptureSource::Cookie, "sid"), body, &headers),
            Ok("xyz789".into())
        );
    }

    #[test]
    fn apply_captures_populates_environment_and_skips_disabled() {
        let body = r#"{"id":7,"secret":"nope"}"#;
        let mut disabled = Capture::new("secret", CaptureSource::Body, "secret");
        disabled.enabled = false;
        let captures = vec![
            Capture::new("userId", CaptureSource::Body, "id"),
            disabled,
            Capture::new("missing", CaptureSource::Body, "does.not.exist"),
        ];
        let mut ctx = VariableContext::default();
        let logs = apply_captures(&captures, body, &[], &mut ctx);
        assert_eq!(ctx.environment.get("userId").map(String::as_str), Some("7"));
        assert!(!ctx.environment.contains_key("secret"));
        assert!(!ctx.environment.contains_key("missing"));
        assert_eq!(logs.len(), 2);
    }

    #[test]
    fn upsert_capture_updates_existing_by_var_name() {
        let mut caps = Vec::new();
        assert!(upsert_capture(&mut caps, "userId", CaptureSource::Body, "id"));
        assert!(!upsert_capture(&mut caps, "userId", CaptureSource::Body, "data.id"));
        assert_eq!(caps.len(), 1);
        assert_eq!(caps[0].path, "data.id");
    }
}
