//! Deterministic, zero-LLM diagnostics and 1-click fixes for failed HTTP responses (4xx/5xx and transport errors).

use std::collections::HashSet;

use serde_json::Value;

use super::request::{AuthType, BodyMode, HttpMethod, KeyValue, RequestDraft, ResponseView};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagnosisFixAction {
    SetHeader { key: String, value: String },
    SwitchBodyModeJson,
    EnableBearerAuth,
    SwitchMethod(HttpMethod),
    AddBodyJsonKeys(Vec<String>),
    SwitchLocalhostHttp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosisFix {
    pub label: String,
    pub action: DiagnosisFixAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosisReport {
    pub summary: String,
    pub hints: Vec<String>,
    pub fixes: Vec<DiagnosisFix>,
}

fn find_header_ci<'a>(headers: &'a [KeyValue], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|kv| kv.enabled && kv.key.trim().eq_ignore_ascii_case(name))
        .map(|kv| kv.value.as_str())
}

fn find_resp_header_ci<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn collect_unresolved_vars(draft: &RequestDraft) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut scan = |s: &str| {
        let mut rest = s;
        while let Some(start) = rest.find("{{") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find("}}") {
                let name = after[..end].trim();
                if !name.is_empty() && seen.insert(name.to_string()) {
                    out.push(name.to_string());
                }
                rest = &after[end + 2..];
            } else {
                break;
            }
        }
    };
    scan(&draft.url);
    for kv in draft.headers.iter().filter(|kv| kv.enabled) {
        scan(&kv.value);
    }
    scan(&draft.body);
    out
}

fn extract_json_error_summary(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body.trim()).ok()?;
    for key in ["message", "error", "detail", "title", "error_description"] {
        if let Some(s) = v.get(key).and_then(|x| x.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.chars().take(180).collect());
            }
        }
    }
    if let Some(err_obj) = v.get("error").and_then(|x| x.as_object()) {
        if let Some(s) = err_obj.get("message").and_then(|x| x.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.chars().take(180).collect());
            }
        }
    }
    None
}

fn extract_missing_fields(body: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |f: &str| {
        let clean = f.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`');
        if !clean.is_empty()
            && clean.len() <= 48
            && clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && seen.insert(clean.to_string())
        {
            fields.push(clean.to_string());
        }
    };

    if let Ok(v) = serde_json::from_str::<Value>(body.trim()) {
        // FastAPI / Pydantic: {"detail": [{"loc": ["body", "email"], "msg": "Field required"}]}
        if let Some(arr) = v.get("detail").and_then(|d| d.as_array()) {
            for item in arr.iter().take(8) {
                if let Some(loc) = item.get("loc").and_then(|l| l.as_array()) {
                    if let Some(last) = loc.last().and_then(|x| x.as_str()) {
                        push(last);
                    }
                }
            }
        }
        // Express / Laravel / generic: {"errors": {"email": ["required"]}}
        if let Some(obj) = v.get("errors").and_then(|e| e.as_object()) {
            for k in obj.keys().take(8) {
                push(k);
            }
        }
    }

    // Text patterns: "missing field `email`", "'email' is required", "\"email\" is required"
    let lower = body.to_lowercase();
    let mut text_hits = 0usize;
    for needle in ["missing field ", "field ", "property "] {
        let mut idx = 0;
        while let Some(pos) = lower[idx..].find(needle) {
            let start = idx + pos + needle.len();
            let rest = &body[start..];
            if let Some(tok) = rest.split_whitespace().next() {
                if tok.starts_with('`') || tok.starts_with('\'') || tok.starts_with('"') {
                    push(tok);
                    text_hits += 1;
                }
            }
            idx = start;
            if text_hits >= 8 {
                break;
            }
        }
    }

    fields
}

fn parse_allow_methods(allow: &str) -> Vec<HttpMethod> {
    allow
        .split(',')
        .filter_map(|part| match part.trim().to_ascii_uppercase().as_str() {
            "GET" => Some(HttpMethod::Get),
            "POST" => Some(HttpMethod::Post),
            "PUT" => Some(HttpMethod::Put),
            "PATCH" => Some(HttpMethod::Patch),
            "DELETE" => Some(HttpMethod::Delete),
            "HEAD" => Some(HttpMethod::Head),
            "OPTIONS" => Some(HttpMethod::Options),
            _ => None,
        })
        .collect()
}

/// Analyze a failed HTTP response (status >= 400 or transport error) and emit
/// deterministic root-cause hints plus 1-click fixes.
pub fn diagnose_response(draft: &RequestDraft, resp: &ResponseView) -> Option<DiagnosisReport> {
    if resp.error.is_none() && resp.status < 400 {
        return None;
    }

    let mut hints = Vec::new();
    let mut fixes = Vec::new();

    if let Some(err) = resp.error.as_deref() {
        let err_l = err.to_lowercase();
        let summary = if err_l.contains("timed out") || err_l.contains("timeout") {
            hints.push("The server did not respond before the request timeout.".into());
            hints.push("Check if the endpoint is doing heavy work, or increase Request Timeout in Settings.".into());
            "Request timed out".into()
        } else if err_l.contains("connection refused") {
            hints.push("No process is accepting connections on the target host/port.".into());
            hints.push("Verify your local server is running and the port matches.".into());
            "Connection refused by target host".into()
        } else if (err_l.contains("tls") || err_l.contains("ssl") || err_l.contains("certificate"))
            && (draft.url.starts_with("https://localhost") || draft.url.starts_with("https://127.0.0.1"))
        {
            hints.push("TLS handshake failed against a local address (self-signed or plain HTTP server).".into());
            fixes.push(DiagnosisFix {
                label: "Switch https:// -> http:// (localhost)".into(),
                action: DiagnosisFixAction::SwitchLocalhostHttp,
            });
            "TLS/SSL error on localhost".into()
        } else if err_l.contains("dns") || err_l.contains("lookup") || err_l.contains("resolve") {
            let vars = collect_unresolved_vars(draft);
            if !vars.is_empty() {
                hints.push(format!("Unresolved variable(s) found: {}", vars.join(", ")));
            } else {
                hints.push("Hostname could not be resolved. Check spelling, VPN, or local /etc/hosts.".into());
            }
            "DNS / host resolution failed".into()
        } else {
            hints.push(err.to_string());
            "Transport error".into()
        };
        return Some(DiagnosisReport {
            summary,
            hints,
            fixes,
        });
    }

    let body_trimmed = draft.body.trim();
    let body_looks_json = (body_trimmed.starts_with('{') && body_trimmed.ends_with('}'))
        || (body_trimmed.starts_with('[') && body_trimmed.ends_with(']'));
    let has_content_type = find_header_ci(&draft.headers, "content-type").is_some();

    let summary = match resp.status {
        400 | 422 => {
            if let Some(msg) = extract_json_error_summary(&resp.body) {
                hints.push(format!("Server message: {msg}"));
            }
            if body_looks_json && !has_content_type {
                hints.push("Request body looks like JSON, but no Content-Type header is set.".into());
                fixes.push(DiagnosisFix {
                    label: "Set Content-Type: application/json".into(),
                    action: DiagnosisFixAction::SetHeader {
                        key: "Content-Type".into(),
                        value: "application/json".into(),
                    },
                });
            }
            if body_looks_json && draft.body_mode != BodyMode::Raw {
                fixes.push(DiagnosisFix {
                    label: "Switch Body Mode -> Raw (JSON)".into(),
                    action: DiagnosisFixAction::SwitchBodyModeJson,
                });
            }
            let missing = extract_missing_fields(&resp.body);
            if !missing.is_empty() {
                hints.push(format!("Validation mentioned field(s): {}", missing.join(", ")));
                fixes.push(DiagnosisFix {
                    label: format!("Add missing JSON keys ({})", missing.join(", ")),
                    action: DiagnosisFixAction::AddBodyJsonKeys(missing),
                });
            }
            format!("{} Validation / Bad Request", resp.status)
        }
        401 | 403 => {
            if let Some(www) = find_resp_header_ci(&resp.headers, "www-authenticate") {
                hints.push(format!("WWW-Authenticate: {www}"));
            }
            if let Some(msg) = extract_json_error_summary(&resp.body) {
                hints.push(format!("Server message: {msg}"));
            }
            let has_auth_hdr = find_header_ci(&draft.headers, "authorization").is_some()
                || find_header_ci(&draft.headers, "x-api-key").is_some();
            if matches!(draft.auth.auth_type, AuthType::NoAuth | AuthType::Inherit) && !has_auth_hdr {
                hints.push("No Auth configured and no Authorization / X-Api-Key header is present.".into());
                fixes.push(DiagnosisFix {
                    label: "Enable Bearer Token Auth".into(),
                    action: DiagnosisFixAction::EnableBearerAuth,
                });
            } else {
                hints.push("Credentials may be expired, missing required scopes, or using the wrong token prefix.".into());
            }
            if resp.status == 401 {
                "401 Unauthorized — authentication required or token invalid".into()
            } else {
                "403 Forbidden — insufficient permissions or blocked request".into()
            }
        }
        404 => {
            if draft.url.contains("//") && !draft.url.split("://").nth(1).unwrap_or("").is_empty() {
                let after_scheme = draft.url.split("://").nth(1).unwrap_or("");
                if after_scheme.contains("//") {
                    hints.push("URL path contains double slashes (`//`), which many routers reject.".into());
                }
            }
            let vars = collect_unresolved_vars(draft);
            if !vars.is_empty() {
                hints.push(format!(
                    "Check environment/collection variables: {}",
                    vars.join(", ")
                ));
            }
            if let Some(msg) = extract_json_error_summary(&resp.body) {
                hints.push(format!("Server message: {msg}"));
            } else {
                hints.push("Verify the route path, base URL, and HTTP method match your API.".into());
            }
            "404 Not Found — route or resource does not exist".into()
        }
        405 => {
            if let Some(allow) = find_resp_header_ci(&resp.headers, "allow") {
                hints.push(format!("Server Allow header: {allow}"));
                for m in parse_allow_methods(allow).into_iter().take(2) {
                    if m != draft.method {
                        fixes.push(DiagnosisFix {
                            label: format!("Switch Method -> {m}"),
                            action: DiagnosisFixAction::SwitchMethod(m),
                        });
                    }
                }
            } else {
                hints.push(format!("Method {} is not supported on this path.", draft.method));
            }
            "405 Method Not Allowed".into()
        }
        415 => {
            hints.push("Server rejected the request payload media type.".into());
            if !has_content_type {
                fixes.push(DiagnosisFix {
                    label: "Set Content-Type: application/json".into(),
                    action: DiagnosisFixAction::SetHeader {
                        key: "Content-Type".into(),
                        value: "application/json".into(),
                    },
                });
            }
            if draft.body_mode != BodyMode::Raw {
                fixes.push(DiagnosisFix {
                    label: "Switch Body Mode -> Raw (JSON)".into(),
                    action: DiagnosisFixAction::SwitchBodyModeJson,
                });
            }
            "415 Unsupported Media Type — missing or wrong Content-Type".into()
        }
        429 => {
            if let Some(retry) = find_resp_header_ci(&resp.headers, "retry-after") {
                hints.push(format!("Rate limited. Retry-After: {retry}s"));
            } else {
                hints.push("Rate limit exceeded; slow down requests or add delay in Collection Runner.".into());
            }
            "429 Too Many Requests".into()
        }
        500..=599 => {
            if let Some(msg) = extract_json_error_summary(&resp.body) {
                hints.push(format!("Server error: {msg}"));
            } else {
                hints.push("Upstream server failed while handling the request.".into());
            }
            format!("{} Server Error", resp.status)
        }
        s => format!("{s} Client Error"),
    };

    if hints.is_empty() {
        hints.push(format!("Received HTTP {} from {}", resp.status, draft.url));
    }

    Some(DiagnosisReport {
        summary,
        hints,
        fixes,
    })
}

/// Apply a `DiagnosisFixAction` directly to `draft` and return a short confirmation message.
pub fn apply_diagnosis_fix(draft: &mut RequestDraft, action: &DiagnosisFixAction) -> String {
    match action {
        DiagnosisFixAction::SetHeader { key, value } => {
            if let Some(existing) = draft
                .headers
                .iter_mut()
                .find(|kv| kv.key.trim().eq_ignore_ascii_case(key))
            {
                existing.value = value.clone();
                existing.enabled = true;
            } else {
                draft.headers.push(KeyValue::new(key, value));
            }
            format!("Set {key}: {value}")
        }
        DiagnosisFixAction::SwitchBodyModeJson => {
            draft.body_mode = BodyMode::Raw;
            "Switched body mode to Raw (JSON)".into()
        }
        DiagnosisFixAction::EnableBearerAuth => {
            draft.auth.auth_type = AuthType::Bearer;
            if draft.auth.token.trim().is_empty() {
                draft.auth.token = "{{token}}".into();
            }
            "Enabled Bearer auth ({{token}})".into()
        }
        DiagnosisFixAction::SwitchMethod(m) => {
            draft.method = *m;
            format!("Switched method to {m}")
        }
        DiagnosisFixAction::AddBodyJsonKeys(keys) => {
            let mut obj = match serde_json::from_str::<Value>(draft.body.trim()) {
                Ok(Value::Object(map)) => map,
                _ => serde_json::Map::new(),
            };
            for k in keys {
                obj.entry(k.clone()).or_insert_with(|| Value::String(String::new()));
            }
            if let Ok(pretty) = serde_json::to_string_pretty(&Value::Object(obj)) {
                draft.body = pretty;
            }
            draft.body_mode = BodyMode::Raw;
            format!("Added {} JSON field(s)", keys.len())
        }
        DiagnosisFixAction::SwitchLocalhostHttp => {
            if let Some(rest) = draft.url.strip_prefix("https://") {
                draft.url = format!("http://{rest}");
            }
            "Switched URL to http://".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_resp(status: u16, body: &str) -> ResponseView {
        ResponseView {
            status,
            status_text: String::new(),
            headers: Vec::new(),
            body: body.into(),
            elapsed_ms: 12,
            error: None,
            pipeline_log: Vec::new(),
            console_messages: Vec::new(),
            test_results: Vec::new(),
            resolved_url: String::new(),
            timing: Default::default(),
            visualizer_html: String::new(),
            sent_headers: Vec::new(),
            sent_body: None,
            script_error: None,
        }
    }

    #[test]
    fn ok_200_returns_none() {
        let draft = RequestDraft::default();
        let resp = empty_resp(200, "{}");
        assert!(diagnose_response(&draft, &resp).is_none());
    }

    #[test]
    fn diagnose_401_suggests_bearer_auth_and_applies_fix() {
        let mut draft = RequestDraft::default();
        let resp = empty_resp(401, r#"{"error":"missing token"}"#);
        let rep = diagnose_response(&draft, &resp).expect("should diagnose 401");
        assert!(rep.summary.contains("401"));
        assert!(rep.fixes.iter().any(|f| f.action == DiagnosisFixAction::EnableBearerAuth));
        apply_diagnosis_fix(&mut draft, &DiagnosisFixAction::EnableBearerAuth);
        assert_eq!(draft.auth.auth_type, AuthType::Bearer);
        assert_eq!(draft.auth.token, "{{token}}");
    }

    #[test]
    fn diagnose_422_extracts_missing_fields_and_adds_to_json_body() {
        let mut draft = RequestDraft {
            method: HttpMethod::Post,
            body_mode: BodyMode::Raw,
            body: r#"{"name": "ali"}"#.into(),
            ..Default::default()
        };
        let resp = empty_resp(
            422,
            r#"{"detail":[{"loc":["body","email"],"msg":"Field required"},{"loc":["body","phone"],"msg":"Field required"}]}"#,
        );
        let rep = diagnose_response(&draft, &resp).expect("should diagnose 422");
        let add_fix = rep
            .fixes
            .iter()
            .find(|f| matches!(f.action, DiagnosisFixAction::AddBodyJsonKeys(_)))
            .expect("should propose adding missing keys");
        apply_diagnosis_fix(&mut draft, &add_fix.action);
        assert!(draft.body.contains("\"email\""));
        assert!(draft.body.contains("\"phone\""));
        assert!(draft.body.contains("\"ali\""));
    }

    #[test]
    fn diagnose_405_reads_allow_header() {
        let draft = RequestDraft {
            method: HttpMethod::Get,
            ..Default::default()
        };
        let mut resp = empty_resp(405, "");
        resp.headers.push(("Allow".into(), "POST, OPTIONS".into()));
        let rep = diagnose_response(&draft, &resp).unwrap();
        assert!(rep
            .fixes
            .iter()
            .any(|f| f.action == DiagnosisFixAction::SwitchMethod(HttpMethod::Post)));
    }

    #[test]
    fn diagnose_tls_localhost_offers_http_switch() {
        let mut draft = RequestDraft {
            url: "https://localhost:8080/health".into(),
            ..Default::default()
        };
        let mut resp = empty_resp(0, "");
        resp.error = Some("TLS handshake failed: unknown issuer".into());
        let rep = diagnose_response(&draft, &resp).unwrap();
        assert!(rep
            .fixes
            .iter()
            .any(|f| f.action == DiagnosisFixAction::SwitchLocalhostHttp));
        apply_diagnosis_fix(&mut draft, &DiagnosisFixAction::SwitchLocalhostHttp);
        assert_eq!(draft.url, "http://localhost:8080/health");
    }
}
