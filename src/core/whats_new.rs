//! Release notes and post-update "What's New" helpers for Blitz.

use serde::Deserialize;

use crate::core::updater::{CURRENT_VERSION, GITHUB_REPO};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseSection {
    pub title: &'static str,
    pub items: &'static [&'static str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseEntry {
    pub version: &'static str,
    pub date: &'static str,
    pub headline: &'static str,
    pub summary: &'static str,
    pub sections: &'static [ReleaseSection],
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

/// Built-in curated release notes shipped with Blitz (works offline immediately after update).
pub fn release_notes() -> &'static [ReleaseEntry] {
    RELEASE_NOTES
}

static RELEASE_NOTES: &[ReleaseEntry] = &[
    ReleaseEntry {
        version: "0.2.40",
        date: "2026-12-08",
        headline: "Windows Icon & Clipboard Fix + Wake-from-Sleep Update Checker",
        summary: "Embedded the Blitz app icon into Windows executables, fixed all Copy buttons on Windows using native Win32 clipboard, and added randomized background + wake-from-sleep update checks.",
        sections: &[
            ReleaseSection {
                title: "Windows",
                items: &[
                    "Embedded multi-size Blitz icon (16/32/48/256px) into blitz.exe and Start Menu shortcuts",
                    "Fixed Copy response body and all clipboard actions on Windows using native Win32 CF_UNICODETEXT",
                ],
            },
            ReleaseSection {
                title: "Updates",
                items: &[
                    "Check for updates on randomized 3–6 hour intervals during long-running sessions",
                    "Trigger wall-clock update check on window focus after sleep/hibernate without duplicate modal popups",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.39",
        date: "2026-12-08",
        headline: "No Flashing Console Windows on Windows & Window Position Persistence",
        summary: "Suppressed transient console windows from background CLI tools on Windows and added persistent window position, size, and maximized state across launches.",
        sections: &[
            ReleaseSection {
                title: "Windows & Desktop",
                items: &[
                    "Set CREATE_NO_WINDOW on background git, openssl, MCP, and updater child processes on Windows",
                    "Save and restore window position, size, and maximized state across restarts with off-screen monitor recovery",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.38",
        date: "2026-12-07",
        headline: "Windows GUI Launch Fix (No Extra Console Window)",
        summary: "Launching Blitz from Windows File Explorer no longer opens a separate black console window, while CLI and MCP commands (`blitz run`, `blitz mcp`) continue to attach cleanly to terminal/stdio streams.",
        sections: &[
            ReleaseSection {
                title: "Windows",
                items: &[
                    "Set Windows GUI subsystem on release builds so double-clicking blitz.exe opens only the desktop app",
                    "Attach to parent console for CLI commands while preserving redirected stdin/stdout/stderr handles for `blitz mcp` and file redirection",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.37",
        date: "2026-12-06",
        headline: "Cleaner Workbench UI, Zen Mode & Cross-OS Dependency Checks",
        summary: "Decluttered the Response pane and Top/URL bars, added Zen Mode (⌘⇧\\), memoized JSON formatting with debounced search/filter, moved sidebar item actions to right-click, and hardened cross-OS installers.",
        sections: &[
            ReleaseSection {
                title: "UI & Performance",
                items: &[
                    "Consolidated Response Body into Pretty/Raw/Preview segmented pills, added tab counts, and moved secondary actions into a compact ⋯ menu",
                    "Added centered ⌘K search pill in TopBar, compact cURL/code split button and Save indicator in URL bar, and Zen Mode (⌘⇧\\)",
                    "Memoized Pretty JSON rendering and debounced response search/JSONPath filtering; removed inline sidebar hover buttons in favor of right-click and fixed context menu stacking",
                ],
            },
            ReleaseSection {
                title: "Installers & Build Tooling",
                items: &[
                    "Added cross-OS dependency preflight checks and auto-installers (scripts/check-deps.sh, scripts/check-deps.ps1, install.sh, install.ps1) with structured error logging",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.36",
        date: "2026-12-06",
        headline: "MCP Policy Guardrails, Agent Onboarding & Mock Fault Injection",
        summary: "Added YAML/CLI policy guardrails for the MCP server, `blitz agent init` for repo onboarding, latency/error fault injection in the local mock server, and updated docs/SEO.",
        sections: &[
            ReleaseSection {
                title: "AI Agents & MCP",
                items: &[
                    "MCP policy guardrails (.blitz/policy.yaml, BLITZ_MCP_POLICY, and `blitz mcp --read-only`) with host allow/deny lists, method blocks, and tool restrictions",
                    "New `blitz agent init` command to generate/update AGENTS.md and CLAUDE.md with workspace collections, environment keys, and CLI/MCP quickstart",
                ],
            },
            ReleaseSection {
                title: "Mock Server & Docs",
                items: &[
                    "Added latency (`delay_ms`) and probabilistic error (`error_rate`, `error_status`, `error_body`) fault injection to the local mock server and `blitz_start_mock`",
                    "Updated web docs, sitemap/robots, and release metadata to v0.2.36",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.35",
        date: "2026-12-03",
        headline: "OAuth2 PKCE & Device Code, OS Keychain Vault, HAR Export & Bug Fixes",
        summary: "Added OAuth2 PKCE (S256), Device Code flow & auto-refresh, OS Keychain vault backing, HAR 1.2 Timeline export, and fixed query param duplication, variable-field caret drift, and Arch Linux libxdo startup.",
        sections: &[
            ReleaseSection {
                title: "Auth, Vault & Sharing",
                items: &[
                    "OAuth2 PKCE (S256), Device Authorization (Device Code) flow, expiry tracking, and automatic token refresh before send",
                    "OS Keychain vault backing in Vars -> Vault with one-click Local -> Keychain migration",
                    "Copy HAR and Export HAR (1.2) in Response -> Timeline with sensitive auth/cookie headers redacted",
                ],
            },
            ReleaseSection {
                title: "Bug Fixes (#4, #5, #6)",
                items: &[
                    "Fixed duplicated query parameters when sending requests after URL <-> Params sync (#6)",
                    "Aligned {{variable}} highlight mirror and input typography/padding + scroll sync so the caret tracks text accurately (#5)",
                    "Replaced hard libxdo.so.3 linkage on Linux with runtime dlopen shim supporting libxdo.so.4 (Arch Linux), libxdo.so.3, or Wayland-only systems (#4)",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.34",
        date: "2026-12-02",
        headline: "Browser-Style Tab & Navigation Shortcuts",
        summary: "Added global capture-phase browser shortcuts so Cmd/Ctrl+W, Cmd/Ctrl+T, Cmd/Ctrl+L, tab cycling, and Send/Save work reliably regardless of focus.",
        sections: &[
            ReleaseSection {
                title: "Keyboard Shortcuts",
                items: &[
                    "Cmd/Ctrl+W closes the active tab (or open stage page); Cmd/Ctrl+T opens a new request tab",
                    "Cmd/Ctrl+L focuses and selects the URL bar; Cmd/Ctrl+R or Cmd/Ctrl+Enter sends/cancels the request; Cmd/Ctrl+S saves",
                    "Ctrl+Tab / Ctrl+Shift+Tab, Cmd/Ctrl+Shift+[ / ], Cmd/Ctrl+Alt+Left/Right, and Cmd/Ctrl+1..9 switch tabs",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.33",
        date: "2026-12-02",
        headline: "Toolbar Menu Fix & UI Polish",
        summary: "Fixed top-bar File/Tools/View/Cloud dropdown menu clicks blocked by portal layer stacking context.",
        sections: &[
            ReleaseSection {
                title: "UI Fixes",
                items: &[
                    "Removed .app-portal-layer z-index stacking context so top-bar dropdown menus render above their dismiss backdrop and remain clickable",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.32",
        date: "2026-12-02",
        headline: "VS Code Theme Import, Modal Focus Isolation & UI Fixes",
        summary: "Separated CSS color & theme tokens with light-mode fixes, added VS Code theme import inside the Theme Selector, enforced strict modal focus priority, and fixed theme persistence & editor/URL layout bugs.",
        sections: &[
            ReleaseSection {
                title: "Themes & Light Mode",
                items: &[
                    "Import VS Code color themes (.json / .jsonc) directly from the Theme Selector menu, Settings, or Command Palette",
                    "Extracted base tokens (colors.css) & built-in palettes (themes.css) and fixed light-mode contrast across Settings, Undo/Redo, Modals, & Code Editors",
                    "Fixed selected theme persistence across restarts (including GitHub Light / GitHub Dark HC) and workspace switches",
                ],
            },
            ReleaseSection {
                title: "UI, Modals & Editor Fixes",
                items: &[
                    "Priority modal isolation: opening any modal or Command Palette blocks background interaction until dismissed",
                    "Added adjustable height (+/- controls & drag handle) for JSON & code editors plus Beautify JSON error feedback",
                    "Fixed URL & KV variable highlight clipping and restored full-width/height row-oriented Request/Response layout",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.30",
        date: "2026-11-30",
        headline: "NL Command Palette, 4xx/5xx Diagnose & Fix & GraphQL Explorer",
        summary: "Added natural-language request search in Command Palette, 1-click 4xx/5xx response diagnosis & fixes, GraphQL Schema Explorer, Homebrew cask updates, and desktop UI polish.",
        sections: &[
            ReleaseSection {
                title: "Productivity & Diagnostics",
                items: &[
                    "Natural-language request search in Command Palette (Cmd/Ctrl+K) and 4xx/5xx Diagnose & Fix suggestions in Response Viewer",
                    "Built-in GraphQL Schema Explorer and desktop polish across dropdowns, Pretty selection, gRPC, & Docs tabs",
                    "Updated Homebrew cask, GitHub Sponsors/Solana links, and install.sh tag resolution",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.29",
        date: "2026-11-29",
        headline: "Local 3-OS Release Pipeline & Updated Install Docs",
        summary: "Added local macOS/Linux/Windows cross-release pipeline, updated README & website screenshots, and fixed install download links.",
        sections: &[
            ReleaseSection {
                title: "Distribution & Docs",
                items: &[
                    "Updated README and blitz website with new Workbench, Socket Deck, Team Git, Environments, and Runner screenshots",
                    "Fixed direct download links and SHA256SUMS pointers across docs/index.html and docs/docs.html",
                    "Added scripts/release-local.sh for local macOS, Linux (Docker), and Windows (cargo-xwin) release builds",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.28",
        date: "2026-11-29",
        headline: "Light Mode Polish, Slash-Path Command Palette & Hover Fixes",
        summary: "Fixed light-mode console & empty-state contrast, Send button hover specificity, URL variable hover bounds, and added slash-path request search in Command Palette.",
        sections: &[
            ReleaseSection {
                title: "UI & UX Improvements",
                items: &[
                    "Command Palette (Cmd/Ctrl+K): type a slash path like col/folder/request (e.g. hakki/admin/login) to search and jump straight to matching requests",
                    "Light mode fixes: theme-aware Console bar/body/log levels and .app-shell alias propagation for Ready to Send & keyboard shortcut chips",
                    "Fixed Send/Primary button hover specificity and light-mode hover contrast across Theme Menu, Runner, Code Actions, and Team tabs",
                    "Fixed URL bar variable hover popover so it only opens when hovering over the {{variable}} text itself",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.27",
        date: "2026-11-29",
        headline: "UI Polish: Crisp Lucide Icons & Button Contrast Fixes",
        summary: "Replaced tiny Unicode glyphs with crisp Lucide icon pack icons, fixed light-on-light secondary/disabled button contrast, and cleaned up the top bar.",
        sections: &[
            ReleaseSection {
                title: "UI & Styling Fixes",
                items: &[
                    "Fixed global .btn, .btn-secondary, .btn-sm, .btn-tag, and :disabled button styling & contrast (OpenAPI Sync, Swagger UI export, Settings, What's New, Response viewer)",
                    "Added missing CSS compatibility variables (--bg-surface, --surface-2, --accent-fg, etc.) for consistent dark/theme rendering",
                    "Replaced tiny inline +, ×, ✕, arrow, and chevron glyphs across Console, Tabs, Sidebar, Top Bar, Modals, Request Builder, Runner, and Env Diff with Lucide ActionIcons",
                    "Removed misplaced New Session Window icon button next to Vars (remains available in the File menu)",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.26",
        date: "2026-11-24",
        headline: "Post-Update What's New Stage Tab",
        summary: "Automatically opens a dedicated What's New tab in the main workbench after updating Blitz, detailing new features, fixes, and quick links.",
        sections: &[
            ReleaseSection {
                title: "New Features",
                items: &[
                    "What's New stage tab opens automatically after finishing an update (tracked via last_seen_version in settings)",
                    "Version timeline lets you browse recent Blitz releases offline plus load live GitHub Release Notes on demand",
                    "Quick-launch shortcuts to jump straight into Settings, Environments, Runner, and Lint",
                    "Command Palette (Cmd/Ctrl+K) command: What's New / Release Notes",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.25",
        date: "2026-11-24",
        headline: "Full MCP Collection, Folder & Request Management",
        summary: "AI agents connected via Blitz MCP can now create, edit, rename, move, reorder, duplicate, and sort collections, folders, and requests.",
        sections: &[
            ReleaseSection {
                title: "MCP Server",
                items: &[
                    "blitz_create_collection & blitz_update_collection — manage name, description, favorite, icon, color, scripts, and auth",
                    "blitz_update_folder — edit folder name, description, pre_request_script, test_script, and auth",
                    "blitz_rename_item — rename any collection, folder, or request by UUID, name, or Parent/Child path",
                    "blitz_move_item — reparent folders/requests across or within collections, reorder before a sibling or at a 0-based position",
                    "blitz_duplicate_item — deep-clone collections, folders, or requests in-place with fresh IDs",
                    "blitz_sort_collection — sort folders, collections, or all collections (folders_first_asc, name_asc/desc, method_order, etc.)",
                    "blitz_create_folder now accepts optional position index",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.24",
        date: "2026-11-24",
        headline: "Virtualized Large Lists, Git Switch Guard & Conflict Line Diff",
        summary: "Smoother scrolling on large collections/diffs, safer Git repo switching, and line-by-line conflict inspection.",
        sections: &[
            ReleaseSection {
                title: "Performance & UI",
                items: &[
                    "Virtualized Runner, Environment Diff, and Lint lists (>100 rows) for snappy rendering on huge workspaces",
                    "Clickable active Git repo + branch pill in the top bar",
                    "Conflict Resolver now supports Line Diff and Side-by-Side view toggles",
                ],
            },
            ReleaseSection {
                title: "Cloud Sync & Stability",
                items: &[
                    "Git repo switch guard confirms before discarding dirty tabs or uncommitted changes",
                    "Fixed Windows path sanitization in cloud sync multi-user workspace initialization",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.23",
        date: "2026-11-24",
        headline: "Stage Tabs for Runner, Performance, Team & Lint",
        summary: "Moved workspace tools out of cramped modals into full-width main stage tabs with improved split layouts.",
        sections: &[
            ReleaseSection {
                title: "Workspace Stage",
                items: &[
                    "Runner, Performance, Team Activity, and Lint now open as closable main stage tabs",
                    "Runner Execution Sequence fills the right pane pre-run with Results / Execution Sequence switcher",
                    "Environments Diff & Drift fills full stage height with a draggable Baseline/Target column resizer",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.22",
        date: "2026-11-24",
        headline: "Environments Stage Tab & Z-Index Layering",
        summary: "Dedicated Environments & Vault stage tab plus strict modal/palette/toast z-index hierarchy.",
        sections: &[
            ReleaseSection {
                title: "UI & Cloud Sync",
                items: &[
                    "Environments & Vault moved into main stage tab strip (supports close button, middle-click, Cmd/Ctrl+W)",
                    "Strict z-index hierarchy across top bar, modals, Command Palette, confirms, and toasts",
                    "Remote URL comparison ignores embedded userinfo credentials so token-authenticated origins match cleanly",
                ],
            },
        ],
    },
    ReleaseEntry {
        version: "0.2.21",
        date: "2026-11-24",
        headline: "Per-Remote Git Sync Isolation & Script/Editor Fixes",
        summary: "Isolated clone directories per Git remote, Recent Git Repositories switcher, and smoother code editing.",
        sections: &[
            ReleaseSection {
                title: "Cloud Sync & Runtime",
                items: &[
                    "Per-remote isolated clone directories under cloud-repos/<slug>-<hash8> + Recent Git Repositories MRU switcher",
                    "Auto-detects remote default branch via git ls-remote --symref",
                    "Post-response scripts now receive resolved & comment-stripped request body/headers",
                    "Fixed WebKit Enter/Tab scroll jumps and autocomplete Enter handling in code editors",
                ],
            },
        ],
    },
];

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
            "newest RELEASE_NOTES entry must match Cargo.toml CURRENT_VERSION"
        );
        assert!(notes.iter().all(|n| !n.version.is_empty() && !n.sections.is_empty()));
    }
}
