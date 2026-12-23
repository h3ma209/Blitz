//! Release notes and post-update "What's New" helpers for Blitz.

use std::sync::OnceLock;

use serde::Deserialize;

use crate::core::updater::{CURRENT_VERSION, GITHUB_REPO};

const WHATS_NEW_JSON: &str = include_str!("../../assets/whats_new.json");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseSection {
    pub title: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub credit: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub action_label: Option<String>,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseEntry {
    pub version: String,
    pub date: String,
    pub headline: String,
    pub summary: String,
    pub sections: Vec<ReleaseSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteReleaseNote {
    pub tag: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub published_at: String,
}

#[derive(Deserialize)]
struct GitHubReleaseItem {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    draft: Option<bool>,
    prerelease: Option<bool>,
}

/// Returns true when the current app version differs from `last_seen_version`,
/// indicating an update (or fresh install) completed and What's New should open.
pub fn should_open_whats_new(last_seen_version: &str, current_version: &str) -> bool {
    let seen = last_seen_version.trim().trim_start_matches('v');
    let cur = current_version.trim().trim_start_matches('v');
    !cur.is_empty() && seen != cur
}

/// Fetch recent non-draft GitHub release notes for live changelog inspection.
pub fn fetch_github_release_notes(limit: usize) -> Result<Vec<RemoteReleaseNote>, String> {
    let url = format!(
        "https://api.github.com/repos/{GITHUB_REPO}/releases?per_page={}",
        limit.clamp(1, 20)
    );
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("Blitz/{CURRENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| format!("HTTP client: {e}"))?;
    let resp = client
        .get(&url)
        .send()
        .map_err(|e| format!("Request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API returned {}", resp.status()));
    }
    let raw: Vec<GitHubReleaseItem> = resp.json().map_err(|e| format!("Invalid JSON: {e}"))?;
    Ok(raw
        .into_iter()
        .filter(|r| !r.draft.unwrap_or(false) && !r.prerelease.unwrap_or(false))
        .map(|r| RemoteReleaseNote {
            tag: r.tag_name.clone(),
            name: r.name.unwrap_or(r.tag_name),
            body: r.body.unwrap_or_default(),
            html_url: r.html_url,
            published_at: r.published_at.unwrap_or_default(),
        })
        .collect())
}

/// Built-in curated release notes loaded from `assets/whats_new.json` (works offline).
pub fn release_notes() -> &'static [ReleaseEntry] {
    static NOTES: OnceLock<Vec<ReleaseEntry>> = OnceLock::new();
    NOTES.get_or_init(|| {
        serde_json::from_str(WHATS_NEW_JSON).expect("assets/whats_new.json must be valid")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_open_when_version_changes_or_unset() {
        assert!(should_open_whats_new("", "0.2.26"));
        assert!(should_open_whats_new("0.2.25", "0.2.26"));
        assert!(should_open_whats_new("v0.2.25", "0.2.26"));
        assert!(!should_open_whats_new("0.2.26", "0.2.26"));
        assert!(!should_open_whats_new("v0.2.26", "0.2.26"));
    }

    #[test]
    fn built_in_release_notes_are_nonempty() {
        let notes = release_notes();
        assert!(!notes.is_empty());
        assert_eq!(
            notes[0].version, CURRENT_VERSION,
            "newest assets/whats_new.json entry must match Cargo.toml CURRENT_VERSION"
        );
        assert!(notes
            .iter()
            .all(|n| !n.version.is_empty() && !n.sections.is_empty()));
    }
}
