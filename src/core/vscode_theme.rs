use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::runtime::postman_defaults::strip_json_comments;

const MAX_INCLUDE_DEPTH: usize = 4;

/// Imported VS Code color theme mapped onto Blitz CSS custom properties.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    /// Stable slug identifier (e.g. `vscode-dracula-soft`).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// True for light-background themes (activates `.theme-custom-light` base tokens).
    #[serde(default)]
    pub is_light: bool,
    /// Swatch accent color shown in theme selector dots (`#rrggbb`).
    pub dot_color: String,
    /// CSS custom property overrides applied inline on `.app-shell`.
    #[serde(default)]
    pub vars: BTreeMap<String, String>,
}

impl CustomTheme {
    /// Serialize sanitized `--var: value;` declarations for `.app-shell` inline `style`.
    pub fn inline_style_css(&self) -> String {
        let mut out = String::with_capacity(self.vars.len() * 28);
        for (k, v) in &self.vars {
            if !is_safe_css_var_name(k) || !is_safe_css_value(v) {
                continue;
            }
            out.push_str(k);
            out.push_str(": ");
            out.push_str(v);
            out.push_str("; ");
        }
        out
    }
}

fn is_safe_css_var_name(name: &str) -> bool {
    name.starts_with("--")
        && name.len() > 2
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_safe_css_value(val: &str) -> bool {
    let trimmed = val.trim();
    !trimmed.is_empty()
        && !trimmed.contains(';')
        && !trimmed.contains('{')
        && !trimmed.contains('}')
        && !trimmed.contains('\n')
        && !trimmed.contains('\r')
}

/// Strip trailing commas before `}` or `]` outside JSON string literals.
pub fn strip_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut in_string = false;
    let mut escape = false;
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn parse_jsonc_object(raw: &str) -> Result<Map<String, Value>, String> {
    let without_bom = raw.trim_start_matches('\u{feff}');
    let no_comments = strip_json_comments(without_bom);
    let clean = strip_trailing_commas(&no_comments);
    let val: Value = serde_json::from_str(&clean)
        .map_err(|e| format!("Invalid VS Code theme JSON/JSONC: {e}"))?;
    val.as_object()
        .cloned()
        .ok_or_else(|| "VS Code theme root must be a JSON object".to_string())
}

fn load_merged_theme_object(
    path: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
) -> Result<Map<String, Value>, String> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical) {
        return Ok(Map::new());
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
    let mut obj = parse_jsonc_object(&raw)?;

    if depth < MAX_INCLUDE_DEPTH {
        if let Some(inc_rel) = obj
            .get("include")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some(parent) = path.parent() {
                let inc_path = parent.join(inc_rel);
                if inc_path.is_file() {
                    if let Ok(base_obj) = load_merged_theme_object(&inc_path, depth + 1, visited) {
                        obj = merge_theme_objects(base_obj, obj);
                    }
                }
            }
        }
    }
    Ok(obj)
}

fn merge_theme_objects(
    mut base: Map<String, Value>,
    overlay: Map<String, Value>,
) -> Map<String, Value> {
    for (k, v) in overlay {
        match k.as_str() {
            "colors" => {
                if let (Some(base_c), Some(over_c)) = (
                    base.get_mut("colors").and_then(|c| c.as_object_mut()),
                    v.as_object(),
                ) {
                    for (ck, cv) in over_c {
                        base_c.insert(ck.clone(), cv.clone());
                    }
                } else {
                    base.insert(k, v);
                }
            }
            "tokenColors" => {
                if let (Some(base_t), Some(over_t)) = (
                    base.get_mut("tokenColors").and_then(|t| t.as_array_mut()),
                    v.as_array(),
                ) {
                    base_t.extend(over_t.iter().cloned());
                } else {
                    base.insert(k, v);
                }
            }
            "semanticTokenColors" => {
                if let (Some(base_s), Some(over_s)) = (
                    base.get_mut("semanticTokenColors")
                        .and_then(|s| s.as_object_mut()),
                    v.as_object(),
                ) {
                    for (sk, sv) in over_s {
                        base_s.insert(sk.clone(), sv.clone());
                    }
                } else {
                    base.insert(k, v);
                }
            }
            _ => {
                base.insert(k, v);
            }
        }
    }
    base
}

fn fallback_name_from_path(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("VS Code Theme");
    let stripped = stem
        .strip_suffix(".color-theme")
        .or_else(|| stem.strip_suffix("-color-theme"))
        .unwrap_or(stem);
    stripped.trim().to_string()
}

/// Import and convert a VS Code `.json` / `.jsonc` color theme file from disk.
pub fn parse_vscode_theme_file(path: &Path) -> Result<CustomTheme, String> {
    let mut visited = HashSet::new();
    let obj = load_merged_theme_object(path, 0, &mut visited)?;
    let fallback = fallback_name_from_path(path);
    build_custom_theme_from_object(&obj, &fallback)
}

/// Parse a VS Code `.json` / `.jsonc` color theme from raw text.
#[allow(dead_code)]
pub fn parse_vscode_theme_str(raw: &str, fallback_name: &str) -> Result<CustomTheme, String> {
    let obj = parse_jsonc_object(raw)?;
    build_custom_theme_from_object(&obj, fallback_name)
}

fn slugify_theme_id(name: &str) -> String {
    let mut slug = String::from("vscode-");
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && slug.len() > "vscode-".len() {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.len() <= "vscode-".len() {
        slug.push_str("custom");
    }
    slug
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: f64,
}

impl Rgba {
    const WHITE: Self = Self::rgb(255, 255, 255);
    const BLACK: Self = Self::rgb(0, 0, 0);

    const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    fn parse_hex(raw: &str) -> Option<Self> {
        let s = raw.trim().strip_prefix('#')?;
        match s.len() {
            3 | 4 => {
                let bytes = s.as_bytes();
                let nib = |b: u8| -> Option<u8> {
                    let v = (b as char).to_digit(16)? as u8;
                    Some((v << 4) | v)
                };
                let r = nib(bytes[0])?;
                let g = nib(bytes[1])?;
                let b = nib(bytes[2])?;
                let a = if s.len() == 4 {
                    nib(bytes[3])? as f64 / 255.0
                } else {
                    1.0
                };
                Some(Self { r, g, b, a })
            }
            6 | 8 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                let a = if s.len() == 8 {
                    u8::from_str_radix(&s[6..8], 16).ok()? as f64 / 255.0
                } else {
                    1.0
                };
                Some(Self { r, g, b, a })
            }
            _ => None,
        }
    }

    fn opaque(self) -> Self {
        Self { a: 1.0, ..self }
    }

    fn composite_over(self, backdrop: Self) -> Self {
        if self.a >= 0.995 {
            return self.opaque();
        }
        let inv = 1.0 - self.a;
        Self {
            r: (self.r as f64 * self.a + backdrop.r as f64 * inv).round().clamp(0.0, 255.0) as u8,
            g: (self.g as f64 * self.a + backdrop.g as f64 * inv).round().clamp(0.0, 255.0) as u8,
            b: (self.b as f64 * self.a + backdrop.b as f64 * inv).round().clamp(0.0, 255.0) as u8,
            a: 1.0,
        }
    }

    fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    fn rgba_css(self, alpha: f64) -> String {
        let clamped = alpha.clamp(0.0, 1.0);
        format!("rgba({}, {}, {}, {:.2})", self.r, self.g, self.b, clamped)
    }

    fn to_css(self) -> String {
        if self.a >= 0.995 {
            self.hex()
        } else {
            self.rgba_css(self.a)
        }
    }

    fn mix(self, other: Self, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            r: (self.r as f64 * inv + other.r as f64 * t).round().clamp(0.0, 255.0) as u8,
            g: (self.g as f64 * inv + other.g as f64 * t).round().clamp(0.0, 255.0) as u8,
            b: (self.b as f64 * inv + other.b as f64 * t).round().clamp(0.0, 255.0) as u8,
            a: 1.0,
        }
    }

    fn lighten(self, amount: f64) -> Self {
        self.mix(Self::WHITE, amount)
    }

    fn darken(self, amount: f64) -> Self {
        self.mix(Self::BLACK, amount)
    }

    fn luminance(self) -> f64 {
        fn lin(c: u8) -> f64 {
            let s = c as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.luminance();
        let l2 = other.luminance();
        let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn chroma(self) -> u8 {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        max.saturating_sub(min)
    }

    fn best_text_on(self) -> Self {
        let dark_ink = Self::rgb(11, 14, 20);
        if Self::WHITE.contrast_ratio(self) >= dark_ink.contrast_ratio(self) {
            Self::WHITE
        } else {
            dark_ink
        }
    }

    fn ensure_contrast(self, bg: Self, min_ratio: f64) -> Self {
        let mut cur = self.composite_over(bg);
        if cur.contrast_ratio(bg) >= min_ratio {
            return cur;
        }
        let target = if bg.luminance() > 0.42 {
            Self::BLACK
        } else {
            Self::WHITE
        };
        for step in 1..=20 {
            let candidate = cur.mix(target, step as f64 / 20.0);
            if candidate.contrast_ratio(bg) >= min_ratio {
                return candidate;
            }
        }
        cur = target;
        cur
    }
}

fn color_from_map(colors: &Map<String, Value>, keys: &[&str]) -> Option<Rgba> {
    for &key in keys {
        if let Some(raw) = colors.get(key).and_then(|v| v.as_str()) {
            if let Some(c) = Rgba::parse_hex(raw) {
                return Some(c);
            }
        }
    }
    None
}

fn extract_token_color(
    token_colors: &[Value],
    semantic: Option<&Map<String, Value>>,
    scopes: &[&str],
    semantic_keys: &[&str],
) -> Option<Rgba> {
    // 1. Check semanticTokenColors first if specified
    if let Some(sem) = semantic {
        for sk in semantic_keys {
            if let Some(entry) = sem.get(*sk) {
                if let Some(s) = entry.as_str() {
                    if let Some(c) = Rgba::parse_hex(s) {
                        return Some(c);
                    }
                } else if let Some(s) = entry.get("foreground").and_then(|v| v.as_str()) {
                    if let Some(c) = Rgba::parse_hex(s) {
                        return Some(c);
                    }
                }
            }
        }
    }

    // 2. Match exact scope before prefix scope across tokenColors
    let mut prefix_match: Option<Rgba> = None;
    for target in scopes {
        for rule in token_colors {
            let Some(fg_hex) = rule
                .get("settings")
                .and_then(|s| s.get("foreground"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            let Some(color) = Rgba::parse_hex(fg_hex) else {
                continue;
            };
            let Some(scope_val) = rule.get("scope") else {
                continue;
            };
            let rule_scopes: Vec<&str> = match scope_val {
                Value::String(s) => s.split(',').map(str::trim).collect(),
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .flat_map(|s| s.split(',').map(str::trim))
                    .collect(),
                _ => continue,
            };
            for rs in rule_scopes {
                if rs.eq_ignore_ascii_case(target) {
                    return Some(color);
                }
                if prefix_match.is_none()
                    && (rs.to_ascii_lowercase().starts_with(&format!("{}.", target.to_ascii_lowercase()))
                        || target.to_ascii_lowercase().starts_with(&format!("{rs}.")))
                {
                    prefix_match = Some(color);
                }
            }
        }
    }
    prefix_match
}

fn build_custom_theme_from_object(
    obj: &Map<String, Value>,
    fallback_name: &str,
) -> Result<CustomTheme, String> {
    let colors = obj.get("colors").and_then(|v| v.as_object());
    let token_colors = obj.get("tokenColors").and_then(|v| v.as_array());
    if colors.is_none() && token_colors.is_none() {
        return Err(
            "Not a valid VS Code color theme file: expected 'colors' or 'tokenColors'".into(),
        );
    }

    let empty_map = Map::new();
    let colors = colors.unwrap_or(&empty_map);
    let empty_tokens = Vec::new();
    let token_colors = token_colors.unwrap_or(&empty_tokens);
    let semantic = obj.get("semanticTokenColors").and_then(|v| v.as_object());

    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if fallback_name.trim().is_empty() {
                "Imported VS Code Theme".to_string()
            } else {
                fallback_name.trim().to_string()
            }
        });
    let id = slugify_theme_id(&name);

    let type_str = obj
        .get("type")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();

    let raw_editor_bg = color_from_map(
        colors,
        &["editor.background", "sideBar.background", "panel.background"],
    );
    let is_light = match type_str.as_str() {
        "light" | "hclight" => true,
        "dark" | "hcdark" | "hc" => false,
        _ => raw_editor_bg
            .map(|c| c.opaque().luminance() > 0.42)
            .unwrap_or(false),
    };

    let default_editor_bg = if is_light {
        Rgba::rgb(255, 255, 255)
    } else {
        Rgba::rgb(30, 30, 30)
    };
    let editor_bg = raw_editor_bg
        .map(|c| c.composite_over(default_editor_bg))
        .unwrap_or(default_editor_bg);

    let default_fg = if is_light {
        Rgba::rgb(31, 35, 40)
    } else {
        Rgba::rgb(212, 212, 212)
    };
    let fg = color_from_map(
        colors,
        &[
            "editor.foreground",
            "foreground",
            "sideBar.foreground",
            "panelTitle.activeForeground",
        ],
    )
    .unwrap_or(default_fg)
    .ensure_contrast(editor_bg, 4.5);

    let sidebar_bg = color_from_map(
        colors,
        &["sideBar.background", "activityBar.background", "panel.background"],
    )
    .map(|c| c.composite_over(editor_bg))
    .unwrap_or_else(|| {
        if is_light {
            editor_bg.darken(0.03)
        } else {
            editor_bg.darken(0.14)
        }
    });

    let panel_bg = color_from_map(
        colors,
        &[
            "editorGroupHeader.tabsBackground",
            "panel.background",
            "titleBar.activeBackground",
            "sideBar.background",
        ],
    )
    .map(|c| c.composite_over(editor_bg))
    .unwrap_or(sidebar_bg);

    let void_bg = color_from_map(
        colors,
        &[
            "titleBar.activeBackground",
            "activityBar.background",
            "statusBar.background",
        ],
    )
    .map(|c| c.composite_over(sidebar_bg))
    .unwrap_or_else(|| {
        if is_light {
            sidebar_bg.darken(0.03)
        } else {
            sidebar_bg.darken(0.18)
        }
    });

    let elevated_bg = color_from_map(
        colors,
        &[
            "editorWidget.background",
            "menu.background",
            "quickInput.background",
            "dropdown.background",
        ],
    )
    .map(|c| c.composite_over(editor_bg))
    .unwrap_or_else(|| {
        if is_light {
            editor_bg.darken(0.04)
        } else {
            editor_bg.lighten(0.06)
        }
    });

    let highlight_bg = color_from_map(
        colors,
        &[
            "list.hoverBackground",
            "tab.activeBackground",
            "editor.lineHighlightBackground",
        ],
    )
    .map(|c| c.composite_over(editor_bg))
    .unwrap_or_else(|| {
        if is_light {
            editor_bg.darken(0.08)
        } else {
            editor_bg.lighten(0.11)
        }
    });

    let input_bg = color_from_map(colors, &["input.background", "dropdown.background"])
        .map(|c| c.composite_over(editor_bg))
        .unwrap_or_else(|| {
            if is_light {
                editor_bg.mix(Rgba::WHITE, 0.5)
            } else {
                sidebar_bg.darken(0.10)
            }
        });

    let fg_muted = color_from_map(
        colors,
        &[
            "descriptionForeground",
            "sideBar.foreground",
            "tab.inactiveForeground",
        ],
    )
    .map(|c| c.ensure_contrast(editor_bg, 3.2))
    .unwrap_or_else(|| fg.mix(editor_bg, 0.30).ensure_contrast(editor_bg, 3.2));

    let fg_faint = color_from_map(
        colors,
        &[
            "editorLineNumber.foreground",
            "tab.inactiveForeground",
            "descriptionForeground",
        ],
    )
    .map(|c| c.ensure_contrast(editor_bg, 2.3))
    .unwrap_or_else(|| fg.mix(editor_bg, 0.50).ensure_contrast(editor_bg, 2.3));

    // Accent selection: prefer saturated UI accent keys over dull grey focus borders.
    let accent_keys = [
        "button.background",
        "textLink.foreground",
        "activityBarBadge.background",
        "badge.background",
        "progressBar.background",
        "focusBorder",
        "editorCursor.foreground",
        "tab.activeBorderTop",
        "tab.activeBorder",
        "list.highlightForeground",
    ];
    let fallback_accent = if is_light {
        Rgba::rgb(9, 105, 218)
    } else {
        Rgba::rgb(78, 161, 255)
    };
    let mut accent = None;
    let mut neutral_fallback = None;
    for key in accent_keys {
        if let Some(c) = color_from_map(colors, &[key]) {
            let opaque = c.composite_over(editor_bg);
            if opaque.chroma() >= 28 && opaque.contrast_ratio(editor_bg) >= 1.25 {
                accent = Some(opaque);
                break;
            }
            if neutral_fallback.is_none() && opaque.contrast_ratio(editor_bg) >= 2.2 {
                neutral_fallback = Some(opaque);
            }
        }
    }
    let accent = accent.or(neutral_fallback).unwrap_or(fallback_accent);
    let accent_bright = if is_light {
        accent.darken(0.14).ensure_contrast(editor_bg, 3.0)
    } else {
        accent.lighten(0.16)
    };
    let accent_dim = accent.darken(0.16);
    let accent_ink = color_from_map(colors, &["button.foreground"])
        .map(|c| c.composite_over(accent))
        .filter(|c| c.contrast_ratio(accent) >= 3.2)
        .unwrap_or_else(|| accent.best_text_on());

    let border_raw = color_from_map(
        colors,
        &[
            "panel.border",
            "sideBar.border",
            "editorGroup.border",
            "input.border",
            "widget.border",
            "contrastBorder",
        ],
    );
    let border_color = border_raw
        .map(|c| {
            let comp = c.composite_over(editor_bg);
            if c.a < 0.99 {
                c
            } else {
                Rgba {
                    a: if is_light { 0.30 } else { 0.45 },
                    ..comp
                }
            }
        })
        .unwrap_or_else(|| fg.mix(editor_bg, 0.72));
    let border_strong_color = fg.mix(editor_bg, if is_light { 0.56 } else { 0.52 });
    let hairline = if is_light {
        fg.rgba_css(0.11)
    } else {
        fg.rgba_css(0.08)
    };

    // Semantic status colors
    let ok_default = if is_light {
        Rgba::rgb(26, 127, 55)
    } else {
        Rgba::rgb(70, 201, 122)
    };
    let err_default = if is_light {
        Rgba::rgb(207, 34, 46)
    } else {
        Rgba::rgb(230, 115, 123)
    };
    let warn_default = if is_light {
        Rgba::rgb(154, 103, 0)
    } else {
        Rgba::rgb(230, 185, 102)
    };
    let info_default = if is_light {
        Rgba::rgb(9, 105, 218)
    } else {
        Rgba::rgb(106, 176, 243)
    };

    let ok = color_from_map(
        colors,
        &[
            "gitDecoration.addedResourceForeground",
            "testing.iconPassed",
            "terminal.ansiGreen",
        ],
    )
    .unwrap_or(ok_default)
    .ensure_contrast(editor_bg, 3.2);

    let err = color_from_map(
        colors,
        &[
            "editorError.foreground",
            "gitDecoration.deletedResourceForeground",
            "errorForeground",
            "terminal.ansiRed",
        ],
    )
    .unwrap_or(err_default)
    .ensure_contrast(editor_bg, 3.2);

    let warn = color_from_map(
        colors,
        &[
            "editorWarning.foreground",
            "gitDecoration.modifiedResourceForeground",
            "terminal.ansiYellow",
        ],
    )
    .unwrap_or(warn_default)
    .ensure_contrast(editor_bg, 3.2);

    let info = color_from_map(
        colors,
        &[
            "editorInfo.foreground",
            "textLink.foreground",
            "terminal.ansiBlue",
        ],
    )
    .unwrap_or(info_default)
    .ensure_contrast(editor_bg, 3.2);

    let cyan = color_from_map(colors, &["terminal.ansiCyan", "terminal.ansiBrightCyan"])
        .unwrap_or_else(|| {
            if is_light {
                Rgba::rgb(14, 116, 144)
            } else {
                Rgba::rgb(84, 196, 211)
            }
        })
        .ensure_contrast(editor_bg, 3.2);

    let magenta = color_from_map(
        colors,
        &["terminal.ansiMagenta", "terminal.ansiBrightMagenta"],
    )
    .unwrap_or_else(|| {
        if is_light {
            Rgba::rgb(130, 80, 223)
        } else {
            Rgba::rgb(184, 142, 242)
        }
    })
    .ensure_contrast(editor_bg, 3.2);

    // Syntax colors from tokenColors with contrast guarantee
    let syn_key = extract_token_color(
        token_colors,
        semantic,
        &[
            "support.type.property-name.json",
            "support.type.property-name",
            "variable.other.property",
            "entity.name.tag",
            "variable",
        ],
        &["property", "variable"],
    )
    .unwrap_or(info)
    .ensure_contrast(editor_bg, 3.2);

    let syn_str = extract_token_color(
        token_colors,
        semantic,
        &["string.quoted", "string"],
        &["string"],
    )
    .unwrap_or(ok)
    .ensure_contrast(editor_bg, 3.2);

    let syn_num = extract_token_color(
        token_colors,
        semantic,
        &["constant.numeric", "constant.other"],
        &["number"],
    )
    .unwrap_or(warn)
    .ensure_contrast(editor_bg, 3.2);

    let syn_bool = extract_token_color(
        token_colors,
        semantic,
        &["constant.language", "keyword.control", "keyword"],
        &["keyword"],
    )
    .unwrap_or(magenta)
    .ensure_contrast(editor_bg, 3.2);

    let js_keyword = extract_token_color(
        token_colors,
        semantic,
        &["keyword.control", "keyword", "storage.type", "storage"],
        &["keyword"],
    )
    .unwrap_or(magenta)
    .ensure_contrast(editor_bg, 3.2);

    let syn_comment = extract_token_color(
        token_colors,
        semantic,
        &["comment", "punctuation.definition.comment"],
        &["comment"],
    )
    .unwrap_or(fg_faint)
    .ensure_contrast(editor_bg, 2.3);

    let syn_punct = extract_token_color(
        token_colors,
        semantic,
        &["punctuation", "meta.brace"],
        &["operator"],
    )
    .unwrap_or(fg_muted)
    .ensure_contrast(editor_bg, 2.8);

    let hover_bg = color_from_map(colors, &["list.hoverBackground"])
        .map(|c| {
            if c.a < 0.99 {
                c.rgba_css(c.a.max(0.08))
            } else {
                c.rgba_css(if is_light { 0.08 } else { 0.14 })
            }
        })
        .unwrap_or_else(|| fg.rgba_css(if is_light { 0.06 } else { 0.07 }));

    let selection_bg = color_from_map(colors, &["editor.selectionBackground"])
        .map(|c| c.to_css())
        .unwrap_or_else(|| accent.rgba_css(if is_light { 0.22 } else { 0.28 }));

    let match_bg = color_from_map(
        colors,
        &[
            "editor.findMatchHighlightBackground",
            "editor.findMatchBackground",
        ],
    )
    .map(|c| c.to_css())
    .unwrap_or_else(|| warn.rgba_css(0.35));

    let glass_bg = sidebar_bg.rgba_css(if is_light { 0.94 } else { 0.95 });
    let glass_bg_strong = elevated_bg.rgba_css(0.98);
    let glass_shine = if is_light {
        "inset 0 1px 0 rgba(255, 255, 255, 0.75)".to_string()
    } else {
        "inset 0 1px 0 rgba(255, 255, 255, 0.05)".to_string()
    };
    let shadow_modal = if is_light {
        "0 20px 56px rgba(31, 35, 40, 0.16), 0 0 0 1px rgba(31, 35, 40, 0.12)".to_string()
    } else {
        "0 20px 60px rgba(0, 0, 0, 0.56), inset 0 1px 0 rgba(255, 255, 255, 0.05)".to_string()
    };

    let mut vars = BTreeMap::new();
    let mut set = |k: &str, v: String| {
        vars.insert(k.to_string(), v);
    };

    // Palette base & surfaces
    set("--spot-green", accent.hex());
    set("--spot-green-bright", accent_bright.hex());
    set("--spot-green-dim", accent_dim.hex());
    set("--spot-void", void_bg.hex());
    set("--spot-black", sidebar_bg.hex());
    set("--spot-elevated", elevated_bg.hex());
    set("--spot-highlight", highlight_bg.hex());
    set("--spot-muted", fg_muted.hex());
    set("--spot-faint", fg_faint.hex());

    set("--surface-base", sidebar_bg.hex());
    set("--surface-panel", panel_bg.hex());
    set("--surface-editor", editor_bg.hex());
    set("--surface-raised", elevated_bg.hex());
    set("--surface-border", border_color.to_css());

    set("--paper", editor_bg.hex());
    set("--paper-solid", editor_bg.hex());
    set("--paper-dim", sidebar_bg.hex());
    set("--paper-mute", elevated_bg.hex());

    set("--hairline", hairline);
    set("--rule", border_color.to_css());
    set("--line", border_color.to_css());
    set("--line-strong", border_strong_color.hex());

    set("--gray-1", sidebar_bg.hex());
    set("--gray-2", elevated_bg.hex());
    set("--gray-3", highlight_bg.hex());
    set("--gray-4", fg_faint.hex());
    set("--gray-5", fg_muted.hex());
    set("--gray-6", fg.hex());

    set("--bg", editor_bg.hex());
    set("--bg-panel", panel_bg.hex());
    set("--bg-elevated", elevated_bg.hex());
    set("--bg-input", input_bg.hex());
    set("--bg-hover", hover_bg);

    set("--border", border_color.to_css());
    set("--border-strong", border_strong_color.hex());

    set("--text", fg.hex());
    set("--text-muted", fg_muted.hex());
    set("--text-faint", fg_faint.hex());

    set("--accent", accent.hex());
    set("--accent-dim", accent_dim.hex());
    set("--accent-ink", accent_ink.hex());
    set("--accent-orange", syn_num.hex());
    set("--focus-ring", accent.rgba_css(0.42));

    // Notice `--accent-soft` and `--bg-active` are intentionally omitted so
    // `.app-shell.accent-soft | .accent-normal | .accent-strong` scales `--accent` dynamically.

    set("--body-bg", sidebar_bg.hex());
    set("--body-bg-image", "none".to_string());
    set("--selection", selection_bg);
    set("--match-bg", match_bg);
    set("--match-fg", fg.hex());

    // Semantic status
    set("--ok", ok.hex());
    set("--ok-soft", ok.rgba_css(0.15));
    set("--err", err.hex());
    set("--err-soft", err.rgba_css(0.15));
    set("--warn", warn.hex());
    set("--warn-soft", warn.rgba_css(0.15));
    set("--info", info.hex());
    set("--info-soft", info.rgba_css(0.15));

    // Methods & protocols
    set("--method-get", info.hex());
    set("--method-post", ok.hex());
    set("--method-put", warn.hex());
    set("--method-patch", magenta.hex());
    set("--method-delete", err.hex());
    set("--method-head", cyan.hex());
    set("--method-options", js_keyword.hex());

    set("--proto-http", ok.hex());
    set("--proto-ws", magenta.hex());
    set("--proto-grpc", syn_num.hex());
    set("--proto-mqtt", cyan.hex());
    set("--proto-mcp", warn.hex());
    set("--proto-sse", info.hex());
    set("--proto-graphql-ws", js_keyword.hex());
    set("--proto-socketio", accent_bright.hex());

    // Glass & shadow
    set("--glass-bg", glass_bg);
    set("--glass-bg-strong", glass_bg_strong);
    set("--glass-border", format!("1px solid {}", border_color.to_css()));
    set("--glass-shine", glass_shine);
    set("--shadow-modal", shadow_modal);

    // Syntax & JS mirror
    set("--syn-key", syn_key.hex());
    set("--syn-str", syn_str.hex());
    set("--syn-num", syn_num.hex());
    set("--syn-bool", syn_bool.hex());
    set("--syn-null", syn_comment.hex());
    set("--syn-punct", syn_punct.hex());

    set("--js-keyword", js_keyword.hex());
    set("--js-string", syn_str.hex());
    set("--js-number", syn_num.hex());

    // Variable tokens & diffs
    set("--var-env-fg", syn_num.hex());
    set("--var-env-bg", syn_num.rgba_css(0.15));
    set("--var-env-ring", syn_num.rgba_css(0.35));
    set("--var-path-fg", info.hex());
    set("--var-path-bg", info.rgba_css(0.15));
    set("--var-path-ring", info.rgba_css(0.35));

    set("--diff-add-fg", if is_light { ok.hex() } else { ok.lighten(0.35).hex() });
    set("--diff-del-fg", if is_light { err.hex() } else { err.lighten(0.35).hex() });

    if let Some(sb) = color_from_map(colors, &["scrollbarSlider.background"]) {
        set("--scrollbar-thumb", sb.to_css());
    }
    if let Some(sbh) = color_from_map(colors, &["scrollbarSlider.hoverBackground"]) {
        set("--scrollbar-thumb-hover", sbh.to_css());
    }

    Ok(CustomTheme {
        id,
        name,
        is_light,
        dot_color: accent.hex(),
        vars,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonc_with_comments_and_trailing_commas() {
        let raw = r##"{
            // VS Code theme comment
            "name": "Synthwave '84 Custom",
            "type": "dark",
            "colors": {
                "editor.background": "#262335",
                "editor.foreground": "#ffffff",
                "sideBar.background": "#241b2f",
                "button.background": "#ff7edb",
            },
            /* Block comment before tokenColors */
            "tokenColors": [
                {
                    "scope": ["string.quoted", "string"],
                    "settings": { "foreground": "#ff8b39" }
                },
                {
                    "scope": "keyword",
                    "settings": { "foreground": "#fede5d", }
                },
            ],
        }"##;
        let theme = parse_vscode_theme_str(raw, "fallback").expect("valid VS Code JSONC theme");
        assert_eq!(theme.name, "Synthwave '84 Custom");
        assert_eq!(theme.id, "vscode-synthwave-84-custom");
        assert!(!theme.is_light);
        assert_eq!(theme.dot_color, "#ff7edb");
        assert_eq!(theme.vars.get("--bg").map(String::as_str), Some("#262335"));
        assert_eq!(theme.vars.get("--js-string").map(String::as_str), Some("#ff8b39"));
        assert_eq!(theme.vars.get("--js-keyword").map(String::as_str), Some("#fede5d"));
        assert!(!theme.vars.contains_key("--accent-soft"));
        assert!(!theme.vars.contains_key("--bg-active"));
        let css = theme.inline_style_css();
        assert!(css.contains("--bg: #262335;"));
    }

    #[test]
    fn detects_light_mode_without_explicit_type_and_computes_dark_accent_ink() {
        let raw = r##"{
            "name": "Sunny Yellow Day",
            "colors": {
                "editor.background": "#faf8f5",
                "editor.foreground": "#1e293b",
                "button.background": "#facc15"
            }
        }"##;
        let theme = parse_vscode_theme_str(raw, "sunny").unwrap();
        assert!(theme.is_light);
        // Preserves explicit saturated accent and picks dark ink on bright yellow button
        assert_eq!(theme.vars.get("--accent").map(String::as_str), Some("#facc15"));
        assert_eq!(theme.vars.get("--accent-ink").map(String::as_str), Some("#0b0e14"));
    }

    #[test]
    fn rejects_non_theme_json() {
        let err = parse_vscode_theme_str(r#"{"name": "not-a-theme", "version": "1.0"}"#, "bad")
            .unwrap_err();
        assert!(err.contains("VS Code color theme"));
    }

    #[test]
    fn resolves_relative_include_base_theme() {
        let dir = std::env::temp_dir().join(format!("blitz-vscode-theme-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let base_path = dir.join("base.json");
        let child_path = dir.join("child.color-theme.json");

        std::fs::write(
            &base_path,
            r##"{
                "colors": {
                    "editor.background": "#101418",
                    "editor.foreground": "#dce3ea"
                },
                "tokenColors": [
                    { "scope": "string", "settings": { "foreground": "#7bd88f" } }
                ]
            }"##,
        )
        .unwrap();
        std::fs::write(
            &child_path,
            r##"{
                "include": "./base.json",
                "colors": {
                    "button.background": "#5ad4e6"
                }
            }"##,
        )
        .unwrap();

        let imported = parse_vscode_theme_file(&child_path).unwrap();
        assert_eq!(imported.name, "child");
        assert_eq!(imported.vars.get("--bg").map(String::as_str), Some("#101418"));
        assert_eq!(imported.vars.get("--accent").map(String::as_str), Some("#5ad4e6"));
        assert_eq!(imported.vars.get("--syn-str").map(String::as_str), Some("#7bd88f"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
