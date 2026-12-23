//! App + per-request HTTP settings (proxy, TLS, timeout, client certs).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::core::vscode_theme::CustomTheme;

/// Per-request send options (timeout / redirects / TLS verify).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestSettings {
    /// Request timeout in milliseconds (0 = no timeout).
    pub timeout_ms: u64,
    pub follow_redirects: bool,
    /// When false, skip TLS certificate verification (insecure).
    pub ssl_verify: bool,
}

impl Default for RequestSettings {
    fn default() -> Self {
        Self {
            timeout_ms: 30_000,
            follow_redirects: true,
            ssl_verify: true,
        }
    }
}

/// Proxy mode for the HTTP client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    /// Use `HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY` env vars when set.
    #[default]
    Env,
    /// No proxy.
    None,
    /// Custom `host:port` (optional scheme; defaults to http).
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProxySettings {
    pub mode: ProxyMode,
    /// e.g. `127.0.0.1:8080` or `http://127.0.0.1:8080`
    pub host_port: String,
}

/// Client certificate stub — path persisted; wired when PEM identity available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ClientCertSettings {
    /// Path to PEM (cert + key) or PKCS#12 — TODO wire identity into reqwest.
    pub cert_path: String,
    /// Optional passphrase (prefer secret:// / vault later).
    pub passphrase: String,
    pub enabled: bool,
}

fn default_ui_font_size_px() -> u32 {
    13
}

fn default_input_font_size_px() -> u32 {
    14
}

fn default_editor_font_size_px() -> u32 {
    14
}

fn default_response_font_size_px() -> u32 {
    14
}

fn default_sidebar_width_px() -> u32 {
    268
}

fn default_request_pane_height_px() -> u32 {
    // 0 = auto 60% request / 40% response default split
    0
}

fn default_request_split_pct() -> u32 {
    UiSettings::DEFAULT_SPLIT_PCT
}

fn default_console_height_px() -> u32 {
    148
}

fn default_tab_size() -> u32 {
    2
}

fn default_wrap_editor_text() -> bool {
    true
}

fn default_show_status_bar() -> bool {
    true
}

fn default_splash_min_ms() -> u32 {
    80
}

fn default_history_collapsed() -> bool {
    true
}

pub fn default_zoom_percent() -> u32 {
    100
}

pub fn default_toolbar_height_px() -> u32 {
    UiSettings::DEFAULT_TOOLBAR_HEIGHT_PX
}

fn default_console_log_error_payloads() -> bool {
    true
}

/// Padding density for workbench chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiDensity {
    #[default]
    Comfortable,
    Compact,
}

/// Logical grouping for theme dropdown picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeGroup {
    pub category: &'static str,
    pub themes: &'static [UiTheme],
}

/// Workbench color theme (class token on `.app-shell`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiTheme {
    /// Dark glass + Spotify green accent (default).
    #[default]
    Spotify,
    /// Linear Studio Dark — hyper-refined midnight zinc & electric iris.
    Linear,
    /// Atom/VS Code One Dark Pro — iconic charcoal & crisp syntax spectrum.
    OneDarkPro,
    /// Tokyo Night — deep indigo night & electric sapphire accents.
    TokyoNight,
    /// Dracula — classic midnight purple & vibrant neon pastels.
    Dracula,
    /// Catppuccin Mocha — warm espresso dark & pastel mauve accents.
    CatppuccinMocha,
    /// Nord — arctic polar night & frost cyan accents.
    Nord,
    /// Gruvbox Dark — retro warm charcoal & amber-orange contrast.
    GruvboxDark,
    /// GitHub Light — clean crisp daylight surfaces & GitHub blue.
    GitHubLight,
    /// Solarized Light — warm parchment low-strain daylight palette.
    SolarizedLight,
    /// GitHub Dark High Contrast — WCAG AAA dark accessibility theme.
    GitHubDarkHc,
}

impl UiTheme {
    /// Stable snake_case serialization key.
    pub fn serde_key(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::Linear => "linear",
            Self::OneDarkPro => "one_dark_pro",
            Self::TokyoNight => "tokyo_night",
            Self::Dracula => "dracula",
            Self::CatppuccinMocha => "catppuccin_mocha",
            Self::Nord => "nord",
            Self::GruvboxDark => "gruvbox_dark",
            Self::GitHubLight => "github_light",
            Self::SolarizedLight => "solarized_light",
            Self::GitHubDarkHc => "github_dark_hc",
        }
    }

    /// Parse from snake_case key (accepts canonical keys and legacy serde keys, falls back to `Spotify`).
    pub fn from_key(key: &str) -> Self {
        let norm = key.trim().to_ascii_lowercase();
        match norm.as_str() {
            "git_hub_light" => Self::GitHubLight,
            "git_hub_dark_hc" => Self::GitHubDarkHc,
            other => Self::all()
                .iter()
                .copied()
                .find(|t| t.serde_key() == other)
                .unwrap_or(Self::Spotify),
        }
    }

    /// CSS class on `.app-shell` (e.g. `theme-spotify`).
    pub fn class_token(self) -> &'static str {
        match self {
            Self::Spotify => "theme-spotify",
            Self::Linear => "theme-linear",
            Self::OneDarkPro => "theme-one-dark-pro",
            Self::TokyoNight => "theme-tokyo-night",
            Self::Dracula => "theme-dracula",
            Self::CatppuccinMocha => "theme-catppuccin-mocha",
            Self::Nord => "theme-nord",
            Self::GruvboxDark => "theme-gruvbox-dark",
            Self::GitHubLight => "theme-github-light",
            Self::SolarizedLight => "theme-solarized-light",
            Self::GitHubDarkHc => "theme-github-dark-hc",
        }
    }

    /// Structural layout family — palette-only theming keeps component geometry invariant.
    pub fn chassis_token(self) -> Option<&'static str> {
        None
    }

    /// Human label for Settings dropdown.
    pub fn label(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify (default)",
            Self::Linear => "Linear (Studio Dark)",
            Self::OneDarkPro => "One Dark Pro",
            Self::TokyoNight => "Tokyo Night",
            Self::Dracula => "Dracula",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::Nord => "Nord",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::GitHubLight => "GitHub Light",
            Self::SolarizedLight => "Solarized Light",
            Self::GitHubDarkHc => "GitHub Dark HC",
        }
    }

    /// Palette subtitle / description.
    pub fn description(self) -> &'static str {
        match self {
            Self::Spotify => "Calm charcoal & smooth Spotify green",
            Self::Linear => "Midnight zinc & electric iris",
            Self::OneDarkPro => "Atom charcoal & crisp syntax",
            Self::TokyoNight => "Deep indigo & sapphire neon",
            Self::Dracula => "Midnight purple & vibrant pastels",
            Self::CatppuccinMocha => "Warm espresso & pastel mauve",
            Self::Nord => "Arctic polar night & frost cyan",
            Self::GruvboxDark => "Retro warm charcoal & amber",
            Self::GitHubLight => "Crisp daylight & GitHub blue",
            Self::SolarizedLight => "Warm parchment & low-strain ink",
            Self::GitHubDarkHc => "High-contrast black & bright blue",
        }
    }

    /// Categorized groups for dropdown selector.
    pub fn grouped() -> &'static [ThemeGroup] {
        &[
            ThemeGroup {
                category: "Signature Studio",
                themes: &[Self::Spotify, Self::Linear],
            },
            ThemeGroup {
                category: "VS Code — Crisp IDE",
                themes: &[Self::OneDarkPro, Self::TokyoNight, Self::Dracula],
            },
            ThemeGroup {
                category: "VS Code — Cozy & Atmospheric",
                themes: &[Self::CatppuccinMocha, Self::Nord, Self::GruvboxDark],
            },
            ThemeGroup {
                category: "VS Code — Light & High Contrast",
                themes: &[Self::GitHubLight, Self::SolarizedLight, Self::GitHubDarkHc],
            },
        ]
    }

    /// All themes in Settings display order.
    pub fn all() -> &'static [UiTheme] {
        &[
            Self::Spotify,
            Self::Linear,
            Self::OneDarkPro,
            Self::TokyoNight,
            Self::Dracula,
            Self::CatppuccinMocha,
            Self::Nord,
            Self::GruvboxDark,
            Self::GitHubLight,
            Self::SolarizedLight,
            Self::GitHubDarkHc,
        ]
    }
}

impl Serialize for UiTheme {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.serde_key())
    }
}

impl<'de> Deserialize<'de> for UiTheme {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        Ok(Self::from_key(&key))
    }
}

/// Unified theme choice across built-in themes and imported VS Code themes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeSelection {
    Builtin(UiTheme),
    Custom(String),
}

/// Accent soft-fill strength (Spotify green stays; only intensity scales).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AccentIntensity {
    Soft,
    #[default]
    Normal,
    Strong,
}

/// Workbench layout orientation for request and response panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchLayout {
    /// Top/bottom split (stacked rows).
    Column,
    /// Side-by-side split (columns — default).
    #[default]
    Row,
}

#[allow(dead_code)]
impl WorkbenchLayout {
    pub fn toggle(self) -> Self {
        match self {
            Self::Column => Self::Row,
            Self::Row => Self::Column,
        }
    }

    pub fn class_token(self) -> &'static str {
        match self {
            Self::Column => "layout-column",
            Self::Row => "layout-row",
        }
    }
}

/// Default response pane tab after Send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DefaultResponseTab {
    #[default]
    Pretty,
    Raw,
    Headers,
}

/// Optional per-HTTP-method color overrides (`#RRGGBB`). Empty fields use active theme defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodColors {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub get: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<String>,
}

impl MethodColors {
    /// Default fallback hex colors (matching `assets/colors.css`) for color pickers.
    pub const ALL: &'static [(&'static str, &'static str, &'static str)] = &[
        ("get", "GET", "#6ab0f3"),
        ("post", "POST", "#46c97a"),
        ("put", "PUT", "#e6b966"),
        ("patch", "PATCH", "#b88ef2"),
        ("delete", "DELETE", "#e6737b"),
        ("head", "HEAD", "#54c4d3"),
        ("options", "OPTIONS", "#e082b4"),
    ];

    /// Validate and normalize `#RGB` / `#RRGGBB` into lowercase `#rrggbb`.
    pub fn normalize_hex(raw: &str) -> Option<String> {
        let s = raw.trim();
        let hex = s.strip_prefix('#')?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        match hex.len() {
            3 => {
                let mut out = String::with_capacity(7);
                out.push('#');
                for c in hex.chars() {
                    let lc = c.to_ascii_lowercase();
                    out.push(lc);
                    out.push(lc);
                }
                Some(out)
            }
            6 => Some(format!("#{}", hex.to_ascii_lowercase())),
            _ => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.get.is_none()
            && self.post.is_none()
            && self.put.is_none()
            && self.patch.is_none()
            && self.delete.is_none()
            && self.head.is_none()
            && self.options.is_none()
    }

    pub fn get_for(&self, key: &str) -> Option<&str> {
        match key {
            "get" => self.get.as_deref(),
            "post" => self.post.as_deref(),
            "put" => self.put.as_deref(),
            "patch" => self.patch.as_deref(),
            "delete" => self.delete.as_deref(),
            "head" => self.head.as_deref(),
            "options" => self.options.as_deref(),
            _ => None,
        }
    }

    pub fn set_for(&mut self, key: &str, value: Option<String>) {
        let normalized = value.and_then(|v| Self::normalize_hex(&v));
        match key {
            "get" => self.get = normalized,
            "post" => self.post = normalized,
            "put" => self.put = normalized,
            "patch" => self.patch = normalized,
            "delete" => self.delete = normalized,
            "head" => self.head = normalized,
            "options" => self.options = normalized,
            _ => {}
        }
    }

    pub fn sanitized(&self) -> Self {
        Self {
            get: self.get.as_deref().and_then(Self::normalize_hex),
            post: self.post.as_deref().and_then(Self::normalize_hex),
            put: self.put.as_deref().and_then(Self::normalize_hex),
            patch: self.patch.as_deref().and_then(Self::normalize_hex),
            delete: self.delete.as_deref().and_then(Self::normalize_hex),
            head: self.head.as_deref().and_then(Self::normalize_hex),
            options: self.options.as_deref().and_then(Self::normalize_hex),
        }
    }

    /// Emit inline CSS custom property declarations for overridden HTTP methods.
    pub fn inline_style_css(&self) -> String {
        let mut out = String::new();
        for &(key, _label, _default_hex) in Self::ALL {
            if let Some(hex) = self.get_for(key).and_then(Self::normalize_hex) {
                out.push_str(&format!(
                    "--method-{key}: {hex}; --method-{key}-soft: color-mix(in srgb, {hex} 15%, transparent); "
                ));
            }
        }
        out
    }
}

/// UI sans-serif font stack override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiFontFamily {
    #[default]
    Default,
    System,
    Rounded,
    Mono,
}

impl UiFontFamily {
    pub fn serde_key(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::System => "system",
            Self::Rounded => "rounded",
            Self::Mono => "mono",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "system" => Self::System,
            "rounded" => Self::Rounded,
            "mono" => Self::Mono,
            _ => Self::Default,
        }
    }

    pub fn css_value(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::System => Some("system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif"),
            Self::Rounded => Some("ui-rounded, \"SF Pro Rounded\", \"Segoe UI\", system-ui, sans-serif"),
            Self::Mono => Some("var(--mono)"),
        }
    }
}

/// Code / editor monospace font stack override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonoFontFamily {
    #[default]
    Default,
    SfMono,
    FiraCode,
    SystemMono,
}

impl MonoFontFamily {
    pub fn serde_key(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::SfMono => "sf_mono",
            Self::FiraCode => "fira_code",
            Self::SystemMono => "system_mono",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "sf_mono" => Self::SfMono,
            "fira_code" => Self::FiraCode,
            "system_mono" => Self::SystemMono,
            _ => Self::Default,
        }
    }

    pub fn css_value(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::SfMono => Some("\"SF Mono\", \"Menlo\", \"Monaco\", ui-monospace, monospace"),
            Self::FiraCode => Some("\"Fira Code\", \"Cascadia Code\", \"JetBrains Mono\", ui-monospace, monospace"),
            Self::SystemMono => Some("ui-monospace, \"SFMono-Regular\", \"Consolas\", \"Liberation Mono\", monospace"),
        }
    }
}

/// Global corner radius preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerRadius {
    Sharp,
    #[default]
    Rounded,
    Soft,
}

impl CornerRadius {
    pub fn serde_key(self) -> &'static str {
        match self {
            Self::Sharp => "sharp",
            Self::Rounded => "rounded",
            Self::Soft => "soft",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "sharp" => Self::Sharp,
            "soft" => Self::Soft,
            _ => Self::Rounded,
        }
    }

    pub fn css_vars(self) -> &'static str {
        match self {
            Self::Sharp => "--radius-sm: 2px; --radius-md: 3px; --radius: 4px; --radius-lg: 6px; ",
            Self::Rounded => "",
            Self::Soft => "--radius-sm: 8px; --radius-md: 12px; --radius: 14px; --radius-lg: 18px; ",
        }
    }
}

fn default_editor_line_height_pct() -> u32 {
    UiSettings::DEFAULT_LINE_HEIGHT_PCT
}

/// Font sizes + shell layout prefs (persisted in snapshot).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSettings {
    /// Request / response pane orientation (row = side-by-side, column = top/bottom).
    #[serde(default)]
    pub layout: WorkbenchLayout,
    /// One-time migration flag: upgrades pre-0.2.48 users to side-by-side (`Row`) default once,
    /// then preserves whatever orientation they choose across future updates.
    #[serde(default)]
    pub layout_default_migrated: bool,
    /// Base UI font size in px (drives `--fs-base` / type scale).
    #[serde(default = "default_ui_font_size_px")]
    pub ui_font_size_px: u32,
    /// Input areas (URL bar, KV inputs, form fields) font size (`--fs-input`).
    #[serde(default = "default_input_font_size_px")]
    pub input_font_size_px: u32,
    /// Mono editor / request body / script textarea font size (`--fs-editor`).
    #[serde(default = "default_editor_font_size_px")]
    pub editor_font_size_px: u32,
    /// Response body / JSON tree font size (`--fs-response`).
    #[serde(default = "default_response_font_size_px")]
    pub response_font_size_px: u32,
    /// Left sidebar width in px (`--sidebar-w`).
    #[serde(default = "default_sidebar_width_px")]
    pub sidebar_width_px: u32,
    /// Request builder pane height in px (`--request-h`, legacy).
    #[serde(default = "default_request_pane_height_px")]
    pub request_pane_height_px: u32,
    /// Request vs Response complementary split percentage (15..=85; Response gets `100 - request_split_pct`).
    #[serde(default = "default_request_split_pct")]
    pub request_split_pct: u32,
    /// Console body height in px when open (`--console-h`).
    #[serde(default = "default_console_height_px")]
    pub console_height_px: u32,
    /// Compact vs comfortable padding (`--space-*` scale).
    #[serde(default)]
    pub density: UiDensity,
    /// Soft-wrap body / script editors and response pre.
    #[serde(default = "default_wrap_editor_text")]
    pub wrap_editor_text: bool,
    /// CSS `tab-size` on editors (2 or 4).
    #[serde(default = "default_tab_size")]
    pub tab_size: u32,
    /// Color theme class on `.app-shell`.
    #[serde(default)]
    pub theme: UiTheme,
    /// Imported VS Code custom themes persisted with settings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_themes: Vec<CustomTheme>,
    /// Active imported custom theme id (takes precedence over `theme` when present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_custom_theme_id: Option<String>,
    /// Accent soft-fill intensity class on `.app-shell`.
    #[serde(default)]
    pub accent_intensity: AccentIntensity,
    /// Disable UI animations / transitions.
    #[serde(default)]
    pub reduce_motion: bool,
    /// Show workbench status line when there is status / mock info.
    #[serde(default = "default_show_status_bar")]
    pub show_status_bar: bool,
    /// Initial response pane tab after a successful send view mount.
    #[serde(default)]
    pub default_response_tab: DefaultResponseTab,
    /// Minimum splash hold before fade starts (ms).
    #[serde(default = "default_splash_min_ms")]
    pub splash_min_ms: u32,
    /// UI zoom percentage (default 100%, 50%..=200%, steps of 10% like Postman Cmd+/Cmd-).
    #[serde(default = "default_zoom_percent")]
    pub zoom_percent: u32,
    /// Sidebar History section collapsed (default on — Collections keep vertical space).
    #[serde(default = "default_history_collapsed")]
    pub history_collapsed: bool,
    /// Top toolbar height in px (`--bar-h`).
    #[serde(default = "default_toolbar_height_px")]
    pub toolbar_height_px: u32,
    /// Log sent request & received error payload to console on request failure.
    #[serde(default = "default_console_log_error_payloads")]
    pub console_log_error_payloads: bool,
    /// Optional per-HTTP-method color overrides (`#rrggbb`). Empty = theme default.
    #[serde(default, skip_serializing_if = "MethodColors::is_empty")]
    pub method_colors: MethodColors,
    /// Optional custom UI accent color override (`#rrggbb`). None = theme default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    /// UI sans-serif font family preset.
    #[serde(default)]
    pub ui_font_family: UiFontFamily,
    /// Editor / code monospace font family preset.
    #[serde(default)]
    pub mono_font_family: MonoFontFamily,
    /// Global corner radius preset.
    #[serde(default)]
    pub corner_radius: CornerRadius,
    /// Body / editor line height as percentage (default 145 = 1.45, range 120..=200).
    #[serde(default = "default_editor_line_height_pct")]
    pub editor_line_height_pct: u32,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            layout: WorkbenchLayout::default(),
            layout_default_migrated: true,
            ui_font_size_px: default_ui_font_size_px(),
            input_font_size_px: default_input_font_size_px(),
            editor_font_size_px: default_editor_font_size_px(),
            response_font_size_px: default_response_font_size_px(),
            sidebar_width_px: default_sidebar_width_px(),
            request_pane_height_px: default_request_pane_height_px(),
            request_split_pct: default_request_split_pct(),
            console_height_px: default_console_height_px(),
            density: UiDensity::default(),
            wrap_editor_text: default_wrap_editor_text(),
            tab_size: default_tab_size(),
            theme: UiTheme::default(),
            custom_themes: Vec::new(),
            active_custom_theme_id: None,
            accent_intensity: AccentIntensity::default(),
            reduce_motion: false,
            show_status_bar: default_show_status_bar(),
            default_response_tab: DefaultResponseTab::default(),
            splash_min_ms: default_splash_min_ms(),
            zoom_percent: default_zoom_percent(),
            history_collapsed: default_history_collapsed(),
            toolbar_height_px: default_toolbar_height_px(),
            console_log_error_payloads: default_console_log_error_payloads(),
            method_colors: MethodColors::default(),
            accent_color: None,
            ui_font_family: UiFontFamily::default(),
            mono_font_family: MonoFontFamily::default(),
            corner_radius: CornerRadius::default(),
            editor_line_height_pct: default_editor_line_height_pct(),
        }
    }
}

impl UiSettings {
    /// One-time migration switching upgraded users from the legacy stacked default
    /// to side-by-side (`WorkbenchLayout::Row`). Returns `true` when modified so the
    /// caller can persist; subsequent runs/updates leave the user's choice untouched.
    pub fn migrate_default_layout(&mut self) -> bool {
        if self.layout_default_migrated {
            return false;
        }
        self.layout = WorkbenchLayout::Row;
        self.layout_default_migrated = true;
        true
    }

    pub const FONT_MIN_PX: u32 = 10;
    pub const FONT_MAX_PX: u32 = 22;
    pub const SIDEBAR_MIN_PX: u32 = 180;
    pub const SIDEBAR_MAX_PX: u32 = 480;
    pub const REQUEST_PANE_MIN_PX: u32 = 120;
    pub const REQUEST_PANE_MAX_PX: u32 = 560;
    pub const SPLIT_MIN_PCT: u32 = 15;
    pub const SPLIT_MAX_PCT: u32 = 85;
    pub const DEFAULT_SPLIT_PCT: u32 = 55;
    pub const CONSOLE_MIN_PX: u32 = 72;
    pub const CONSOLE_MAX_PX: u32 = 420;
    pub const TOOLBAR_MIN_PX: u32 = 34;
    pub const TOOLBAR_MAX_PX: u32 = 56;
    pub const DEFAULT_TOOLBAR_HEIGHT_PX: u32 = 40;
    pub const SPLASH_MIN_MS: u32 = 0;
    pub const SPLASH_MAX_MS: u32 = 2_000;
    pub const ZOOM_MIN_PERCENT: u32 = 50;
    pub const ZOOM_MAX_PERCENT: u32 = 200;
    pub const ZOOM_STEP_PERCENT: u32 = 10;
    pub const LINE_HEIGHT_MIN_PCT: u32 = 120;
    pub const LINE_HEIGHT_MAX_PCT: u32 = 200;
    pub const DEFAULT_LINE_HEIGHT_PCT: u32 = 145;

    pub fn clamp_line_height_pct(pct: u32) -> u32 {
        pct.clamp(Self::LINE_HEIGHT_MIN_PCT, Self::LINE_HEIGHT_MAX_PCT)
    }

    pub fn clamp_toolbar_height(px: u32) -> u32 {
        px.clamp(Self::TOOLBAR_MIN_PX, Self::TOOLBAR_MAX_PX)
    }

    pub fn clamp_zoom_percent(pct: u32) -> u32 {
        pct.clamp(Self::ZOOM_MIN_PERCENT, Self::ZOOM_MAX_PERCENT)
    }

    pub fn clamp_font_size(px: u32) -> u32 {
        px.clamp(Self::FONT_MIN_PX, Self::FONT_MAX_PX)
    }

    pub fn clamp_sidebar_width(px: u32) -> u32 {
        px.clamp(Self::SIDEBAR_MIN_PX, Self::SIDEBAR_MAX_PX)
    }

    pub fn clamp_request_pane_height(px: u32) -> u32 {
        px.clamp(Self::REQUEST_PANE_MIN_PX, Self::REQUEST_PANE_MAX_PX)
    }

    pub fn clamp_split_pct(pct: u32) -> u32 {
        pct.clamp(Self::SPLIT_MIN_PCT, Self::SPLIT_MAX_PCT)
    }

    pub fn clamp_console_height(px: u32) -> u32 {
        px.clamp(Self::CONSOLE_MIN_PX, Self::CONSOLE_MAX_PX)
    }

    pub fn clamp_tab_size(n: u32) -> u32 {
        if n >= 4 {
            4
        } else {
            2
        }
    }

    pub fn clamp_splash_min_ms(ms: u32) -> u32 {
        ms.clamp(Self::SPLASH_MIN_MS, Self::SPLASH_MAX_MS)
    }

    /// Normalize all fields into allowed ranges.
    pub fn clamped(mut self) -> Self {
        self.ui_font_size_px = Self::clamp_font_size(self.ui_font_size_px);
        self.input_font_size_px = Self::clamp_font_size(self.input_font_size_px);
        self.editor_font_size_px = Self::clamp_font_size(self.editor_font_size_px);
        self.response_font_size_px = Self::clamp_font_size(self.response_font_size_px);
        self.sidebar_width_px = Self::clamp_sidebar_width(self.sidebar_width_px);
        if self.request_pane_height_px > 0 {
            self.request_pane_height_px =
                Self::clamp_request_pane_height(self.request_pane_height_px);
        }
        self.request_split_pct = Self::clamp_split_pct(self.request_split_pct);
        self.console_height_px = Self::clamp_console_height(self.console_height_px);
        self.tab_size = Self::clamp_tab_size(self.tab_size);
        self.splash_min_ms = Self::clamp_splash_min_ms(self.splash_min_ms);
        self.zoom_percent = Self::clamp_zoom_percent(self.zoom_percent);
        self.toolbar_height_px = Self::clamp_toolbar_height(self.toolbar_height_px);
        if let Some(ref active_id) = self.active_custom_theme_id {
            if !self.custom_themes.iter().any(|t| &t.id == active_id) {
                self.active_custom_theme_id = None;
            }
        }
        self.method_colors = self.method_colors.sanitized();
        self.accent_color = self.accent_color.as_deref().and_then(MethodColors::normalize_hex);
        self.editor_line_height_pct = Self::clamp_line_height_pct(self.editor_line_height_pct);
        self
    }

    /// Inline CSS custom property declarations for HTTP method color overrides, or empty string.
    pub fn method_colors_inline_css(&self) -> String {
        self.method_colors.inline_style_css()
    }

    /// Inline CSS custom property declarations for accent color, font stacks, corner radius, and line height.
    pub fn appearance_inline_css(&self) -> String {
        let mut out = String::new();
        if let Some(hex) = self.accent_color.as_deref().and_then(MethodColors::normalize_hex) {
            out.push_str(&format!(
                "--accent: {hex}; --primary: {hex}; --accent-bright: color-mix(in srgb, {hex} 85%, white); --accent-dim: color-mix(in srgb, {hex} 80%, black); --accent-soft: color-mix(in srgb, {hex} 16%, transparent); --accent-border: color-mix(in srgb, {hex} 35%, transparent); --focus-ring: color-mix(in srgb, {hex} 42%, transparent); "
            ));
        }
        if let Some(font) = self.ui_font_family.css_value() {
            out.push_str(&format!("--font: {font}; "));
        }
        if let Some(mono) = self.mono_font_family.css_value() {
            out.push_str(&format!("--mono: {mono}; "));
        }
        out.push_str(self.corner_radius.css_vars());
        if self.editor_line_height_pct != Self::DEFAULT_LINE_HEIGHT_PCT {
            let lh = self.editor_line_height_pct as f32 / 100.0;
            out.push_str(&format!("--lh-body: {lh:.2}; "));
        }
        out
    }

    /// Currently active imported VS Code theme, if selected and present.
    pub fn active_custom_theme(&self) -> Option<&CustomTheme> {
        let id = self.active_custom_theme_id.as_deref()?;
        self.custom_themes.iter().find(|t| t.id == id)
    }

    /// Human-readable active theme label (custom theme name or built-in theme label).
    #[allow(dead_code)]
    pub fn active_theme_label(&self) -> String {
        if let Some(custom) = self.active_custom_theme() {
            custom.name.clone()
        } else {
            self.theme.label().to_string()
        }
    }

    /// Inline CSS custom property declarations for active custom theme, or empty string.
    pub fn custom_theme_inline_css(&self) -> String {
        self.active_custom_theme()
            .map(CustomTheme::inline_style_css)
            .unwrap_or_default()
    }

    /// Insert or update an imported custom theme by `id` and activate it.
    pub fn upsert_custom_theme(&mut self, theme: CustomTheme) -> String {
        let id = theme.id.clone();
        if let Some(slot) = self.custom_themes.iter_mut().find(|t| t.id == id) {
            *slot = theme;
        } else {
            self.custom_themes.push(theme);
        }
        self.active_custom_theme_id = Some(id.clone());
        id
    }

    /// Delete an imported custom theme by `id`; clears active selection if it was active.
    pub fn remove_custom_theme(&mut self, id: &str) -> bool {
        let before = self.custom_themes.len();
        self.custom_themes.retain(|t| t.id != id);
        if self.active_custom_theme_id.as_deref() == Some(id) {
            self.active_custom_theme_id = None;
        }
        self.custom_themes.len() != before
    }

    /// Extra class tokens for `.app-shell` (density / wrap / accent / motion).
    pub fn shell_class_tokens(&self) -> String {
        let density = match self.density {
            UiDensity::Comfortable => "density-comfortable",
            UiDensity::Compact => "density-compact",
        };
        let wrap = if self.wrap_editor_text {
            "editor-wrap"
        } else {
            "editor-nowrap"
        };
        let (theme, chassis) = if let Some(custom) = self.active_custom_theme() {
            let mode_cls = if custom.is_light {
                "theme-custom-light"
            } else {
                "theme-custom-dark"
            };
            ("theme-custom", mode_cls)
        } else {
            (self.theme.class_token(), self.theme.chassis_token().unwrap_or(""))
        };
        let accent = match self.accent_intensity {
            AccentIntensity::Soft => "accent-soft",
            AccentIntensity::Normal => "accent-normal",
            AccentIntensity::Strong => "accent-strong",
        };
        let motion = if self.reduce_motion {
            "reduce-motion"
        } else {
            ""
        };
        format!("{theme} {chassis} {density} {wrap} {accent} {motion}")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Recently used Git remote / local clone entry for quick switching in Cloud Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RecentGitRepo {
    #[serde(default)]
    pub remote_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub clone_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_branch: String,
}

impl RecentGitRepo {
    /// Short repository label (e.g. `owner/repo` from Git URL or folder name for local-only repos).
    pub fn short_name(&self) -> String {
        let rem = self.remote_url.trim();
        if !rem.is_empty() {
            let masked = crate::core::cloud_sync::mask_remote_url(rem);
            let cleaned = masked.trim_end_matches('/').trim_end_matches(".git");
            let parts: Vec<&str> = cleaned
                .rsplit(['/', ':'])
                .filter(|s| !s.is_empty())
                .take(2)
                .collect();
            if parts.len() == 2 {
                return format!("{}/{}", parts[1], parts[0]);
            }
            if let Some(first) = parts.first() {
                return (*first).to_string();
            }
        }
        let cp = self.clone_path.trim();
        if !cp.is_empty() {
            return std::path::Path::new(cp)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(cp)
                .to_string();
        }
        "git-repo".into()
    }

    /// Masked remote URL or local folder path for subtitle display.
    pub fn display_target(&self) -> String {
        let rem = self.remote_url.trim();
        if !rem.is_empty() {
            crate::core::cloud_sync::mask_remote_url(rem)
        } else {
            self.clone_path.trim().to_string()
        }
    }

    pub fn matches(&self, remote_url: &str, clone_path: &str) -> bool {
        let r1 = crate::core::cloud_sync::normalize_remote_for_compare(&self.remote_url);
        let r2 = crate::core::cloud_sync::normalize_remote_for_compare(remote_url);
        if !r1.is_empty() || !r2.is_empty() {
            r1 == r2
        } else {
            let c1 = self.clone_path.trim();
            let c2 = clone_path.trim();
            !c1.is_empty() && c1 == c2
        }
    }
}

/// Git-backed cloud sync prefs (collections/envs → remote; secrets stay local).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CloudSyncSettings {
    /// When true, explicit Save exports tree → local git commit (never push). Sync pulls+pushes.
    #[serde(default)]
    pub enabled: bool,
    /// Remote URL (HTTPS or SSH).
    #[serde(default)]
    pub remote_url: String,
    /// Override clone dir; empty = `{data_root}/cloud` (or per-remote dir under `{data_root}/cloud-repos/`).
    #[serde(default)]
    pub clone_path: String,
    /// Optional commit message override; empty = auto from git name-status + UTC timestamp.
    #[serde(default)]
    pub commit_message: String,
    /// Last sync / git status message for UI.
    #[serde(default)]
    pub last_status: String,
    /// Branch checked out after last sync (`main` / `master`).
    #[serde(default)]
    pub last_branch: String,
    /// Recently used Git repositories (most-recently-used first, max 8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_repos: Vec<RecentGitRepo>,
    /// Items moved between Synced and Local only whose move has not reached the repository yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unpushed: Vec<uuid::Uuid>,
}

impl CloudSyncSettings {
    /// Resolve working clone path under app data (or override).
    /// When `clone_path` is empty and `{data_root}/cloud` belongs to a different remote,
    /// isolates each remote under `{data_root}/cloud-repos/<slug>-<hash8>`.
    pub fn resolved_clone_path(&self, data_root: &std::path::Path) -> PathBuf {
        let custom = self.clone_path.trim();
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
        let default_cloud = data_root.join("cloud");
        let remote = self.remote_url.trim();
        if remote.is_empty() || !default_cloud.exists() {
            return default_cloud;
        }
        if crate::core::cloud_sync::is_git_repo(&default_cloud) {
            if let Some(existing_origin) = crate::core::cloud_sync::read_origin_url(&default_cloud) {
                if crate::core::cloud_sync::normalize_remote_for_compare(&existing_origin)
                    == crate::core::cloud_sync::normalize_remote_for_compare(remote)
                {
                    return default_cloud;
                }
            }
        }
        data_root
            .join("cloud-repos")
            .join(crate::core::cloud_sync::remote_storage_dir_name(remote))
    }

    /// True when sync is on but there is nowhere to sync to. A linked local repository
    /// that has no `origin` is a supported local-only setup, so it needs no URL.
    pub fn missing_remote(&self, data_root: &std::path::Path) -> bool {
        if !self.enabled || !self.remote_url.trim().is_empty() {
            return false;
        }
        let clone = self.resolved_clone_path(data_root);
        !crate::core::cloud_sync::is_git_repo(&clone)
            || crate::core::cloud_sync::read_origin_url(&clone).is_some()
    }

    /// Short name of the configured repository, `None` when none is configured.
    pub fn repo_name(&self) -> Option<String> {
        let source = match self.remote_url.trim() {
            "" => self.clone_path.trim(),
            remote => remote,
        };
        let name = source.trim_end_matches(['/', '\\']).rsplit(['/', '\\', ':']).next()?;
        let name = name.trim_end_matches(".git");
        (!name.is_empty()).then(|| name.to_string())
    }

    /// True if `(other_remote, other_clone)` points to the same Git repository as `self`.
    pub fn is_same_repo(&self, other_remote: &str, other_clone: &str) -> bool {
        let r1 = crate::core::cloud_sync::normalize_remote_for_compare(&self.remote_url);
        let r2 = crate::core::cloud_sync::normalize_remote_for_compare(other_remote);
        let c1 = self.clone_path.trim();
        let c2 = other_clone.trim();
        if !r1.is_empty() || !r2.is_empty() {
            r1 == r2 && (c1 == c2 || c1.is_empty() || c2.is_empty())
        } else {
            c1 == c2
        }
    }

    /// Record current `(remote_url, clone_path, last_branch)` at the front of `recent_repos` (max 8).
    pub fn record_recent_repo(&mut self) {
        self.record_recent_entry(&self.remote_url.clone(), &self.clone_path.clone(), &self.last_branch.clone());
    }

    /// Record a specific `(remote_url, clone_path, last_branch)` entry at the front of `recent_repos` (max 8).
    pub fn record_recent_entry(&mut self, remote_url: &str, clone_path: &str, last_branch: &str) {
        let rem = remote_url.trim();
        let cp = clone_path.trim();
        if rem.is_empty() && cp.is_empty() {
            return;
        }
        let branch = if !last_branch.trim().is_empty() {
            last_branch.trim().to_string()
        } else {
            self.recent_repos
                .iter()
                .find(|e| e.matches(rem, cp))
                .map(|e| e.last_branch.clone())
                .unwrap_or_default()
        };
        let preserved_cp = if !cp.is_empty() {
            cp.to_string()
        } else {
            self.recent_repos
                .iter()
                .find(|e| e.matches(rem, cp))
                .map(|e| e.clone_path.clone())
                .unwrap_or_default()
        };
        self.recent_repos.retain(|e| !e.matches(rem, cp));
        self.recent_repos.insert(
            0,
            RecentGitRepo {
                remote_url: rem.to_string(),
                clone_path: preserved_cp,
                last_branch: branch,
            },
        );
        self.recent_repos.truncate(8);
    }

    /// Remove a matching entry from `recent_repos`.
    #[allow(dead_code)]
    pub fn remove_recent_repo(&mut self, remote_url: &str, clone_path: &str) {
        self.recent_repos
            .retain(|e| !e.matches(remote_url, clone_path));
    }
}

/// App-wide settings persisted in the snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub proxy: ProxySettings,
    pub client_cert: ClientCertSettings,
    #[serde(default)]
    pub ui: UiSettings,
    #[serde(default)]
    pub cloud_sync: CloudSyncSettings,
    /// Active storage directory; empty = platform default (`dirs::data_dir()/blitz`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub storage_root: String,
    /// Bookmarked storage roots (project `.blitz` dirs, etc.).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub storage_roots: Vec<String>,
    /// Last app version whose "What's New" tab was shown to the user.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_seen_version: String,
    /// Sorted MCP tool names present the last time Blitz started (detects newly added tools after update).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last_seen_mcp_tools: Vec<String>,
    /// Anonymous 1x/day usage heartbeat (opt-in; random UUID, version, OS, arch; no GeoIP).
    #[serde(default)]
    pub telemetry_enabled: bool,
}

impl AppSettings {
    /// Resolve custom proxy URL for reqwest, if Custom mode with a host.
    pub fn custom_proxy_url(&self) -> Option<String> {
        if self.proxy.mode != ProxyMode::Custom {
            return None;
        }
        let hp = self.proxy.host_port.trim();
        if hp.is_empty() {
            return None;
        }
        if hp.contains("://") {
            Some(hp.to_string())
        } else {
            Some(format!("http://{hp}"))
        }
    }

    /// Merge settings when switching workspaces: an uninitialized target directory inherits
    /// current preferences (`theme`, `custom_themes`, `zoom`, `fonts`, bookmarks), while an
    /// initialized workspace keeps its own saved settings and merges bookmarks.
    pub fn merge_for_workspace_switch(
        &self,
        target_has_snapshot: bool,
        target_settings: AppSettings,
        target_root: &str,
    ) -> AppSettings {
        let mut merged = if target_has_snapshot {
            target_settings
        } else {
            self.clone()
        };
        merged.storage_root = target_root.to_string();
        for path in &self.storage_roots {
            if !merged.storage_roots.iter().any(|p| p == path) {
                merged.storage_roots.push(path.clone());
            }
        }
        merged.ui = merged.ui.clamped();
        merged
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_defaults_and_clamp() {
        let ui = UiSettings::default();
        assert_eq!(ui.ui_font_size_px, 13);
        assert_eq!(ui.editor_font_size_px, 14);
        assert_eq!(ui.theme, UiTheme::Spotify);
        assert_eq!(ui.sidebar_width_px, 268);
        assert_eq!(ui.request_pane_height_px, 0);
        assert_eq!(ui.console_height_px, 148);
        assert_eq!(ui.density, UiDensity::Comfortable);
        assert!(ui.wrap_editor_text);
        assert_eq!(ui.tab_size, 2);
        assert_eq!(ui.accent_intensity, AccentIntensity::Normal);
        assert!(!ui.reduce_motion);
        assert!(ui.show_status_bar);
        assert_eq!(ui.default_response_tab, DefaultResponseTab::Pretty);
        assert_eq!(ui.splash_min_ms, 80);
        assert_eq!(ui.zoom_percent, 100);
        assert!(ui.history_collapsed);
        assert!(ui.console_log_error_payloads);
        assert_eq!(ui.toolbar_height_px, 40);
        assert_eq!(UiSettings::clamp_toolbar_height(20), 34);
        assert_eq!(UiSettings::clamp_toolbar_height(100), 56);
        assert_eq!(UiSettings::clamp_zoom_percent(20), 50);
        assert_eq!(UiSettings::clamp_zoom_percent(250), 200);
        assert_eq!(UiSettings::clamp_zoom_percent(120), 120);
        assert_eq!(UiSettings::clamp_sidebar_width(100), 180);
        assert_eq!(UiSettings::clamp_sidebar_width(999), 480);
        assert_eq!(UiSettings::clamp_font_size(8), 10);
        assert_eq!(UiSettings::clamp_font_size(40), 22);
        assert_eq!(UiSettings::clamp_request_pane_height(40), 120);
        assert_eq!(UiSettings::clamp_request_pane_height(900), 560);
        assert_eq!(UiSettings::clamp_console_height(10), 72);
        assert_eq!(UiSettings::clamp_console_height(900), 420);
        assert_eq!(UiSettings::clamp_tab_size(1), 2);
        assert_eq!(UiSettings::clamp_tab_size(3), 2);
        assert_eq!(UiSettings::clamp_tab_size(4), 4);
        assert_eq!(UiSettings::clamp_tab_size(8), 4);
        assert_eq!(UiSettings::clamp_splash_min_ms(9_999), 2_000);
        let tokens = ui.shell_class_tokens();
        assert!(tokens.contains("theme-spotify"));
        assert!(tokens.contains("density-comfortable"));
        assert!(tokens.contains("editor-wrap"));
        assert!(tokens.contains("accent-normal"));
        assert!(!tokens.contains("reduce-motion"));
    }

    #[test]
    fn ui_shell_class_tokens_compact_motion() {
        let ui = UiSettings {
            density: UiDensity::Compact,
            wrap_editor_text: false,
            accent_intensity: AccentIntensity::Strong,
            reduce_motion: true,
            ..Default::default()
        };
        let tokens = ui.shell_class_tokens();
        assert!(tokens.contains("density-compact"));
        assert!(tokens.contains("editor-nowrap"));
        assert!(tokens.contains("accent-strong"));
        assert!(tokens.contains("reduce-motion"));
    }

    #[test]
    fn app_settings_ui_serde_default() {
        let s: AppSettings = serde_json::from_str(r#"{"proxy":{"mode":"env","host_port":""},"client_cert":{"cert_path":"","passphrase":"","enabled":false}}"#).unwrap();
        assert_eq!(s.ui, UiSettings::default());
        // Missing cloud_sync in JSON → Default (disabled + empty remote URL).
        assert!(!s.cloud_sync.enabled);
        assert!(s.cloud_sync.remote_url.is_empty());
    }

    #[test]
    fn custom_proxy_url_empty_is_none() {
        let s = AppSettings {
            proxy: ProxySettings {
                mode: ProxyMode::Custom,
                host_port: "  ".into(),
            },
            ..Default::default()
        };
        assert_eq!(s.custom_proxy_url(), None);
    }

    #[test]
    fn custom_proxy_url_adds_http_scheme() {
        let s = AppSettings {
            proxy: ProxySettings {
                mode: ProxyMode::Custom,
                host_port: "127.0.0.1:8080".into(),
            },
            ..Default::default()
        };
        assert_eq!(s.custom_proxy_url().as_deref(), Some("http://127.0.0.1:8080"));
    }

    #[test]
    fn workbench_layout_toggle_and_serde() {
        assert_eq!(WorkbenchLayout::default(), WorkbenchLayout::Row);
        assert_eq!(WorkbenchLayout::Column.toggle(), WorkbenchLayout::Row);
        assert_eq!(WorkbenchLayout::Row.toggle(), WorkbenchLayout::Column);
        assert_eq!(WorkbenchLayout::Column.class_token(), "layout-column");
        assert_eq!(WorkbenchLayout::Row.class_token(), "layout-row");

        let mut ui = UiSettings::default();
        assert_eq!(ui.layout, WorkbenchLayout::Row);
        assert!(ui.layout_default_migrated);
        ui.layout = WorkbenchLayout::Column;

        let json = serde_json::to_string(&ui).unwrap();
        let decoded: UiSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.layout, WorkbenchLayout::Column);
        assert!(decoded.layout_default_migrated);

        // Omitting layout from JSON falls back to Row (side-by-side) via serde default
        let json_without = r#"{"ui_font_size_px":13}"#;
        let mut decoded_default: UiSettings = serde_json::from_str(json_without).unwrap();
        assert_eq!(decoded_default.layout, WorkbenchLayout::Row);
        assert!(!decoded_default.layout_default_migrated);
        assert!(decoded_default.migrate_default_layout());
        assert!(decoded_default.layout_default_migrated);

        // Legacy snapshot explicitly saved as column migrates once to Row, then respects Column
        let legacy_json = r#"{"layout":"column","ui_font_size_px":13}"#;
        let mut legacy: UiSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.layout, WorkbenchLayout::Column);
        assert!(!legacy.layout_default_migrated);
        assert!(legacy.migrate_default_layout());
        assert_eq!(legacy.layout, WorkbenchLayout::Row);
        assert!(legacy.layout_default_migrated);

        // User switches back to Column -> future runs/updates keep Column
        legacy.layout = WorkbenchLayout::Column;
        assert!(!legacy.migrate_default_layout());
        assert_eq!(legacy.layout, WorkbenchLayout::Column);
    }

    #[test]
    fn theme_chassis_and_fallback_tokens() {
        for theme in UiTheme::all() {
            assert_eq!(theme.chassis_token(), None);
        }
        assert_eq!(UiTheme::Dracula.class_token(), "theme-dracula");
        assert_eq!(UiTheme::Dracula.label(), "Dracula");

        let ui_zen = UiSettings {
            theme: UiTheme::Nord,
            ..Default::default()
        };
        let tokens = ui_zen.shell_class_tokens();
        assert!(tokens.contains("theme-nord"));
        assert!(!tokens.contains("chassis-"));

        // Legacy theme keys fall back safely to Spotify
        let legacy: UiSettings = serde_json::from_str(r#"{"theme":"blueprint"}"#).unwrap();
        assert_eq!(legacy.theme, UiTheme::Spotify);
    }

    #[test]
    fn recent_git_repos_mru_short_name_and_remove() {
        let mut cs = CloudSyncSettings {
            enabled: true,
            remote_url: "https://github.com/acme/payments-api.git".into(),
            clone_path: String::new(),
            last_branch: "main".into(),
            ..Default::default()
        };
        cs.record_recent_repo();
        assert_eq!(cs.recent_repos.len(), 1);
        assert_eq!(cs.recent_repos[0].short_name(), "acme/payments-api");

        cs.remote_url = "git@github.com:acme/users-service.git".into();
        cs.last_branch = "master".into();
        cs.record_recent_repo();
        assert_eq!(cs.recent_repos.len(), 2);
        assert_eq!(cs.recent_repos[0].short_name(), "acme/users-service");
        assert_eq!(cs.recent_repos[1].short_name(), "acme/payments-api");

        // Re-selecting payments-api moves it to the front without duplicating
        cs.remote_url = "https://github.com/acme/payments-api".into();
        cs.record_recent_repo();
        assert_eq!(cs.recent_repos.len(), 2);
        assert_eq!(cs.recent_repos[0].short_name(), "acme/payments-api");

        cs.remove_recent_repo("https://github.com/acme/payments-api.git", "");
        assert_eq!(cs.recent_repos.len(), 1);
        assert_eq!(cs.recent_repos[0].short_name(), "acme/users-service");
    }

    #[test]
    fn custom_theme_upsert_tokens_and_remove() {
        let custom = crate::core::vscode_theme::parse_vscode_theme_str(
            r##"{
                "name": "Solar Day Custom",
                "type": "light",
                "colors": {
                    "editor.background": "#fafafa",
                    "editor.foreground": "#1f2328",
                    "button.background": "#2563eb"
                }
            }"##,
            "solar",
        )
        .unwrap();

        let mut ui = UiSettings::default();
        let id = ui.upsert_custom_theme(custom);
        assert_eq!(ui.active_custom_theme_id.as_deref(), Some(id.as_str()));
        assert_eq!(ui.active_theme_label(), "Solar Day Custom");
        let tokens = ui.shell_class_tokens();
        assert!(tokens.contains("theme-custom"));
        assert!(tokens.contains("theme-custom-light"));
        assert!(!tokens.contains("theme-spotify"));
        assert!(ui.custom_theme_inline_css().contains("--bg: #fafafa;"));

        assert!(ui.remove_custom_theme(&id));
        assert!(ui.custom_themes.is_empty());
        assert_eq!(ui.active_custom_theme_id, None);
        assert!(ui.shell_class_tokens().contains("theme-spotify"));
    }

    #[test]
    fn all_themes_serde_roundtrip_and_legacy_keys() {
        for &theme in UiTheme::all() {
            let ui = UiSettings {
                theme,
                ..Default::default()
            };
            let json = serde_json::to_string(&ui).unwrap();
            let decoded: UiSettings = serde_json::from_str(&json).unwrap();
            assert_eq!(
                decoded.theme, theme,
                "theme {:?} should survive JSON roundtrip (json: {json})",
                theme
            );
        }

        // Legacy Serde snake_case keys written before Serialize matched serde_key()
        let gh_light: UiSettings = serde_json::from_str(r#"{"theme":"git_hub_light"}"#).unwrap();
        assert_eq!(gh_light.theme, UiTheme::GitHubLight);
        let gh_hc: UiSettings = serde_json::from_str(r#"{"theme":"git_hub_dark_hc"}"#).unwrap();
        assert_eq!(gh_hc.theme, UiTheme::GitHubDarkHc);
    }

    #[test]
    fn liquid_split_pct_bounds_and_default() {
        assert_eq!(UiSettings::default().request_split_pct, 55);
        assert_eq!(UiSettings::clamp_split_pct(5), 15);
        assert_eq!(UiSettings::clamp_split_pct(99), 85);
        assert_eq!(UiSettings::clamp_split_pct(40), 40);
        assert_eq!(100 - UiSettings::clamp_split_pct(40), 60);

        let ui = UiSettings {
            request_split_pct: 99,
            ..Default::default()
        }
        .clamped();
        assert_eq!(ui.request_split_pct, 85);
    }

    #[test]
    fn workspace_switch_preserves_ui_prefs_for_new_folder() {
        let mut cur = AppSettings::default();
        cur.ui.theme = UiTheme::TokyoNight;
        cur.ui.zoom_percent = 130;
        cur.ui.layout = WorkbenchLayout::Row;
        cur.storage_roots = vec!["/tmp/ws-a".into()];

        // Uninitialized workspace carries forward theme/zoom/layout/bookmarks
        let switched_new = cur.merge_for_workspace_switch(
            false,
            AppSettings::default(),
            "/tmp/ws-new",
        );
        assert_eq!(switched_new.ui.theme, UiTheme::TokyoNight);
        assert_eq!(switched_new.ui.zoom_percent, 130);
        assert_eq!(switched_new.ui.layout, WorkbenchLayout::Row);
        assert_eq!(switched_new.storage_root, "/tmp/ws-new");
        assert_eq!(switched_new.storage_roots, vec!["/tmp/ws-a".to_string()]);

        // Existing workspace retains its own theme while merging bookmarks
        let mut existing = AppSettings::default();
        existing.ui.theme = UiTheme::Nord;
        let switched_existing = cur.merge_for_workspace_switch(
            true,
            existing,
            "/tmp/ws-existing",
        );
        assert_eq!(switched_existing.ui.theme, UiTheme::Nord);
        assert_eq!(switched_existing.storage_roots, vec!["/tmp/ws-a".to_string()]);
    }

    #[test]
    fn method_colors_normalize_css_and_serde() {
        let mut mc = MethodColors::default();
        assert!(mc.is_empty());
        assert!(mc.inline_style_css().is_empty());

        mc.set_for("post", Some("#FACC15".into()));
        mc.set_for("get", Some("#00f".into()));
        mc.set_for("delete", Some("red; background: url(x)".into()));

        assert_eq!(mc.post.as_deref(), Some("#facc15"));
        assert_eq!(mc.get.as_deref(), Some("#0000ff"));
        assert_eq!(mc.delete, None);

        let css = mc.inline_style_css();
        assert!(css.contains("--method-post: #facc15;"));
        assert!(css.contains("--method-post-soft: color-mix(in srgb, #facc15 15%, transparent);"));
        assert!(css.contains("--method-get: #0000ff;"));
        assert!(!css.contains("--method-delete:"));

        let ui = UiSettings {
            method_colors: mc.clone(),
            ..Default::default()
        };
        let json = serde_json::to_string(&ui).unwrap();
        let decoded: UiSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.method_colors, mc);

        // Empty method_colors omitted from JSON and defaults cleanly when missing.
        let empty_json = serde_json::to_string(&UiSettings::default()).unwrap();
        assert!(!empty_json.contains("method_colors"));
        let missing: UiSettings = serde_json::from_str(r#"{"ui_font_size_px":13}"#).unwrap();
        assert!(missing.method_colors.is_empty());
    }

    #[test]
    fn appearance_overrides_css_and_clamping() {
        let mut ui = UiSettings::default();
        assert!(ui.appearance_inline_css().is_empty());

        ui.accent_color = Some("#3B82F6".into());
        ui.ui_font_family = UiFontFamily::Rounded;
        ui.mono_font_family = MonoFontFamily::FiraCode;
        ui.corner_radius = CornerRadius::Sharp;
        ui.editor_line_height_pct = 999;

        let ui = ui.clamped();
        assert_eq!(ui.accent_color.as_deref(), Some("#3b82f6"));
        assert_eq!(ui.editor_line_height_pct, UiSettings::LINE_HEIGHT_MAX_PCT);

        let css = ui.appearance_inline_css();
        assert!(css.contains("--accent: #3b82f6;"));
        assert!(css.contains("--font: ui-rounded"));
        assert!(css.contains("--mono: \"Fira Code\""));
        assert!(css.contains("--radius-sm: 2px;"));
        assert!(css.contains("--lh-body: 2.00;"));

        let bad_accent = UiSettings {
            accent_color: Some("not-a-color".into()),
            ..Default::default()
        }
        .clamped();
        assert_eq!(bad_accent.accent_color, None);
    }
}
