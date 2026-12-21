//! Anonymous daily-active telemetry via PostHog EU Cloud (opt-in, no GeoIP, zero PII).

use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::storage::JsonStore;

const POSTHOG_API_KEY: &str = "phc_pQFPgnwykagR8vjCTF9napCNouN4V77wEQZsmKdKtQGQ";
const POSTHOG_ENDPOINT: &str = "https://eu.i.posthog.com/capture/";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryState {
    pub install_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ping_date: Option<String>,
}

impl Default for TelemetryState {
    fn default() -> Self {
        Self {
            install_id: Uuid::new_v4().to_string(),
            last_ping_date: None,
        }
    }
}

/// True when telemetry has not yet been recorded for `today` (`YYYY-MM-DD` UTC).
pub fn should_ping_today(state: &TelemetryState, today: &str) -> bool {
    state.last_ping_date.as_deref() != Some(today)
}

/// Build the minimal, PII-free PostHog capture payload.
pub fn build_capture_payload(install_id: &str, version: &str, os: &str, arch: &str) -> Value {
    json!({
        "api_key": POSTHOG_API_KEY,
        "event": "app_active",
        "distinct_id": install_id,
        "properties": {
            "$lib": "blitz-desktop",
            "$geoip_disable": true,
            "app_version": version,
            "os": os,
            "arch": arch,
            "$set": {
                "app_version": version,
                "os": os,
                "arch": arch,
            },
            "$set_once": {
                "first_version": version,
            },
        }
    })
}

fn today_utc() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
}

/// Send at most one anonymous daily active ping per machine when `enabled` is true.
/// Safe to call from startup, wake-from-sleep, and background timers; runs blocking HTTP.
pub fn maybe_ping_daily(enabled: bool) -> bool {
    if !enabled
        || cfg!(test)
        || std::env::var_os("CI").is_some()
        || std::env::var_os("BLITZ_NO_TELEMETRY").is_some()
    {
        return false;
    }

    let Ok(store) = JsonStore::open(JsonStore::base_data_root()) else {
        return false;
    };

    let mut state = match store.load_telemetry_state() {
        Some(existing) if !existing.install_id.trim().is_empty() => existing,
        _ => {
            let fresh = TelemetryState::default();
            let _ = store.save_telemetry_state(&fresh);
            fresh
        }
    };

    let today = today_utc();
    if !should_ping_today(&state, &today) {
        return false;
    }

    let payload = build_capture_payload(
        &state.install_id,
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );

    let Ok(client) = reqwest::blocking::Client::builder()
        .user_agent(format!("Blitz/{}", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(6))
        .build()
    else {
        return false;
    };

    let Ok(resp) = client.post(POSTHOG_ENDPOINT).json(&payload).send() else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }

    state.last_ping_date = Some(today);
    let _ = store.save_telemetry_state(&state);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_gate_allows_once_per_day() {
        let mut st = TelemetryState {
            install_id: "test-id".into(),
            last_ping_date: None,
        };
        assert!(should_ping_today(&st, "2026-12-09"));
        st.last_ping_date = Some("2026-12-09".into());
        assert!(!should_ping_today(&st, "2026-12-09"));
        assert!(should_ping_today(&st, "2026-12-10"));
    }

    #[test]
    fn capture_payload_has_expected_fields_and_no_pii() {
        let v = build_capture_payload("uuid-123", "0.2.40", "macos", "aarch64");
        assert_eq!(v["api_key"], POSTHOG_API_KEY);
        assert_eq!(v["event"], "app_active");
        assert_eq!(v["distinct_id"], "uuid-123");
        assert_eq!(v["properties"]["app_version"], "0.2.40");
        assert_eq!(v["properties"]["$geoip_disable"], true);
        assert_eq!(v["properties"]["os"], "macos");
        assert_eq!(v["properties"]["arch"], "aarch64");
        assert_eq!(v["properties"]["$set_once"]["first_version"], "0.2.40");
    }
}
