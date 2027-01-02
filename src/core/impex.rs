//! Postman Collection v2.1 / env / HAR / OpenAPI import / export (best-effort subset).
//!
//! **Supported:** info.name, item[] (folder/request), request.method/url/header/body/auth,
//! event scripts (prerequest / test), collection `variable`, Postman env JSON, HAR entries,
//! OpenAPI 3 JSON + YAML happy-path.
//! **Not supported:** proto/gRPC full, RAML/WSDL, rich description HTML.

use std::collections::HashSet;
use serde_json::{json, Value};
use uuid::Uuid;

use super::collection::{Collection, CollectionItem, Folder};
use super::request::{
    AuthConfig, AuthType, BodyMode, FormDataField, HttpMethod, KeyValue, RequestDraft,
    RequestProtocol, SavedExample,
};

#[derive(Debug, Clone, thiserror::Error)]
pub enum ImpexError {
    #[error("json: {0}")]
    Json(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
}

/// Import a Postman Collection v2.1 JSON document into our [`Collection`].
pub fn import_collection_v21(text: &str) -> Result<Collection, ImpexError> {
    let root: Value =
        serde_json::from_str(text).map_err(|e| ImpexError::Json(e.to_string()))?;
    let schema = root
        .pointer("/info/schema")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !schema.is_empty() && !schema.contains("v2.1.0") && !schema.contains("collection/v2") {
        // Soft warning — still try.
    }

    let name = root
        .pointer("/info/name")
        .and_then(|v| v.as_str())
        .unwrap_or("Imported")
        .to_string();
    let description = root
        .pointer("/info/description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let col_headers = extract_headers(root.get("header").or_else(|| root.get("headers")));
    let items_val = root.get("item").cloned().unwrap_or(Value::Array(vec![]));
    let items = import_items(&items_val, &col_headers, None)?;

    let mut col = Collection::new(name);
    if let Some(id_str) = root
        .pointer("/info/_postman_id")
        .or_else(|| root.pointer("/info/_blitz_id"))
        .or_else(|| root.pointer("/info/id"))
        .and_then(|v| v.as_str())
    {
        if let Ok(u) = Uuid::parse_str(id_str) {
            col.id = u;
        }
    }
    col.description = description;
    col.items = items;
    col.auth = root
        .get("auth")
        .filter(|a| !a.is_null())
        .map(|a| import_auth(Some(a)))
        .unwrap_or_else(|| AuthConfig {
            auth_type: AuthType::NoAuth,
            ..Default::default()
        });
    if let Some(events) = root.get("event").and_then(|v| v.as_array()) {
        for ev in events {
            let listen = ev.get("listen").and_then(|v| v.as_str()).unwrap_or("");
            let exec = extract_script_exec(ev);
            match listen {
                "prerequest" => col.pre_request_script = exec,
                "test" => col.test_script = exec,
                _ => {}
            }
        }
    }
    if let Some(vars) = root.get("variable").and_then(|v| v.as_array()) {
        col.variables = vars
            .iter()
            .filter_map(|v| {
                let key = v.get("key")?.as_str()?.to_string();
                let value = v
                    .get("value")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let disabled = v.get("disabled").and_then(|d| d.as_bool()).unwrap_or(false);
                Some(KeyValue {
                    key,
                    value,
                    enabled: !disabled,
                })
            })
            .collect();
    }
    Ok(col)
}

fn extract_headers(val: Option<&Value>) -> Vec<KeyValue> {
    let Some(val) = val else { return vec![]; };
    if let Some(arr) = val.as_array() {
        arr.iter()
            .filter_map(|h| {
                if let Some(line) = h.as_str() {
                    let line = line.trim();
                    let (k, v) = line.split_once(':')?;
                    let key = k.trim();
                    if key.is_empty() {
                        return None;
                    }
                    return Some(KeyValue {
                        key: key.trim_start_matches("//").trim().to_string(),
                        value: v.trim().to_string(),
                        enabled: !key.starts_with("//"),
                    });
                }
                let key = h
                    .get("key")
                    .or_else(|| h.get("name"))
                    .and_then(|k| k.as_str())?
                    .trim()
                    .to_string();
                if key.is_empty() {
                    return None;
                }
                let value = match h.get("value") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    Some(Value::Bool(b)) => b.to_string(),
                    _ => String::new(),
                };
                let disabled = h.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false);
                Some(KeyValue {
                    key,
                    value,
                    enabled: !disabled,
                })
            })
            .collect()
    } else if let Some(obj) = val.as_object() {
        obj.iter()
            .filter(|(k, _)| !k.trim().is_empty())
            .map(|(k, v)| {
                let value = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => String::new(),
                };
                KeyValue::new(k.trim(), value)
            })
            .collect()
    } else if let Some(s) = val.as_str() {
        s.lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() {
                    return None;
                }
                let (k, v) = line.split_once(':')?;
                let key = k.trim();
                Some(KeyValue {
                    key: key.trim_start_matches("//").trim().to_string(),
                    value: v.trim().to_string(),
                    enabled: !key.starts_with("//"),
                })
            })
            .collect()
    } else {
        vec![]
    }
}

fn extract_script_exec(ev: &Value) -> String {
    let raw = if let Some(lines) = ev.pointer("/script/exec").and_then(|v| v.as_array()) {
        lines.iter().filter_map(|l| l.as_str()).collect::<Vec<_>>().join("\n")
    } else if let Some(s) = ev.pointer("/script/exec").and_then(|v| v.as_str()) {
        s.to_string()
    } else if let Some(s) = ev.pointer("/script/src").and_then(|v| v.as_str()) {
        s.to_string()
    } else {
        String::new()
    };
    crate::core::normalize_script_to_blitz(&raw)
}

fn import_items(
    val: &Value,
    inherited_headers: &[KeyValue],
    folder_hint: Option<&str>,
) -> Result<Vec<CollectionItem>, ImpexError> {
    let arr = val
        .as_array()
        .ok_or_else(|| ImpexError::Json("item must be array".into()))?;
    let mut out = Vec::new();
    for item in arr {
        if item.get("request").is_some() {
            out.push(CollectionItem::Request(import_request_with_inheritance(
                item,
                inherited_headers,
                folder_hint,
            )?));
        } else if let Some(sub_item) = item.get("item") {
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Folder")
                .to_string();
            let mut folder = Folder::new(name.clone());
            if let Some(id_str) = item.get("id").or_else(|| item.get("_postman_id")).and_then(|v| v.as_str()) {
                if let Ok(u) = Uuid::parse_str(id_str) {
                    folder.id = u;
                }
            }
            if let Some(desc) = item.get("description").and_then(|v| v.as_str()) {
                folder.description = desc.to_string();
            }
            folder.auth = import_auth(item.get("auth"));
            if let Some(events) = item.get("event").and_then(|v| v.as_array()) {
                for ev in events {
                    let listen = ev.get("listen").and_then(|v| v.as_str()).unwrap_or("");
                    let exec = extract_script_exec(ev);
                    match listen {
                        "prerequest" => folder.pre_request_script = exec,
                        "test" => folder.test_script = exec,
                        _ => {}
                    }
                }
            }
            let folder_headers = extract_headers(item.get("header").or_else(|| item.get("headers")));
            let mut combined = inherited_headers.to_vec();
            for fh in folder_headers {
                if !combined.iter().any(|h| h.key.eq_ignore_ascii_case(&fh.key)) {
                    combined.push(fh);
                }
            }
            folder.items = import_items(sub_item, &combined, Some(&name))?;
            out.push(CollectionItem::Folder(folder));
        }
    }
    Ok(out)
}

fn import_request_with_inheritance(
    item: &Value,
    inherited_headers: &[KeyValue],
    folder_hint: Option<&str>,
) -> Result<RequestDraft, ImpexError> {
    let mut draft = import_request(item, folder_hint)?;
    for inh in inherited_headers {
        if !draft.headers.iter().any(|h| !h.key.is_empty() && h.key.eq_ignore_ascii_case(&inh.key)) {
            let insert_pos = if draft.headers.last().map(|h| h.key.is_empty()).unwrap_or(false) {
                draft.headers.len() - 1
            } else {
                draft.headers.len()
            };
            draft.headers.insert(insert_pos, inh.clone());
        }
    }
    Ok(draft)
}

fn import_request(item: &Value, folder_hint: Option<&str>) -> Result<RequestDraft, ImpexError> {
    let fallback_obj;
    let req_val = if let Some(r) = item.get("request") {
        r
    } else if item.get("url").is_some() {
        fallback_obj = serde_json::json!({
            "url": item.get("url"),
            "header": item.get("header").or_else(|| item.get("headers")),
        });
        &fallback_obj
    } else {
        return Err(ImpexError::Json("missing request".into()));
    };

    let req_is_str = req_val.is_string();
    let empty_obj = serde_json::json!({});
    let req = if req_is_str { &empty_obj } else { req_val };

    let url_str = if req_is_str {
        req_val.as_str().unwrap_or("").to_string()
    } else {
        url_from_postman(req.get("url"))
    };

    let mut draft = RequestDraft {
        id: item
            .get("id")
            .or_else(|| item.get("_postman_id"))
            .or_else(|| item.get("_blitz_id"))
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .unwrap_or_else(Uuid::new_v4),
        name: item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Request")
            .to_string(),
        description: item
            .get("request")
            .and_then(|r| r.get("description"))
            .and_then(|d| d.as_str())
            .or_else(|| item.get("description").and_then(|d| d.as_str()))
            .unwrap_or("")
            .to_string(),
        method: parse_method(
            req.get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET"),
        ),
        url: url_str,
        ..Default::default()
    };

    // Query parameters from Postman URL
    if let Some(query_arr) = req.pointer("/url/query").and_then(|v| v.as_array()) {
        let params: Vec<KeyValue> = query_arr
            .iter()
            .filter_map(|q| {
                let key = q.get("key")?.as_str()?.to_string();
                let value = q.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let disabled = q.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false);
                Some(KeyValue {
                    key,
                    value,
                    enabled: !disabled,
                })
            })
            .collect();
        if !params.is_empty() {
            draft.params = params;
            draft.params.push(KeyValue::new("", ""));
        }
    }

    // Path variables from Postman URL
    if let Some(var_arr) = req.pointer("/url/variable").and_then(|v| v.as_array()) {
        let path_params: Vec<KeyValue> = var_arr
            .iter()
            .filter_map(|q| {
                let key = q.get("key")?.as_str()?.to_string();
                let value = q.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let disabled = q.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false);
                Some(KeyValue {
                    key,
                    value,
                    enabled: !disabled,
                })
            })
            .collect();
        if !path_params.is_empty() {
            draft.path_params = path_params;
        }
    } else {
        draft.path_params = crate::core::sync_path_params(&draft.url, &[]);
    }

    let parsed_hdrs = extract_headers(
        req.get("header")
            .or_else(|| req.get("headers"))
            .or_else(|| item.get("header"))
            .or_else(|| item.get("headers")),
    );
    if !parsed_hdrs.is_empty() {
        draft.headers = parsed_hdrs;
        draft.headers.push(KeyValue::new("", ""));
    }

    // Protocol detection & standard header injection
    let proto_hint = item
        .get("protocol")
        .or_else(|| req.get("protocol"))
        .or_else(|| item.get("type"))
        .or_else(|| req.get("type"))
        .and_then(|v| v.as_str());

    draft.auto_detect_protocol(folder_hint.or(proto_hint));

    if let Some(body) = req.get("body") {
        let mode = body.get("mode").and_then(|v| v.as_str()).unwrap_or("raw");
        match mode {
            // `export_request` writes "no body" as an empty raw body.
            "raw" if body.get("raw").and_then(|v| v.as_str()).unwrap_or("").is_empty() => {
                draft.body_mode = BodyMode::None;
            }
            "raw" => {
                draft.body_mode = BodyMode::Raw;
                draft.body = body
                    .get("raw")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let lang = body
                    .pointer("/options/raw/language")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if lang.eq_ignore_ascii_case("json")
                    && !draft
                        .headers
                        .iter()
                        .any(|h| h.key.eq_ignore_ascii_case("Content-Type") && !h.key.is_empty())
                {
                    draft
                        .headers
                        .push(KeyValue::new("Content-Type", "application/json"));
                }
            }
            "urlencoded" => {
                draft.body_mode = BodyMode::Urlencoded;
                if let Some(arr) = body.get("urlencoded").and_then(|v| v.as_array()) {
                    draft.body_urlencoded = arr
                        .iter()
                        .filter_map(|h| {
                            Some(KeyValue {
                                key: h.get("key")?.as_str()?.to_string(),
                                value: h
                                    .get("value")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                enabled: !h.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false),
                            })
                        })
                        .collect();
                    draft.body_urlencoded.push(KeyValue::new("", ""));
                }
            }
            "formdata" => {
                draft.body_mode = BodyMode::FormData;
                if let Some(arr) = body.get("formdata").and_then(|v| v.as_array()) {
                    draft.body_formdata = arr
                        .iter()
                        .filter_map(|f| {
                            let key = f.get("key")?.as_str()?.to_string();
                            let is_file = f.get("type").and_then(|v| v.as_str()) == Some("file");
                            let value = if is_file {
                                f.get("src").and_then(|v| v.as_str()).unwrap_or("").to_string()
                            } else {
                                f.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string()
                            };
                            let disabled = f.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false);
                            let content_type = f
                                .get("contentType")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            Some(FormDataField {
                                key,
                                value,
                                enabled: !disabled,
                                is_file,
                                content_type,
                            })
                        })
                        .collect();
                    draft.body_formdata.push(FormDataField::default());
                }
            }
            "graphql" => {
                draft.body_mode = BodyMode::Graphql;
                if let Some(g) = body.get("graphql") {
                    draft.graphql_query = g.get("query").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    draft.graphql_variables = g.get("variables").and_then(|v| v.as_str()).unwrap_or("{}").to_string();
                }
            }
            "file" | "binary" => {
                draft.body_mode = BodyMode::Binary;
                draft.binary_path = body
                    .get("file")
                    .or_else(|| body.get("src"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            _ => {
                draft.body_mode = BodyMode::None;
            }
        }
    }

    draft.auth = import_auth(req.get("auth").or_else(|| item.get("auth")));

    // events: prerequest / test
    let events_opt = item.get("event").or_else(|| req.get("event"));
    if let Some(events) = events_opt.and_then(|v| v.as_array()) {
        for ev in events {
            let listen = ev.get("listen").and_then(|v| v.as_str()).unwrap_or("");
            let exec = extract_script_exec(ev);
            match listen {
                "prerequest" => draft.pre_request_script = exec,
                "test" => draft.test_script = exec,
                _ => {}
            }
        }
    }

    // Protocol Profile Behavior
    if let Some(proto) = item.get("protocolProfileBehavior").or_else(|| req.get("protocolProfileBehavior")) {
        if let Some(fr) = proto.get("followRedirects").and_then(|v| v.as_bool()) {
            draft.settings.follow_redirects = fr;
        }
        if let Some(ssl) = proto.get("strictSSL").and_then(|v| v.as_bool()) {
            draft.settings.ssl_verify = ssl;
        }
        if let Some(to) = proto.get("timeout").and_then(|v| v.as_u64()) {
            draft.settings.timeout_ms = to;
        }
    }

    // Saved response examples (for mock / reference)
    if let Some(resps) = item.get("response").and_then(|v| v.as_array()) {
        draft.examples = resps
            .iter()
            .map(|r| {
                let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("Response").to_string();
                let status = r.get("code").and_then(|v| v.as_u64()).unwrap_or(200) as u16;
                let status_text = r.get("status").and_then(|v| v.as_str()).unwrap_or("OK").to_string();
                let body = r.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let headers = extract_headers(r.get("header").or_else(|| r.get("headers")))
                    .into_iter()
                    .filter(|h| !h.key.is_empty())
                    .map(|h| (h.key, h.value))
                    .collect();
                SavedExample {
                    id: Uuid::new_v4(),
                    name,
                    status,
                    status_text,
                    headers,
                    body,
                }
            })
            .collect();
    }

    if let Some(arr) = item.pointer("/x-blitz/assertions") {
        if let Ok(list) = serde_json::from_value::<Vec<super::assertions::Assertion>>(arr.clone()) {
            draft.assertions = list;
        }
    }

    Ok(draft)
}

fn import_auth(auth: Option<&Value>) -> AuthConfig {
    // `"auth": null` is how both Postman and `export_auth` write Inherit.
    let Some(auth) = auth.filter(|a| !a.is_null()) else {
        return AuthConfig {
            auth_type: AuthType::Inherit,
            ..Default::default()
        };
    };
    let ty = auth.get("type").and_then(|v| v.as_str()).unwrap_or("noauth");
    let mut cfg = AuthConfig::default();
    match ty {
        "bearer" => {
            cfg.auth_type = AuthType::Bearer;
            cfg.token = auth_kv(auth, "bearer", "token");
        }
        "basic" => {
            cfg.auth_type = AuthType::Basic;
            cfg.username = auth_kv(auth, "basic", "username");
            cfg.password = auth_kv(auth, "basic", "password");
        }
        "apikey" => {
            cfg.auth_type = AuthType::ApiKey;
            cfg.token = auth_kv(auth, "apikey", "value");
            cfg.api_key_header = auth_kv(auth, "apikey", "key");
        }
        "digest" => {
            cfg.auth_type = AuthType::Digest;
            cfg.username = auth_kv(auth, "digest", "username");
            cfg.password = auth_kv(auth, "digest", "password");
        }
        "noauth" => cfg.auth_type = AuthType::NoAuth,
        _ => cfg.auth_type = AuthType::Inherit,
    }
    cfg
}

fn auth_kv(auth: &Value, section: &str, key: &str) -> String {
    auth.get(section)
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .find(|e| e.get("key").and_then(|k| k.as_str()) == Some(key))
        .and_then(|e| e.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn url_from_postman(url: Option<&Value>) -> String {
    let Some(url) = url else {
        return String::new();
    };
    if let Some(s) = url.as_str() {
        return s.to_string();
    }
    if let Some(raw) = url.get("raw").and_then(|v| v.as_str()) {
        return raw.to_string();
    }
    // host + path fallback
    let protocol = url
        .get("protocol")
        .and_then(|v| v.as_str())
        .unwrap_or("https");
    let host = url
        .get("host")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(".")
        })
        .unwrap_or_default();
    let path = url
        .get("path")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_default();
    if host.is_empty() {
        String::new()
    } else if path.is_empty() {
        format!("{protocol}://{host}")
    } else {
        format!("{protocol}://{host}/{path}")
    }
}

fn parse_method(s: &str) -> HttpMethod {
    match s.to_uppercase().as_str() {
        "POST" => HttpMethod::Post,
        "PUT" => HttpMethod::Put,
        "PATCH" => HttpMethod::Patch,
        "DELETE" => HttpMethod::Delete,
        "HEAD" => HttpMethod::Head,
        "OPTIONS" => HttpMethod::Options,
        _ => HttpMethod::Get,
    }
}

/// Export a [`Collection`] as Postman Collection v2.1 JSON text.
pub fn export_collection_v21(col: &Collection) -> Result<String, ImpexError> {
    let variables: Vec<Value> = col
        .variables
        .iter()
        .filter(|v| !v.key.is_empty())
        .map(|v| {
            json!({
                "key": v.key,
                "value": v.value,
                "disabled": !v.enabled,
            })
        })
        .collect();
    let mut events = Vec::new();
    if !col.pre_request_script.is_empty() {
        events.push(json!({
            "listen": "prerequest",
            "script": {
                "type": "text/javascript",
                "exec": col.pre_request_script.lines().collect::<Vec<_>>(),
            }
        }));
    }
    if !col.test_script.is_empty() {
        events.push(json!({
            "listen": "test",
            "script": {
                "type": "text/javascript",
                "exec": col.test_script.lines().collect::<Vec<_>>(),
            }
        }));
    }
    let mut doc = json!({
        "info": {
            "name": col.name,
            "description": col.description,
            "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json",
            "_postman_id": col.id.to_string(),
        },
        "auth": export_auth(&col.auth),
        "variable": variables,
        "item": export_items(&col.items),
    });
    if !events.is_empty() {
        doc["event"] = Value::Array(events);
    }
    serde_json::to_string_pretty(&doc).map_err(|e| ImpexError::Json(e.to_string()))
}

/// Export a [`Collection`] as an OpenAPI 3.0.3 JSON document.
pub fn export_openapi3(col: &Collection) -> Result<String, ImpexError> {
    use std::collections::BTreeMap;

    let mut paths: BTreeMap<String, Value> = BTreeMap::new();

    fn collect_requests<'a>(items: &'a [CollectionItem], tag: Option<&str>, out: &mut Vec<(&'a RequestDraft, Option<String>)>) {
        for item in items {
            match item {
                CollectionItem::Folder(f) => {
                    let next_tag = tag.unwrap_or(&f.name);
                    collect_requests(&f.items, Some(next_tag), out);
                }
                CollectionItem::Request(r) => {
                    out.push((r, tag.map(|s| s.to_string())));
                }
            }
        }
    }

    let mut all_requests = Vec::new();
    collect_requests(&col.items, None, &mut all_requests);

    for (r, tag) in all_requests {
        let mut path_str = r.url.clone();
        if let Some(idx) = path_str.find("://") {
            let rest = &path_str[idx + 3..];
            if let Some(slash_idx) = rest.find('/') {
                path_str = rest[slash_idx..].to_string();
            } else {
                path_str = "/".to_string();
            }
        }
        if let Some(q_idx) = path_str.find('?') {
            path_str = path_str[..q_idx].to_string();
        }
        if !path_str.starts_with('/') {
            path_str = format!("/{}", path_str);
        }

        let method_str = r.method.as_str().to_lowercase();
        let mut operation = json!({
            "summary": r.name,
            "description": r.description,
            "responses": {
                "200": {
                    "description": "Successful response"
                }
            }
        });

        if let Some(t) = tag {
            operation["tags"] = json!([t]);
        }

        let mut parameters = Vec::new();
        for p in &r.params {
            if !p.key.is_empty() && p.enabled {
                parameters.push(json!({
                    "name": p.key,
                    "in": "query",
                    "required": false,
                    "schema": { "type": "string" },
                    "example": p.value
                }));
            }
        }
        for h in &r.headers {
            if !h.key.is_empty() && h.enabled && !h.key.eq_ignore_ascii_case("content-type") {
                parameters.push(json!({
                    "name": h.key,
                    "in": "header",
                    "required": false,
                    "schema": { "type": "string" },
                    "example": h.value
                }));
            }
        }
        if !parameters.is_empty() {
            operation["parameters"] = Value::Array(parameters);
        }

        if r.body_mode == BodyMode::Raw && !r.body.is_empty() {
            operation["requestBody"] = json!({
                "content": {
                    "application/json": {
                        "schema": { "type": "object" },
                        "example": serde_json::from_str::<Value>(&r.body).unwrap_or(Value::String(r.body.clone()))
                    }
                }
            });
        }

        let path_entry = paths.entry(path_str).or_insert_with(|| json!({}));
        if let Some(obj) = path_entry.as_object_mut() {
            obj.insert(method_str, operation);
        }
    }

    let openapi_doc = json!({
        "openapi": "3.0.3",
        "info": {
            "title": col.name,
            "description": if col.description.is_empty() { "Exported from Blitz API Client" } else { &col.description },
            "version": "1.0.0"
        },
        "paths": paths
    });

    serde_json::to_string_pretty(&openapi_doc).map_err(|e| ImpexError::Json(e.to_string()))
}

fn export_items(items: &[CollectionItem]) -> Vec<Value> {
    items
        .iter()
        .map(|item| match item {
            CollectionItem::Folder(f) => {
                let mut events = Vec::new();
                if !f.pre_request_script.is_empty() {
                    events.push(json!({
                        "listen": "prerequest",
                        "script": {
                            "type": "text/javascript",
                            "exec": f.pre_request_script.lines().collect::<Vec<_>>(),
                        }
                    }));
                }
                if !f.test_script.is_empty() {
                    events.push(json!({
                        "listen": "test",
                        "script": {
                            "type": "text/javascript",
                            "exec": f.test_script.lines().collect::<Vec<_>>(),
                        }
                    }));
                }
                let mut folder_json = json!({
                    "id": f.id.to_string(),
                    "_postman_id": f.id.to_string(),
                    "name": f.name,
                    "description": f.description,
                    "auth": export_auth(&f.auth),
                    "item": export_items(&f.items),
                });
                if !events.is_empty() {
                    folder_json["event"] = Value::Array(events);
                }
                folder_json
            }
            CollectionItem::Request(r) => export_request(r),
        })
        .collect()
}

fn export_request(r: &RequestDraft) -> Value {
    let mut body = json!({ "mode": "raw", "raw": "" });
    match r.body_mode {
        BodyMode::None => {
            body = json!({ "mode": "raw", "raw": "" });
        }
        BodyMode::Raw => {
            body = json!({ "mode": "raw", "raw": r.body });
        }
        BodyMode::Urlencoded => {
            let pairs: Vec<Value> = r
                .body_urlencoded
                .iter()
                .filter(|kv| !kv.key.is_empty())
                .map(|kv| {
                    json!({
                        "key": kv.key,
                        "value": kv.value,
                        "disabled": !kv.enabled,
                    })
                })
                .collect();
            body = json!({ "mode": "urlencoded", "urlencoded": pairs });
        }
        BodyMode::FormData => {
            let fields: Vec<Value> = r
                .body_formdata
                .iter()
                .filter(|f| !f.key.is_empty())
                .map(|f| {
                    if f.is_file {
                        json!({
                            "key": f.key,
                            "type": "file",
                            "src": f.value,
                            "disabled": !f.enabled,
                        })
                    } else {
                        json!({
                            "key": f.key,
                            "type": "text",
                            "value": f.value,
                            "disabled": !f.enabled,
                        })
                    }
                })
                .collect();
            body = json!({ "mode": "formdata", "formdata": fields });
        }
        BodyMode::Graphql => {
            body = json!({
                "mode": "graphql",
                "graphql": {
                    "query": r.graphql_query,
                    "variables": r.graphql_variables,
                }
            });
        }
        BodyMode::Binary => {
            body = json!({
                "mode": "file",
                "src": r.binary_path,
            });
        }
    }

    let headers: Vec<Value> = r
        .headers
        .iter()
        .filter(|h| !h.key.is_empty())
        .map(|h| {
            json!({
                "key": h.key,
                "value": h.value,
                "disabled": !h.enabled,
            })
        })
        .collect();

    let mut events = Vec::new();
    if !r.pre_request_script.is_empty() {
        events.push(json!({
            "listen": "prerequest",
            "script": {
                "type": "text/javascript",
                "exec": r.pre_request_script.lines().collect::<Vec<_>>(),
            }
        }));
    }
    if !r.test_script.is_empty() {
        events.push(json!({
            "listen": "test",
            "script": {
                "type": "text/javascript",
                "exec": r.test_script.lines().collect::<Vec<_>>(),
            }
        }));
    }

    let has_query = r.params.iter().any(|p| !p.key.is_empty());
    let has_path = r.path_params.iter().any(|p| !p.key.is_empty());
    let url_val = if has_query || has_path {
        let query_pairs: Vec<Value> = r
            .params
            .iter()
            .filter(|p| !p.key.is_empty())
            .map(|p| {
                json!({
                    "key": p.key,
                    "value": p.value,
                    "disabled": !p.enabled,
                })
            })
            .collect();
        let var_pairs: Vec<Value> = r
            .path_params
            .iter()
            .filter(|p| !p.key.is_empty())
            .map(|p| {
                json!({
                    "key": p.key,
                    "value": p.value,
                    "disabled": !p.enabled,
                })
            })
            .collect();
        let mut u = json!({
            "raw": r.url,
            "query": query_pairs,
        });
        if !var_pairs.is_empty() {
            u["variable"] = Value::Array(var_pairs);
        }
        u
    } else {
        json!(r.url)
    };

    let responses: Vec<Value> = r
        .examples
        .iter()
        .map(|ex| {
            let hdrs: Vec<Value> = ex
                .headers
                .iter()
                .map(|(k, v)| json!({ "key": k, "value": v }))
                .collect();
            json!({
                "name": ex.name,
                "status": ex.status_text,
                "code": ex.status,
                "header": hdrs,
                "body": ex.body,
            })
        })
        .collect();

    let mut item = json!({
        "id": r.id.to_string(),
        "_postman_id": r.id.to_string(),
        "name": r.name,
        "request": {
            "method": r.method.as_str(),
            "header": headers,
            "body": body,
            "url": url_val,
            "auth": export_auth(&r.auth),
            "description": r.description,
        },
        "event": events,
        "response": responses,
    });
    // Blitz extension (ignored by Postman): no-code assertions survive Git sync.
    if !r.assertions.is_empty() {
        if let Ok(v) = serde_json::to_value(&r.assertions) {
            item["x-blitz"] = json!({ "assertions": v });
        }
    }
    if r.protocol != RequestProtocol::Http {
        let proto_name = r.protocol.as_str().to_lowercase();
        item["protocol"] = json!(proto_name);
        item["request"]["protocol"] = json!(proto_name);
    }
    item
}

/// Export a single request as a Postman v2.1 `item` object (for split tree files).
pub fn export_request_item(r: &RequestDraft) -> Value {
    export_request(r)
}

/// Import a single request item JSON (one-file-per-request on disk).
pub fn import_request_item(text: &str) -> Result<RequestDraft, ImpexError> {
    let item: Value =
        serde_json::from_str(text).map_err(|e| ImpexError::Json(e.to_string()))?;
    import_request(&item, None)
}

fn export_auth(auth: &AuthConfig) -> Value {
    match auth.auth_type {
        AuthType::NoAuth => json!({ "type": "noauth" }),
        AuthType::Inherit => Value::Null,
        AuthType::Bearer => json!({
            "type": "bearer",
            "bearer": [{ "key": "token", "value": auth.token, "type": "string" }]
        }),
        AuthType::Basic => json!({
            "type": "basic",
            "basic": [
                { "key": "username", "value": auth.username, "type": "string" },
                { "key": "password", "value": auth.password, "type": "string" },
            ]
        }),
        AuthType::ApiKey => json!({
            "type": "apikey",
            "apikey": [
                { "key": "key", "value": auth.api_key_header, "type": "string" },
                { "key": "value", "value": auth.token, "type": "string" },
                { "key": "in", "value": "header", "type": "string" },
            ]
        }),
        AuthType::Digest => json!({
            "type": "digest",
            "digest": [
                { "key": "username", "value": auth.username, "type": "string" },
                { "key": "password", "value": auth.password, "type": "string" },
            ]
        }),
        AuthType::Oauth2 => json!({
            "type": "oauth2",
            "oauth2": [
                { "key": "accessToken", "value": auth.oauth2.access_token, "type": "string" },
                { "key": "tokenUrl", "value": auth.oauth2.token_url, "type": "string" },
            ]
        }),
        AuthType::Oauth1 => json!({ "type": "oauth1" }),
        AuthType::Hawk => json!({ "type": "hawk" }),
        AuthType::Ntlm => json!({ "type": "ntlm" }),
        AuthType::AwsSigV4 => json!({ "type": "awsv4" }),
        AuthType::EdgeGrid => json!({ "type": "edgegrid" }),
    }
}

/// Limitations blurb for UI / README.
pub fn limitations_blurb() -> &'static str {
    "Import/export: Postman Collection v2.1 + env JSON + HAR + cURL + OpenAPI 3 JSON/YAML. \
     HTTP requests, folders, bodies, scripts, collection vars."
}

/// Default sidebar seed on first launch / empty snapshot (built-in demo collections).
pub fn bundled_postman_collections() -> Vec<Collection> {
    super::collection::demo_collections()
}

/// Parse a simple cURL command into a [`RequestDraft`].
pub fn import_curl(text: &str) -> Result<RequestDraft, ImpexError> {
    let mut draft = RequestDraft {
        name: "cURL import".into(),
        ..Default::default()
    };
    let t = text.trim();
    if !t.to_ascii_lowercase().contains("curl") {
        return Err(ImpexError::Unsupported("not a curl command".into()));
    }
    // URL: first http(s) token or -X after
    let tokens = shellish_tokens(t);
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "-X" || tok == "--request" {
            if let Some(m) = tokens.get(i + 1) {
                draft.method = parse_method(m);
                i += 2;
                continue;
            }
        }
        if tok == "-H" || tok == "--header" {
            if let Some(h) = tokens.get(i + 1) {
                if let Some((k, v)) = h.split_once(':') {
                    draft.headers.push(KeyValue::new(k.trim(), v.trim()));
                }
                i += 2;
                continue;
            }
        }
        if tok == "--data-urlencode" {
            if let Some(b) = tokens.get(i + 1) {
                if draft.body_mode != BodyMode::Urlencoded {
                    draft
                        .body_urlencoded
                        .retain(|kv| !kv.key.is_empty() || !kv.value.is_empty());
                    draft.body_mode = BodyMode::Urlencoded;
                }
                let (k, v) = b.split_once('=').unwrap_or((b.as_str(), ""));
                draft.body_urlencoded.push(KeyValue::new(k, v));
                draft.method = if matches!(draft.method, HttpMethod::Get) {
                    HttpMethod::Post
                } else {
                    draft.method
                };
                i += 2;
                continue;
            }
        }
        if tok == "-d" || tok == "--data" || tok == "--data-raw" || tok == "--data-binary" {
            if let Some(b) = tokens.get(i + 1) {
                draft.body_mode = BodyMode::Raw;
                draft.body = b.clone();
                draft.method = if matches!(draft.method, HttpMethod::Get) {
                    HttpMethod::Post
                } else {
                    draft.method
                };
                i += 2;
                continue;
            }
        }
        if tok == "-u" || tok == "--user" {
            if let Some(u) = tokens.get(i + 1) {
                let (user, pass) = u.split_once(':').unwrap_or((u.as_str(), ""));
                draft.auth.auth_type = AuthType::Basic;
                draft.auth.username = user.into();
                draft.auth.password = pass.into();
                i += 2;
                continue;
            }
        }
        if tok.starts_with("http://") || tok.starts_with("https://") {
            draft.url = tok.clone();
        }
        i += 1;
    }
    if draft.url.is_empty() {
        return Err(ImpexError::Unsupported("curl: no URL found".into()));
    }
    Ok(draft)
}

fn shellish_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' if in_double || !in_single => {
                if let Some(n) = chars.next() {
                    if n == '\r' {
                        if chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                        // Line continuation: ignore newline
                    } else if n == '\n' {
                        // Line continuation: ignore newline
                    } else if !in_double && (n == ' ' || n == '\t') {
                        // Single-line pasted continuation (`\ --header`): treat as token separator.
                        if !cur.is_empty() {
                            out.push(std::mem::take(&mut cur));
                        }
                    } else if !in_double && n == '-' {
                        // Single-line pasted continuation where newline was stripped (`\--header`).
                        if !cur.is_empty() {
                            out.push(std::mem::take(&mut cur));
                        }
                        cur.push('-');
                    } else {
                        cur.push(n);
                    }
                }
            }
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            ' ' | '\t' | '\n' | '\r' if !in_single && !in_double => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parse OpenAPI root from JSON or YAML text.
fn parse_openapi_root(text: &str) -> Result<Value, ImpexError> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        serde_json::from_str(text).map_err(|e| ImpexError::Json(format!("OpenAPI JSON: {e}")))
    } else {
        serde_yaml::from_str(text).map_err(|e| ImpexError::Json(format!("OpenAPI YAML: {e}")))
    }
}

/// OpenAPI 3 JSON or YAML → collection with one request per path+method.
pub fn import_openapi3(text: &str) -> Result<Collection, ImpexError> {
    let root = parse_openapi_root(text)?;
    let openapi = root.get("openapi").and_then(|v| v.as_str()).unwrap_or("");
    if !openapi.starts_with('3') && root.get("swagger").is_none() {
        // still try if paths exist
        if root.get("paths").is_none() {
            return Err(ImpexError::Unsupported("not OpenAPI 3 JSON/YAML".into()));
        }
    }
    let title = root
        .pointer("/info/title")
        .and_then(|v| v.as_str())
        .unwrap_or("OpenAPI import")
        .to_string();
    let base = root
        .get("servers")
        .and_then(|s| s.as_array())
        .and_then(|a| a.first())
        .and_then(|s| s.get("url"))
        .and_then(|u| u.as_str())
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();

    let mut col = Collection::new(title);
    let paths = root
        .get("paths")
        .and_then(|p| p.as_object())
        .ok_or_else(|| ImpexError::Json("missing paths".into()))?;
    for (path, item) in paths {
        let Some(obj) = item.as_object() else {
            continue;
        };
        for (method, _op) in obj {
            let m = method.to_ascii_uppercase();
            if !matches!(
                m.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
            ) {
                continue;
            }
            let draft = RequestDraft {
                name: format!("{m} {path}"),
                method: parse_method(&m),
                url: format!("{base}{path}"),
                ..Default::default()
            };
            col.add_request(draft);
        }
    }
    Ok(col)
}

/// Smart non-destructive OpenAPI 3 reconciliation.
/// Merges new endpoints from an updated OpenAPI spec into an existing collection,
/// preserving user tests, pre-request scripts, auth settings, and custom headers.
/// Returns (number of new endpoints added, number of existing preserved).
pub fn reconcile_openapi3_collection(
    existing: &mut Collection,
    new_spec_text: &str,
) -> Result<(usize, usize), ImpexError> {
    let fresh = import_openapi3(new_spec_text)?;
    let mut added = 0;
    let mut preserved = 0;

    for item in fresh.items {
        if let CollectionItem::Request(new_req) = item {
            // Match existing by Method + URL Path
            let found = existing.items.iter_mut().find_map(|it| match it {
                CollectionItem::Request(r) if r.method == new_req.method && r.url == new_req.url => {
                    Some(r)
                }
                _ => None,
            });

            if let Some(existing_req) = found {
                preserved += 1;
                // Preserve scripts, auth, and mock headers, but update description if empty
                if existing_req.description.is_empty() && !new_req.description.is_empty() {
                    existing_req.description = new_req.description;
                }
            } else {
                existing.add_request(new_req);
                added += 1;
            }
        }
    }

    Ok((added, preserved))
}

/// Import HAR 1.2 log → collection (one request per entry).
pub fn import_har(text: &str) -> Result<Collection, ImpexError> {
    let root: Value =
        serde_json::from_str(text).map_err(|e| ImpexError::Json(format!("HAR: {e}")))?;
    let entries = root
        .pointer("/log/entries")
        .and_then(|v| v.as_array())
        .ok_or_else(|| ImpexError::Unsupported("not a HAR log (missing log.entries)".into()))?;
    let mut col = Collection::new("HAR import");
    for (i, entry) in entries.iter().enumerate() {
        let req = entry.get("request").ok_or_else(|| {
            ImpexError::Json(format!("entry {i}: missing request"))
        })?;
        let mut draft = RequestDraft {
            name: req
                .get("url")
                .and_then(|u| u.as_str())
                .map(|u| {
                    u.split('?')
                        .next()
                        .unwrap_or(u)
                        .rsplit('/')
                        .next()
                        .unwrap_or(u)
                        .to_string()
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("entry-{i}")),
            method: parse_method(req.get("method").and_then(|m| m.as_str()).unwrap_or("GET")),
            url: req
                .get("url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string(),
            ..Default::default()
        };
        if let Some(headers) = req.get("headers").and_then(|h| h.as_array()) {
            draft.headers = headers
                .iter()
                .filter_map(|h| {
                    Some(KeyValue::new(
                        h.get("name")?.as_str()?,
                        h.get("value").and_then(|v| v.as_str()).unwrap_or(""),
                    ))
                })
                .collect();
            draft.headers.push(KeyValue::new("", ""));
        }
        if let Some(post) = req.get("postData") {
            let mime = post
                .get("mimeType")
                .and_then(|m| m.as_str())
                .unwrap_or("");
            let text_body = post
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            if !text_body.is_empty() {
                draft.body_mode = BodyMode::Raw;
                draft.body = text_body;
                if mime.contains("json")
                    && !draft
                        .headers
                        .iter()
                        .any(|h| h.key.eq_ignore_ascii_case("Content-Type"))
                {
                    draft
                        .headers
                        .push(KeyValue::new("Content-Type", "application/json"));
                }
            }
        }
        col.add_request(draft);
    }
    Ok(col)
}

fn is_sensitive_har_header(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "authorization" | "proxy-authorization" | "cookie" | "set-cookie" | "x-api-key"
    )
}

fn har_headers_json(headers: &[(String, String)], redact_sensitive: bool) -> Vec<Value> {
    headers
        .iter()
        .filter(|(k, _)| !k.trim().is_empty())
        .map(|(k, v)| {
            let value = if redact_sensitive && is_sensitive_har_header(k) {
                "[REDACTED]"
            } else {
                v.as_str()
            };
            serde_json::json!({ "name": k, "value": value })
        })
        .collect()
}

fn har_query_json(url_str: &str) -> Vec<Value> {
    let Some((_, q)) = url_str.split_once('?') else {
        return Vec::new();
    };
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let name = urlencoding::decode(k).unwrap_or_else(|_| k.into());
            let value = urlencoding::decode(v).unwrap_or_else(|_| v.into());
            serde_json::json!({ "name": name.as_ref(), "value": value.as_ref() })
        })
        .collect()
}

/// Export a single executed request + response as a HAR 1.2 JSON string.
/// When `redact_sensitive` is true, Authorization/Cookie/X-Api-Key headers are replaced with `[REDACTED]`.
pub fn export_har_entry(
    draft: Option<&crate::core::RequestDraft>,
    resp: &crate::core::ResponseView,
    redact_sensitive: bool,
) -> String {
    let method = draft.map(|d| d.method.as_str()).unwrap_or("GET");
    let url = if !resp.resolved_url.is_empty() {
        resp.resolved_url.as_str()
    } else {
        draft.map(|d| d.url.as_str()).unwrap_or("")
    };

    let req_headers_raw: Vec<(String, String)> = if !resp.sent_headers.is_empty() {
        resp.sent_headers.clone()
    } else if let Some(d) = draft {
        d.headers
            .iter()
            .filter(|h| h.enabled && !h.key.trim().is_empty())
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect()
    } else {
        Vec::new()
    };

    let req_body = resp
        .sent_body
        .as_deref()
        .or_else(|| draft.map(|d| d.body.as_str()))
        .unwrap_or("");
    let req_mime = req_headers_raw
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("application/json");
    let resp_mime = resp
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("application/octet-stream");

    let mut req_obj = serde_json::json!({
        "method": method,
        "url": url,
        "httpVersion": "HTTP/1.1",
        "cookies": [],
        "headers": har_headers_json(&req_headers_raw, redact_sensitive),
        "queryString": har_query_json(url),
        "headersSize": -1,
        "bodySize": req_body.len() as i64,
    });
    if !req_body.is_empty() {
        req_obj["postData"] = serde_json::json!({
            "mimeType": req_mime,
            "text": req_body,
        });
    }

    let started = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let total_ms = resp.timing.total_ms.max(resp.elapsed_ms) as u64;

    let har = serde_json::json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "Blitz", "version": env!("CARGO_PKG_VERSION") },
            "entries": [{
                "startedDateTime": started,
                "time": total_ms,
                "request": req_obj,
                "response": {
                    "status": resp.status,
                    "statusText": resp.status_text,
                    "httpVersion": "HTTP/1.1",
                    "cookies": [],
                    "headers": har_headers_json(&resp.headers, redact_sensitive),
                    "content": {
                        "size": resp.body.len(),
                        "mimeType": resp_mime,
                        "text": resp.body,
                    },
                    "redirectURL": "",
                    "headersSize": -1,
                    "bodySize": resp.body.len() as i64,
                },
                "cache": {},
                "timings": {
                    "blocked": 0,
                    "dns": resp.timing.dns_ms as i64,
                    "connect": resp.timing.connect_ms as i64,
                    "ssl": resp.timing.tls_ms as i64,
                    "send": 0,
                    "wait": resp.timing.ttfb_ms as i64,
                    "receive": resp.timing.download_ms as i64,
                }
            }]
        }
    });

    serde_json::to_string_pretty(&har).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertCollectionResult {
    pub collection_id: Uuid,
    pub created_new: bool,
    pub added_requests: usize,
    pub updated_requests: usize,
    pub added_folders: usize,
    pub updated_folders: usize,
}

fn normalize_url_key(url: &str) -> String {
    let no_query = url.split('?').next().unwrap_or(url);
    no_query.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn upsert_key_values(existing: &mut Vec<KeyValue>, incoming: &[KeyValue]) {
    for inc in incoming {
        let key = inc.key.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(cur) = existing
            .iter_mut()
            .find(|e| e.key.trim().eq_ignore_ascii_case(key))
        {
            cur.value = inc.value.clone();
            cur.enabled = inc.enabled;
        } else {
            let insert_pos = if existing.last().map(|r| r.key.is_empty()).unwrap_or(false) {
                existing.len() - 1
            } else {
                existing.len()
            };
            existing.insert(insert_pos, inc.clone());
        }
    }
}

fn merge_request_in_place(existing: &mut RequestDraft, incoming: RequestDraft) {
    let keep_id = existing.id;
    let keep_sort = existing.sort_key;
    let existing_ws_presets = std::mem::take(&mut existing.ws_presets);
    *existing = incoming;
    existing.id = keep_id;
    existing.sort_key = keep_sort;
    if existing.ws_presets.is_empty() {
        existing.ws_presets = existing_ws_presets;
    }
}

/// `claimed`: existing requests already merged in this pass. `incoming_names`: names of
/// the incoming requests at this level; the URL-only fallback leaves those alone, so two
/// requests that share a URL (e.g. "Failing test" and "Broken test script") don't merge.
fn find_matching_request_idx(
    items: &[CollectionItem],
    inc: &RequestDraft,
    claimed: &HashSet<usize>,
    incoming_names: &HashSet<String>,
) -> Option<usize> {
    let free = |pos: &usize| !claimed.contains(pos);
    let pos_of = |pred: &dyn Fn(&RequestDraft) -> bool| {
        items.iter().enumerate().position(|(i, it)| {
            free(&i) && matches!(it, CollectionItem::Request(r) if pred(r))
        })
    };
    if let Some(pos) = pos_of(&|r| r.id == inc.id)
    {
        return Some(pos);
    }
    let inc_url = normalize_url_key(&inc.url);
    if !inc_url.is_empty() {
        if let Some(pos) = pos_of(&|r| {
            r.protocol == inc.protocol
                && r.method == inc.method
                && normalize_url_key(&r.url) == inc_url
                && r.name.trim().eq_ignore_ascii_case(inc.name.trim())
        }) {
            return Some(pos);
        }
    }
    if let Some(pos) = pos_of(&|r| {
        !inc.name.trim().is_empty()
            && r.name.trim().eq_ignore_ascii_case(inc.name.trim())
            && r.method == inc.method
    }) {
        return Some(pos);
    }
    if inc_url.is_empty() {
        return None;
    }
    // Renamed request: same method and URL, and its old name is not being imported.
    pos_of(&|r| {
        r.protocol == inc.protocol
            && r.method == inc.method
            && normalize_url_key(&r.url) == inc_url
            && !incoming_names.contains(&r.name.trim().to_lowercase())
    })
}

fn merge_items_recursive(
    existing: &mut Vec<CollectionItem>,
    incoming: Vec<CollectionItem>,
    stats: &mut UpsertCollectionResult,
) {
    let incoming_names: HashSet<String> = incoming
        .iter()
        .filter_map(|i| match i {
            CollectionItem::Request(r) => Some(r.name.trim().to_lowercase()),
            _ => None,
        })
        .collect();
    let mut claimed = HashSet::new();
    for item in incoming {
        match item {
            CollectionItem::Request(inc_req) => {
                if let Some(pos) = find_matching_request_idx(existing, &inc_req, &claimed, &incoming_names) {
                    claimed.insert(pos);
                    if let CollectionItem::Request(cur_req) = &mut existing[pos] {
                        merge_request_in_place(cur_req, inc_req);
                        stats.updated_requests += 1;
                    }
                } else {
                    existing.push(CollectionItem::Request(inc_req));
                    stats.added_requests += 1;
                }
            }
            CollectionItem::Folder(inc_folder) => {
                let matched_pos = existing
                    .iter()
                    .position(|i| matches!(i, CollectionItem::Folder(f) if f.id == inc_folder.id))
                    .or_else(|| {
                        existing.iter().position(|i| {
                            matches!(i, CollectionItem::Folder(f)
                                if f.name.trim().eq_ignore_ascii_case(inc_folder.name.trim()))
                        })
                    });
                if let Some(pos) = matched_pos {
                    if let CollectionItem::Folder(cur_f) = &mut existing[pos] {
                        if !inc_folder.description.is_empty() {
                            cur_f.description = inc_folder.description;
                        }
                        if inc_folder.auth.auth_type != AuthType::Inherit {
                            cur_f.auth = inc_folder.auth;
                        }
                        if !inc_folder.pre_request_script.is_empty() {
                            cur_f.pre_request_script = inc_folder.pre_request_script;
                        }
                        if !inc_folder.test_script.is_empty() {
                            cur_f.test_script = inc_folder.test_script;
                        }
                        stats.updated_folders += 1;
                        merge_items_recursive(&mut cur_f.items, inc_folder.items, stats);
                    }
                } else {
                    stats.added_folders += 1;
                    stats.added_requests += count_requests(&inc_folder.items);
                    existing.push(CollectionItem::Folder(inc_folder));
                }
            }
        }
    }
}

fn count_requests(items: &[CollectionItem]) -> usize {
    items
        .iter()
        .map(|it| match it {
            CollectionItem::Request(_) => 1,
            CollectionItem::Folder(f) => count_requests(&f.items),
        })
        .sum()
}

/// Insert an imported collection or update an existing matching collection in place
/// (matched by UUID or case-insensitive name), preventing duplicate collections/requests
/// when re-importing Postman/HAR/OpenAPI exports.
pub fn upsert_collection(
    collections: &mut Vec<Collection>,
    incoming: Collection,
) -> UpsertCollectionResult {
    let existing_pos = collections
        .iter()
        .position(|c| c.id == incoming.id)
        .or_else(|| {
            let inc_name = incoming.name.trim();
            if inc_name.is_empty() {
                None
            } else {
                collections
                    .iter()
                    .position(|c| c.name.trim().eq_ignore_ascii_case(inc_name))
            }
        });

    if let Some(pos) = existing_pos {
        let col = &mut collections[pos];
        let mut stats = UpsertCollectionResult {
            collection_id: col.id,
            created_new: false,
            added_requests: 0,
            updated_requests: 0,
            added_folders: 0,
            updated_folders: 0,
        };
        if !incoming.description.is_empty() {
            col.description = incoming.description;
        }
        if incoming.auth.auth_type != AuthType::Inherit && incoming.auth.auth_type != AuthType::NoAuth {
            col.auth = incoming.auth;
        }
        if !incoming.pre_request_script.is_empty() {
            col.pre_request_script = incoming.pre_request_script;
        }
        if !incoming.test_script.is_empty() {
            col.test_script = incoming.test_script;
        }
        upsert_key_values(&mut col.variables, &incoming.variables);
        merge_items_recursive(&mut col.items, incoming.items, &mut stats);
        stats
    } else {
        let id = incoming.id;
        let reqs = count_requests(&incoming.items);
        let folders = incoming
            .items
            .iter()
            .filter(|i| matches!(i, CollectionItem::Folder(_)))
            .count();
        collections.push(incoming);
        UpsertCollectionResult {
            collection_id: id,
            created_new: true,
            added_requests: reqs,
            updated_requests: 0,
            added_folders: folders,
            updated_folders: 0,
        }
    }
}

#[cfg(test)]
mod import_extra_tests {
    use super::*;

    #[test]
    fn curl_get() {
        let d = import_curl("curl -X GET https://example.com/a -H 'Accept: application/json'").unwrap();
        assert_eq!(d.url, "https://example.com/a");
        assert_eq!(d.method, HttpMethod::Get);
        assert!(d.headers.iter().any(|h| h.key == "Accept"));
    }

    #[test]
    fn curl_multiline_backslash_continuation() {
        let cmd = "curl https://example.com/api \\\n  -H 'Authorization: Bearer token123' \\\r\n  --data '{\"x\":1}'";
        let d = import_curl(cmd).unwrap();
        assert_eq!(d.url, "https://example.com/api");
        assert!(d.headers.iter().any(|h| h.key == "Authorization" && h.value == "Bearer token123"));
        assert_eq!(d.body, "{\"x\":1}");
    }

    #[test]
    fn curl_postman_data_urlencode_and_headers() {
        let cmd = "curl --location 'https://auth.example.com/realms/OpenID/protocol/openid-connect/token' \\\n\
--header 'Cookie: AUTH_SESSION_ID=example-session-id' \\\n\
--header 'Content-Type: application/x-www-form-urlencoded' \\\n\
--data-urlencode 'grant_type=client_credentials' \\\n\
--data-urlencode 'client_id=my-client' \\\n\
--data-urlencode 'client_secret=my-secret'";
        let d = import_curl(cmd).unwrap();
        assert_eq!(d.method, HttpMethod::Post);
        assert_eq!(
            d.url,
            "https://auth.example.com/realms/OpenID/protocol/openid-connect/token"
        );
        assert_eq!(d.body_mode, BodyMode::Urlencoded);
        assert!(d
            .headers
            .iter()
            .any(|h| h.key == "Cookie" && h.value == "AUTH_SESSION_ID=example-session-id"));
        assert!(d
            .headers
            .iter()
            .any(|h| h.key == "Content-Type" && h.value == "application/x-www-form-urlencoded"));
        assert_eq!(d.body_urlencoded.len(), 3);
        assert_eq!(d.body_urlencoded[0].key, "grant_type");
        assert_eq!(d.body_urlencoded[0].value, "client_credentials");
        assert_eq!(d.body_urlencoded[1].key, "client_id");
        assert_eq!(d.body_urlencoded[1].value, "my-client");
        assert_eq!(d.body_urlencoded[2].key, "client_secret");
        assert_eq!(d.body_urlencoded[2].value, "my-secret");

        // Same command with newlines stripped by a single-line URL <input>
        let flat = cmd.replace('\n', "");
        let d2 = import_curl(&flat).unwrap();
        assert_eq!(d2.method, HttpMethod::Post);
        assert_eq!(d2.body_mode, BodyMode::Urlencoded);
        assert_eq!(d2.body_urlencoded.len(), 3);
        assert!(d2.headers.iter().any(|h| h.key == "Content-Type"));
        assert!(d2.headers.iter().any(|h| h.key == "Cookie"));
    }

    #[test]
    fn openapi_paths() {
        let spec = r#"{
          "openapi":"3.0.0",
          "info":{"title":"Demo"},
          "servers":[{"url":"https://api.example.com"}],
          "paths":{"/pets":{"get":{},"post":{}}}
        }"#;
        let col = import_openapi3(spec).unwrap();
        assert_eq!(col.name, "Demo");
        assert_eq!(col.items.len(), 2);
    }

    #[test]
    fn openapi_yaml() {
        let spec = r#"
openapi: "3.0.0"
info:
  title: YamlDemo
servers:
  - url: https://api.example.com
paths:
  /pets:
    get: {}
"#;
        let col = import_openapi3(spec).unwrap();
        assert_eq!(col.name, "YamlDemo");
        assert_eq!(col.items.len(), 1);
    }

    #[test]
    fn har_entries() {
        let har = r#"{
          "log": {
            "entries": [{
              "request": {
                "method": "GET",
                "url": "https://example.com/api/hello",
                "headers": [{"name":"Accept","value":"*/*"}]
              }
            }]
          }
        }"#;
        let col = import_har(har).unwrap();
        assert_eq!(col.items.len(), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_minimal() {
        let mut col = Collection::new("Roundtrip");
        let req = RequestDraft {
            name: "Ping".into(),
            url: "https://example.com".into(),
            method: HttpMethod::Get,
            ..Default::default()
        };
        col.add_request(req);

        let json = export_collection_v21(&col).unwrap();
        let imported = import_collection_v21(&json).unwrap();
        assert_eq!(imported.name, "Roundtrip");
        assert_eq!(imported.items.len(), 1);
        match &imported.items[0] {
            CollectionItem::Request(r) => {
                assert_eq!(r.name, "Ping");
                assert_eq!(r.url, "https://example.com");
            }
            _ => panic!("expected request"),
        }
    }

    #[test]
    fn import_sample_v21() {
        let sample = r#"{
            "info": { "name": "Sample", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" },
            "item": [{
                "name": "Hello",
                "request": {
                    "method": "POST",
                    "header": [{ "key": "Content-Type", "value": "application/json" }],
                    "body": { "mode": "raw", "raw": "{\"a\":1}" },
                    "url": "https://httpbin.org/post",
                    "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "tok", "type": "string" }] }
                },
                "event": [{
                    "listen": "prerequest",
                    "script": { "exec": ["console.log(1)"] }
                }]
            }]
        }"#;
        let col = import_collection_v21(sample).unwrap();
        assert_eq!(col.name, "Sample");
        let CollectionItem::Request(r) = &col.items[0] else {
            panic!("request");
        };
        assert_eq!(r.method, HttpMethod::Post);
        assert_eq!(r.body, r#"{"a":1}"#);
        assert_eq!(r.auth.auth_type, AuthType::Bearer);
        assert_eq!(r.auth.token, "tok");
        assert!(r.pre_request_script.contains("console.log"));
    }

    #[test]
    fn import_bundled_collections_sanity() {
        let cols = bundled_postman_collections();
        assert!(!cols.is_empty(), "expected seed collections");
        for c in &cols {
            assert!(!c.items.is_empty(), "{} should have items", c.name);
        }
    }

    #[test]
    fn test_export_openapi3() {
        let mut col = Collection::new("Store API");
        let mut req = RequestDraft {
            name: "List Products".into(),
            url: "https://api.store.com/v1/products?limit=10".into(),
            method: HttpMethod::Get,
            ..Default::default()
        };
        req.params.push(KeyValue::new("limit", "10"));
        col.items.push(CollectionItem::Request(req));

        let openapi_json = export_openapi3(&col).expect("export openapi3");
        assert!(openapi_json.contains("\"openapi\": \"3.0.3\""));
        assert!(openapi_json.contains("/v1/products"));
        assert!(openapi_json.contains("List Products"));
    }

    #[test]
    fn import_collection_variable_array() {
        let sample = r#"{
            "info": { "name": "Vars", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" },
            "item": [{
                "name": "Ping",
                "request": { "method": "GET", "header": [], "url": "https://example.com" }
            }],
            "variable": [
                { "key": "basic_auth_020j", "value": "Basic abc" },
                { "key": "basic_auth_14fb", "value": "Basic def", "disabled": false },
                { "key": "skip_me", "value": "x", "disabled": true }
            ]
        }"#;
        let col = import_collection_v21(sample).unwrap();
        let map = col.variables_map();
        assert_eq!(map.get("basic_auth_020j").map(String::as_str), Some("Basic abc"));
        assert_eq!(map.get("basic_auth_14fb").map(String::as_str), Some("Basic def"));
        assert!(!map.contains_key("skip_me"));
    }

    #[test]
    fn test_reconcile_openapi3_preserves_custom_tests() {
        let mut col = Collection::new("API");
        let req = RequestDraft {
            name: "GET /users".into(),
            method: HttpMethod::Get,
            url: "https://api.com/users".into(),
            test_script: "pm.test('status is 200', () => {});".into(),
            ..Default::default()
        };
        col.items.push(CollectionItem::Request(req));

        let updated_spec = r#"{
            "openapi": "3.0.0",
            "info": { "title": "API", "version": "1.0" },
            "servers": [{ "url": "https://api.com" }],
            "paths": {
                "/users": {
                    "get": { "description": "Returns user list" }
                },
                "/orders": {
                    "post": { "description": "Create order" }
                }
            }
        }"#;

        let (added, preserved) = reconcile_openapi3_collection(&mut col, updated_spec).unwrap();
        assert_eq!(added, 1, "should add /orders");
        assert_eq!(preserved, 1, "should preserve /users");

        // Verify custom test script was not wiped
        let user_req = col.items.iter().find_map(|it| match it {
            CollectionItem::Request(r) if r.url == "https://api.com/users" => Some(r),
            _ => None,
        }).expect("users endpoint must exist");
        assert_eq!(user_req.test_script, "pm.test('status is 200', () => {});");
    }

    #[test]
    fn assertions_roundtrip_through_request_item() {
        use crate::core::{Assertion, AssertionKind};
        let mut r = RequestDraft {
            assertions: vec![
                Assertion::new(AssertionKind::StatusEquals { code: 201 }),
                Assertion::new(AssertionKind::JsonPathEquals {
                    path: "data.id".into(),
                    expected: "7".into(),
                }),
            ],
            ..Default::default()
        };
        r.assertions[1].enabled = false;
        let text = serde_json::to_string(&export_request_item(&r)).unwrap();
        let back = import_request_item(&text).unwrap();
        assert_eq!(back.assertions, r.assertions);

        // No assertions => no extension key written (clean Postman output).
        let plain = export_request_item(&RequestDraft::default());
        assert!(plain.get("x-blitz").is_none());
    }

    #[test]
    fn test_import_postman_comprehensive_features() {
        let sample = r#"{
            "info": {
                "name": "Comprehensive Collection",
                "description": "Full feature test",
                "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
            },
            "header": [
                { "key": "X-Col-Header", "value": "col-val" }
            ],
            "event": [
                {
                    "listen": "prerequest",
                    "script": { "exec": ["console.log('col prerequest');"] }
                },
                {
                    "listen": "test",
                    "script": { "exec": ["pm.test('col test', () => {});"] }
                }
            ],
            "item": [
                {
                    "name": "Admin Folder",
                    "description": "Admin APIs",
                    "header": [
                        { "key": "x-auth-host", "value": "snbhakkiportal.rcell.me" }
                    ],
                    "event": [
                        {
                            "listen": "prerequest",
                            "script": { "exec": ["console.log('folder prerequest');"] }
                        }
                    ],
                    "item": [
                        {
                            "name": "Login",
                            "request": {
                                "method": "POST",
                                "url": {
                                    "raw": "https://api.rcell.me/login?org=rcell",
                                    "query": [
                                        { "key": "org", "value": "rcell" }
                                    ]
                                },
                                "header": [
                                    { "key": "Content-Type", "value": "application/json" }
                                ],
                                "body": {
                                    "mode": "formdata",
                                    "formdata": [
                                        { "key": "username", "value": "admin", "type": "text" },
                                        { "key": "avatar", "src": "/path/to/img.png", "type": "file" }
                                    ]
                                },
                                "protocolProfileBehavior": {
                                    "followRedirects": false,
                                    "strictSSL": true
                                }
                            },
                            "response": [
                                {
                                    "name": "Success Example",
                                    "code": 200,
                                    "status": "OK",
                                    "body": "{\"token\":\"xyz\"}",
                                    "header": [
                                        { "key": "Content-Type", "value": "application/json" }
                                    ]
                                }
                            ]
                        }
                    ]
                }
            ]
        }"#;

        let col = import_collection_v21(sample).unwrap();
        assert_eq!(col.name, "Comprehensive Collection");
        assert_eq!(col.pre_request_script, "console.log('col prerequest');");
        assert_eq!(col.test_script, "blitz.test('col test', () => {});");

        assert_eq!(col.items.len(), 1);
        let folder = match &col.items[0] {
            CollectionItem::Folder(f) => f,
            _ => panic!("expected folder"),
        };
        assert_eq!(folder.name, "Admin Folder");
        assert_eq!(folder.description, "Admin APIs");
        assert_eq!(folder.pre_request_script, "console.log('folder prerequest');");

        assert_eq!(folder.items.len(), 1);
        let req = match &folder.items[0] {
            CollectionItem::Request(r) => r,
            _ => panic!("expected request"),
        };
        assert_eq!(req.name, "Login");
        // Verify folder header inherited into request!
        assert!(req.headers.iter().any(|h| h.key.eq_ignore_ascii_case("x-auth-host") && h.value == "snbhakkiportal.rcell.me"));
        // Verify collection header inherited into request!
        assert!(req.headers.iter().any(|h| h.key.eq_ignore_ascii_case("X-Col-Header") && h.value == "col-val"));
        // Verify request's own header
        assert!(req.headers.iter().any(|h| h.key.eq_ignore_ascii_case("Content-Type") && h.value == "application/json"));

        // Verify query params imported
        assert!(req.params.iter().any(|p| p.key == "org" && p.value == "rcell"));

        // Verify form-data imported
        assert_eq!(req.body_mode, BodyMode::FormData);
        assert!(req.body_formdata.iter().any(|f| f.key == "username" && f.value == "admin" && !f.is_file));
        assert!(req.body_formdata.iter().any(|f| f.key == "avatar" && f.value == "/path/to/img.png" && f.is_file));

        // Verify protocol profile settings imported
        assert!(!req.settings.follow_redirects);
        assert!(req.settings.ssl_verify);

        // Verify saved response examples imported
        assert_eq!(req.examples.len(), 1);
        assert_eq!(req.examples[0].status, 200);
        assert_eq!(req.examples[0].body, "{\"token\":\"xyz\"}");
    }

    #[test]
    fn test_import_postman_websocket_headers() {
        let postman_json = r#"{
            "info": { "name": "WS Test" },
            "item": [
                {
                    "name": "Live Socket",
                    "request": {
                        "url": "{{hakki_socket_endpoint}}",
                        "header": [
                            { "key": "Authorization", "value": "{{ttoken_hakki}}" },
                            { "key": "x-auth-host", "value": "snbhakki.rcell.me" }
                        ]
                    }
                }
            ]
        }"#;

        let col = import_collection_v21(postman_json).expect("import postman websocket collection");
        let req = match &col.items[0] {
            CollectionItem::Request(r) => r,
            _ => panic!("expected request"),
        };

        assert_eq!(req.protocol, RequestProtocol::WebSocket);

        // Check that auto-generated Postman WebSocket headers match Postman 1:1
        let auto = req.protocol.auto_generated_headers();
        assert_eq!(auto.len(), 6);
        assert!(auto.iter().any(|(k, v)| *k == "Host" && *v == "<calculated at runtime>"));
        assert!(auto.iter().any(|(k, v)| *k == "Connection" && *v == "Upgrade"));
        assert!(auto.iter().any(|(k, v)| *k == "Upgrade" && *v == "websocket"));
        assert!(auto.iter().any(|(k, v)| *k == "Sec-WebSocket-Key" && *v == "<calculated at runtime>"));
        assert!(auto.iter().any(|(k, v)| *k == "Sec-WebSocket-Version" && *v == "13"));
        assert!(auto.iter().any(|(k, v)| *k == "Sec-WebSocket-Extensions" && *v == "permessage-deflate; client_max_window_bits"));

        // Check user custom headers are preserved
        assert!(req.headers.iter().any(|h| h.key == "Authorization" && h.value == "{{ttoken_hakki}}"));
        assert!(req.headers.iter().any(|h| h.key == "x-auth-host" && h.value == "snbhakki.rcell.me"));
    }

    #[test]
    fn upsert_keeps_requests_that_share_a_url_apart() {
        let req = |name: &str| format!(r#"{{"name":"{name}","request":{{"method":"GET","url":"{{{{baseUrl}}}}/todos/1"}}}}"#);
        let col = |items: &[&str]| {
            let items: Vec<String> = items.iter().map(|n| req(n)).collect();
            format!(r#"{{"info":{{"name":"Demo"}},"item":[{}]}}"#, items.join(","))
        };
        let mut ws = Vec::new();
        upsert_collection(&mut ws, import_collection_v21(&col(&["Failing test"])).unwrap());
        // Order matters for a greedy matcher: try both.
        for order in [["Failing test", "Broken test script"], ["Broken test script", "Failing test"]] {
            let mut ws = ws.clone();
            let stats = upsert_collection(&mut ws, import_collection_v21(&col(&order)).unwrap());
            assert_eq!((stats.updated_requests, stats.added_requests), (1, 1), "{order:?}");
            let names: Vec<_> = ws[0].items.iter().map(|i| match i {
                CollectionItem::Request(r) => r.name.clone(),
                _ => String::new(),
            }).collect();
            assert!(names.contains(&"Failing test".to_string()) && names.contains(&"Broken test script".to_string()), "{names:?}");
        }
        // A renamed request (same URL, old name gone) still updates in place.
        let stats = upsert_collection(&mut ws, import_collection_v21(&col(&["Fails on purpose"])).unwrap());
        assert_eq!((stats.updated_requests, stats.added_requests), (1, 0));
    }

    #[test]
    fn test_upsert_collection_updates_existing_without_duplicating() {
        let initial_json = r#"{
            "info": {
                "name": "AI Platform",
                "_postman_id": "11111111-1111-1111-1111-111111111111"
            },
            "item": [
                {
                    "name": "Chat",
                    "item": [
                        {
                            "name": "Stream Completion",
                            "request": {
                                "method": "POST",
                                "url": "https://api.example.com/v1/chat",
                                "header": [
                                    { "key": "X-Old", "value": "1" },
                                    "X-String-Hdr: abc"
                                ]
                            }
                        }
                    ]
                }
            ]
        }"#;
        let updated_json = r#"{
            "info": {
                "name": "AI Platform",
                "_postman_id": "11111111-1111-1111-1111-111111111111"
            },
            "item": [
                {
                    "name": "Chat",
                    "item": [
                        {
                            "name": "Stream Completion",
                            "request": {
                                "method": "POST",
                                "url": "https://api.example.com/v1/chat",
                                "header": [
                                    { "key": "X-New", "value": "2" },
                                    { "key": "X-Num", "value": 42 }
                                ]
                            }
                        },
                        {
                            "name": "List Models",
                            "request": {
                                "method": "GET",
                                "url": "https://api.example.com/v1/models"
                            }
                        }
                    ]
                }
            ]
        }"#;

        let mut workspace = Vec::new();
        let c1 = import_collection_v21(initial_json).unwrap();
        let s1 = upsert_collection(&mut workspace, c1);
        assert!(s1.created_new);
        assert_eq!(workspace.len(), 1);

        let c2 = import_collection_v21(updated_json).unwrap();
        let s2 = upsert_collection(&mut workspace, c2);
        assert!(!s2.created_new);
        assert_eq!(workspace.len(), 1, "must not duplicate collection");
        assert_eq!(s2.updated_requests, 1);
        assert_eq!(s2.added_requests, 1);

        let folder = match &workspace[0].items[0] {
            CollectionItem::Folder(f) => f,
            _ => panic!("expected folder"),
        };
        assert_eq!(folder.items.len(), 2);
        let req = match &folder.items[0] {
            CollectionItem::Request(r) => r,
            _ => panic!("expected request"),
        };
        assert!(req.headers.iter().any(|h| h.key == "X-New" && h.value == "2"));
        assert!(req.headers.iter().any(|h| h.key == "X-Num" && h.value == "42"));
    }

    #[test]
    fn export_har_entry_sanitizes_and_roundtrips() {
        let mut draft = RequestDraft::default();
        draft.method = HttpMethod::Post;
        draft.url = "https://api.example.com/v1/items?limit=10".into();
        draft.body = r#"{"ok":true}"#.into();

        let resp = crate::core::ResponseView {
            status: 201,
            status_text: "Created".into(),
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("Set-Cookie".into(), "sid=secret".into()),
            ],
            body: r#"{"id":1}"#.into(),
            elapsed_ms: 42,
            error: None,
            pipeline_log: Vec::new(),
            console_messages: Vec::new(),
            test_results: Vec::new(),
            resolved_url: "https://api.example.com/v1/items?limit=10".into(),
            sent_headers: vec![
                ("Authorization".into(), "Bearer super-secret".into()),
                ("Content-Type".into(), "application/json".into()),
            ],
            sent_body: Some(r#"{"ok":true}"#.into()),
            visualizer_html: String::new(),
            timing: crate::core::TimingBreakdown {
                dns_ms: 4,
                connect_ms: 8,
                tls_ms: 10,
                ttfb_ms: 15,
                download_ms: 5,
                total_ms: 42,
            },
            script_error: None,
        };

        let har_json = export_har_entry(Some(&draft), &resp, true);
        assert!(har_json.contains("[REDACTED]"));
        assert!(!har_json.contains("super-secret"));
        assert!(!har_json.contains("sid=secret"));

        let imported = import_har(&har_json).unwrap();
        assert_eq!(imported.items.len(), 1);
    }
}
