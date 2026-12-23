//! Policy guardrails for the Blitz MCP server.
//!
//! Loaded from (in priority order):
//! 1. `BLITZ_MCP_POLICY` env var path
//! 2. `.blitz/policy.yaml` or `.blitz/policy.yml` in current working directory
//! 3. `~/.blitz/policy.yaml` or `~/.blitz/policy.yml`
//!
//! Also respects `blitz mcp --read-only` (via `set_read_only_override(true)`)
//! and `BLITZ_MCP_READ_ONLY=1|true`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use serde_json::Value as JsonValue;
use url::Url;

static READ_ONLY_OVERRIDE: AtomicBool = AtomicBool::new(false);

pub fn set_read_only_override(enabled: bool) {
    READ_ONLY_OVERRIDE.store(enabled, Ordering::SeqCst);
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct McpPolicy {
    /// Block mutating MCP tools and non-GET/HEAD/OPTIONS HTTP requests.
    pub read_only: bool,
    /// If non-empty, outbound URLs must match at least one host pattern (e.g. `localhost`, `*.staging.dev`).
    pub allow_hosts: Vec<String>,
    /// Outbound URLs matching any host pattern are blocked (e.g. `*.prod.example.com`).
    pub deny_hosts: Vec<String>,
    /// HTTP methods blocked for outbound execution (e.g. `["DELETE", "PUT"]`).
    pub deny_methods: Vec<String>,
    /// Exact MCP tool names blocked (e.g. `["blitz_delete_collection"]`).
    pub deny_tools: Vec<String>,
}

const MUTATING_TOOLS: &[&str] = &[
    "blitz_set_env_var",
    "blitz_set_active_environment",
    "blitz_upsert_request",
    "blitz_import_curl",
    "blitz_delete_request",
    "blitz_create_environment",
    "blitz_delete_environment",
    "blitz_create_collection",
    "blitz_update_collection",
    "blitz_delete_collection",
    "blitz_create_folder",
    "blitz_update_folder",
    "blitz_delete_folder",
    "blitz_rename_item",
    "blitz_move_item",
    "blitz_duplicate_item",
    "blitz_sort_collection",
    "blitz_clear_history",
    "blitz_import_har",
    "blitz_import_collection",
    "blitz_set_collection_var",
    "blitz_sync_openapi",
    "blitz_start_mock",
    "blitz_stop_mock",
    "blitz_run_collection",
    "blitz_save_runner_preset",
    "blitz_delete_runner_preset",
    "blitz_upsert_capture",
    "blitz_delete_capture",
    "blitz_perf_test",
    "blitz_websocket_send",
    "blitz_websocket_connect",
    "blitz_websocket_session_send",
    "blitz_websocket_close",
    "blitz_grpc_unary",
    "blitz_mqtt_publish",
    "blitz_socketio_emit",
    "blitz_mcp_call",
];

impl McpPolicy {
    pub fn from_yaml_str(raw: &str) -> Result<Self, String> {
        serde_yaml::from_str::<Self>(raw).map_err(|e| format!("Invalid MCP policy YAML: {e}"))
    }

    /// Enforce policy against a tool invocation.
    /// `resolved_target` is optional `(method, url)` resolved from a stored request (e.g. `blitz_send_request`).
    pub fn check_tool(
        &self,
        name: &str,
        args: &JsonValue,
        resolved_target: Option<(&str, &str)>,
    ) -> Result<(), String> {
        if self.deny_tools.iter().any(|t| t.eq_ignore_ascii_case(name)) {
            return Err(format!("Blocked by MCP policy: tool '{name}' is in deny_tools"));
        }

        if self.read_only && MUTATING_TOOLS.iter().any(|t| t.eq_ignore_ascii_case(name)) {
            return Err(format!(
                "Blocked by MCP policy (read_only): mutating tool '{name}' is not allowed"
            ));
        }

        // Check cookies mutation in read_only mode
        if self.read_only && name.eq_ignore_ascii_case("blitz_manage_cookies") {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("list");
            if !matches!(action, "list" | "get") {
                return Err(format!(
                    "Blocked by MCP policy (read_only): cookie action '{action}' is not allowed"
                ));
            }
        }

        let method = args
            .get("method")
            .and_then(|v| v.as_str())
            .or_else(|| resolved_target.map(|(m, _)| m));

        if let Some(m) = method {
            let m_up = m.trim().to_ascii_uppercase();
            if self.read_only && !matches!(m_up.as_str(), "GET" | "HEAD" | "OPTIONS") {
                return Err(format!(
                    "Blocked by MCP policy (read_only): HTTP method '{m_up}' is not allowed"
                ));
            }
            if self.deny_methods.iter().any(|dm| dm.trim().eq_ignore_ascii_case(&m_up)) {
                return Err(format!(
                    "Blocked by MCP policy: HTTP method '{m_up}' is in deny_methods"
                ));
            }
        }

        let raw_url = args
            .get("url")
            .and_then(|v| v.as_str())
            .or_else(|| args.get("endpoint").and_then(|v| v.as_str()))
            .or_else(|| args.get("broker").and_then(|v| v.as_str()))
            .or_else(|| resolved_target.map(|(_, u)| u));

        if let Some(u) = raw_url {
            if let Some(host) = extract_host(u) {
                if self.deny_hosts.iter().any(|p| host_matches(p, &host)) {
                    return Err(format!(
                        "Blocked by MCP policy: host '{host}' matches deny_hosts"
                    ));
                }
                if !self.allow_hosts.is_empty()
                    && !self.allow_hosts.iter().any(|p| host_matches(p, &host))
                {
                    return Err(format!(
                        "Blocked by MCP policy: host '{host}' is not in allow_hosts"
                    ));
                }
            }
        }

        Ok(())
    }
}

pub fn load_active_policy() -> Result<McpPolicy, String> {
    let mut policy = if let Ok(path) = std::env::var("BLITZ_MCP_POLICY") {
        let p = PathBuf::from(path);
        let raw = std::fs::read_to_string(&p)
            .map_err(|e| format!("Failed to read BLITZ_MCP_POLICY ({}): {e}", p.display()))?;
        McpPolicy::from_yaml_str(&raw)?
    } else if let Some(p) = find_policy_file() {
        let raw = std::fs::read_to_string(&p)
            .map_err(|e| format!("Failed to read MCP policy ({}): {e}", p.display()))?;
        McpPolicy::from_yaml_str(&raw)?
    } else {
        McpPolicy::default()
    };

    if READ_ONLY_OVERRIDE.load(Ordering::SeqCst)
        || env_truthy("BLITZ_MCP_READ_ONLY")
    {
        policy.read_only = true;
    }
    Ok(policy)
}

fn env_truthy(key: &str) -> bool {
    std::env::var(key)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn find_policy_file() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        for name in [".blitz/policy.yaml", ".blitz/policy.yml"] {
            let p = cwd.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        for name in [".blitz/policy.yaml", ".blitz/policy.yml"] {
            let p = home.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn default_policy_yaml_example() -> &'static str {
    "# Blitz MCP Guardrail Policy (.blitz/policy.yaml)\n\
     read_only: false\n\
     allow_hosts:\n\
       - localhost\n\
       - 127.0.0.1\n\
       - \"*.staging.internal\"\n\
     deny_hosts:\n\
       - \"*.prod.example.com\"\n\
     deny_methods:\n\
       - DELETE\n\
     deny_tools:\n\
       - blitz_delete_collection\n"
}

fn extract_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(u) = Url::parse(trimmed) {
        if let Some(h) = u.host_str() {
            return Some(h.to_ascii_lowercase());
        }
    }
    // Handle schemeless host:port or host/path
    let without_scheme = trimmed.split("://").nth(1).unwrap_or(trimmed);
    let authority = without_scheme.split('/').next().unwrap_or("");
    let host = authority.split('@').next_back().unwrap_or("");
    let host_only = host.split(':').next().unwrap_or("").trim();
    if host_only.is_empty() || host_only.contains("{{") {
        None
    } else {
        Some(host_only.to_ascii_lowercase())
    }
}

fn host_matches(pattern: &str, host: &str) -> bool {
    let p = pattern.trim().to_ascii_lowercase();
    let h = host.trim().to_ascii_lowercase();
    if p == "*" || p == h {
        return true;
    }
    if let Some(suffix) = p.strip_prefix("*.") {
        return h == suffix || h.ends_with(&format!(".{suffix}"));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn read_only_blocks_mutations_and_post() {
        let policy = McpPolicy {
            read_only: true,
            ..Default::default()
        };
        assert!(policy.check_tool("blitz_list_collections", &json!({}), None).is_ok());
        assert!(policy
            .check_tool("blitz_execute_http", &json!({"method": "GET", "url": "https://example.com"}), None)
            .is_ok());
        assert!(policy
            .check_tool("blitz_execute_http", &json!({"method": "POST", "url": "https://example.com"}), None)
            .is_err());
        assert!(policy
            .check_tool("blitz_delete_collection", &json!({}), None)
            .is_err());
    }

    #[test]
    fn host_allow_and_deny_lists() {
        let policy = McpPolicy::from_yaml_str(
            "allow_hosts:\n  - localhost\n  - \"*.staging.dev\"\ndeny_hosts:\n  - api.prod.dev\n",
        )
        .expect("parse yaml");

        assert!(policy
            .check_tool("blitz_execute_http", &json!({"method": "GET", "url": "http://localhost:3000/ping"}), None)
            .is_ok());
        assert!(policy
            .check_tool("blitz_execute_http", &json!({"method": "GET", "url": "https://v1.staging.dev/users"}), None)
            .is_ok());
        assert!(policy
            .check_tool("blitz_execute_http", &json!({"method": "GET", "url": "https://api.prod.dev/users"}), None)
            .is_err());
        assert!(policy
            .check_tool("blitz_execute_http", &json!({"method": "GET", "url": "https://evil.com/steal"}), None)
            .is_err());
    }

    #[test]
    fn deny_methods_and_resolved_target() {
        let policy = McpPolicy::from_yaml_str("deny_methods:\n  - DELETE\ndeny_tools:\n  - blitz_clear_history\n")
            .expect("parse yaml");
        assert!(policy.check_tool("blitz_clear_history", &json!({}), None).is_err());
        assert!(policy
            .check_tool("blitz_send_request", &json!({}), Some(("DELETE", "http://localhost:8080/item/1")))
            .is_err());
        assert!(policy
            .check_tool("blitz_send_request", &json!({}), Some(("GET", "http://localhost:8080/item/1")))
            .is_ok());
    }
}
