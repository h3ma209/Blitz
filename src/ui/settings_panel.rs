use dioxus::prelude::*;
use super::{SelectMenu, SelectOption};

use crate::core::{
    AccentIntensity, AppSettings, ClientCertSettings, CloudSyncSettings, CornerRadius,
    DefaultResponseTab, MethodColors, MonoFontFamily, ProxyMode, ProxySettings, UiDensity,
    UiFontFamily, UiSettings, UiTheme,
};

#[derive(Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum SettingsEvent {
    Close,
    Save(AppSettings),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Network,
    Certificates,
    CloudSync,
    Workspace,
}

/// Full-page settings editor with modern category sidebar, segmented cards, and clean controls.
#[component]
pub fn SettingsPanel(
    settings: ReadSignal<AppSettings>,
    data_root: ReadSignal<String>,
    mut active_tab: Signal<SettingsTab>,
    on_event: EventHandler<SettingsEvent>,
) -> Element {
    let s_now = settings();
    let data_root_show = data_root();
    let mut last_prop = use_signal(|| s_now.clone());

    let mut proxy_mode = use_signal(|| s_now.proxy.mode);
    let mut host_port = use_signal(|| s_now.proxy.host_port.clone());
    let mut cert_path = use_signal(|| s_now.client_cert.cert_path.clone());
    let mut cert_pass = use_signal(|| s_now.client_cert.passphrase.clone());
    let mut cert_enabled = use_signal(|| s_now.client_cert.enabled);
    let mut zoom = use_signal(|| s_now.ui.zoom_percent);
    let mut ui_font = use_signal(|| s_now.ui.ui_font_size_px);
    let mut input_font = use_signal(|| s_now.ui.input_font_size_px);
    let mut editor_font = use_signal(|| s_now.ui.editor_font_size_px);
    let mut response_font = use_signal(|| s_now.ui.response_font_size_px);
    let mut sidebar_w = use_signal(|| s_now.ui.sidebar_width_px);
    let mut request_h = use_signal(|| s_now.ui.request_pane_height_px);
    let mut console_h = use_signal(|| s_now.ui.console_height_px);
    let mut toolbar_h = use_signal(|| s_now.ui.toolbar_height_px);
    let mut density = use_signal(|| s_now.ui.density);
    let mut wrap_editor = use_signal(|| s_now.ui.wrap_editor_text);
    let mut tab_size = use_signal(|| s_now.ui.tab_size);
    let mut theme = use_signal(|| s_now.ui.theme);
    let mut custom_themes = use_signal(|| s_now.ui.custom_themes.clone());
    let mut active_custom_id = use_signal(|| s_now.ui.active_custom_theme_id.clone());
    let mut theme_import_note = use_signal(|| None::<String>);
    let mut accent = use_signal(|| s_now.ui.accent_intensity);
    let mut method_colors = use_signal(|| s_now.ui.method_colors.clone());
    let mut accent_color = use_signal(|| s_now.ui.accent_color.clone());
    let mut ui_font_family = use_signal(|| s_now.ui.ui_font_family);
    let mut mono_font_family = use_signal(|| s_now.ui.mono_font_family);
    let mut corner_radius = use_signal(|| s_now.ui.corner_radius);
    let mut line_height_pct = use_signal(|| s_now.ui.editor_line_height_pct);
    let mut reduce_motion = use_signal(|| s_now.ui.reduce_motion);
    let mut storage_root = use_signal(|| s_now.storage_root.clone());
    let mut storage_roots = use_signal(|| s_now.storage_roots.clone());
    let mut bookmark_draft = use_signal(String::new);
    let mut show_status = use_signal(|| s_now.ui.show_status_bar);
    let mut default_resp_tab = use_signal(|| s_now.ui.default_response_tab);
    let mut workbench_layout = use_signal(|| s_now.ui.layout);
    let mut splash_ms = use_signal(|| s_now.ui.splash_min_ms);
    let mut cloud_enabled = use_signal(|| s_now.cloud_sync.enabled);
    let mut cloud_remote = use_signal(|| s_now.cloud_sync.remote_url.clone());
    let mut cloud_clone = use_signal(|| s_now.cloud_sync.clone_path.clone());
    let mut cloud_commit_msg = use_signal(|| s_now.cloud_sync.commit_message.clone());
    let mut cloud_repo_filter = use_signal(String::new);
    let mut telemetry_enabled = use_signal(|| s_now.telemetry_enabled);
    let mut cloud_recent_repos = use_signal(|| {
        let mut cs = s_now.cloud_sync.clone();
        cs.record_recent_repo();
        cs.recent_repos
    });

    use_effect(move || {
        let s = settings();
        let prev = last_prop.peek().clone();
        if s == prev {
            return;
        }
        if s.proxy.mode != prev.proxy.mode {
            proxy_mode.set(s.proxy.mode);
        }
        if s.proxy.host_port != prev.proxy.host_port {
            host_port.set(s.proxy.host_port.clone());
        }
        if s.client_cert.cert_path != prev.client_cert.cert_path {
            cert_path.set(s.client_cert.cert_path.clone());
        }
        if s.client_cert.passphrase != prev.client_cert.passphrase {
            cert_pass.set(s.client_cert.passphrase.clone());
        }
        if s.client_cert.enabled != prev.client_cert.enabled {
            cert_enabled.set(s.client_cert.enabled);
        }
        if s.ui.zoom_percent != prev.ui.zoom_percent {
            zoom.set(s.ui.zoom_percent);
        }
        if s.ui.ui_font_size_px != prev.ui.ui_font_size_px {
            ui_font.set(s.ui.ui_font_size_px);
        }
        if s.ui.input_font_size_px != prev.ui.input_font_size_px {
            input_font.set(s.ui.input_font_size_px);
        }
        if s.ui.editor_font_size_px != prev.ui.editor_font_size_px {
            editor_font.set(s.ui.editor_font_size_px);
        }
        if s.ui.response_font_size_px != prev.ui.response_font_size_px {
            response_font.set(s.ui.response_font_size_px);
        }
        if s.ui.sidebar_width_px != prev.ui.sidebar_width_px {
            sidebar_w.set(s.ui.sidebar_width_px);
        }
        if s.ui.request_pane_height_px != prev.ui.request_pane_height_px {
            request_h.set(s.ui.request_pane_height_px);
        }
        if s.ui.console_height_px != prev.ui.console_height_px {
            console_h.set(s.ui.console_height_px);
        }
        if s.ui.toolbar_height_px != prev.ui.toolbar_height_px {
            toolbar_h.set(s.ui.toolbar_height_px);
        }
        if s.ui.density != prev.ui.density {
            density.set(s.ui.density);
        }
        if s.ui.wrap_editor_text != prev.ui.wrap_editor_text {
            wrap_editor.set(s.ui.wrap_editor_text);
        }
        if s.ui.tab_size != prev.ui.tab_size {
            tab_size.set(s.ui.tab_size);
        }
        if s.ui.theme != prev.ui.theme {
            theme.set(s.ui.theme);
        }
        if s.ui.custom_themes != prev.ui.custom_themes {
            custom_themes.set(s.ui.custom_themes.clone());
        }
        if s.ui.active_custom_theme_id != prev.ui.active_custom_theme_id {
            active_custom_id.set(s.ui.active_custom_theme_id.clone());
        }
        if s.ui.accent_intensity != prev.ui.accent_intensity {
            accent.set(s.ui.accent_intensity);
        }
        if s.ui.method_colors != prev.ui.method_colors {
            method_colors.set(s.ui.method_colors.clone());
        }
        if s.ui.accent_color != prev.ui.accent_color {
            accent_color.set(s.ui.accent_color.clone());
        }
        if s.ui.ui_font_family != prev.ui.ui_font_family {
            ui_font_family.set(s.ui.ui_font_family);
        }
        if s.ui.mono_font_family != prev.ui.mono_font_family {
            mono_font_family.set(s.ui.mono_font_family);
        }
        if s.ui.corner_radius != prev.ui.corner_radius {
            corner_radius.set(s.ui.corner_radius);
        }
        if s.ui.editor_line_height_pct != prev.ui.editor_line_height_pct {
            line_height_pct.set(s.ui.editor_line_height_pct);
        }
        if s.ui.reduce_motion != prev.ui.reduce_motion {
            reduce_motion.set(s.ui.reduce_motion);
        }
        if s.ui.show_status_bar != prev.ui.show_status_bar {
            show_status.set(s.ui.show_status_bar);
        }
        if s.ui.default_response_tab != prev.ui.default_response_tab {
            default_resp_tab.set(s.ui.default_response_tab);
        }
        if s.ui.layout != prev.ui.layout {
            workbench_layout.set(s.ui.layout);
        }
        if s.ui.splash_min_ms != prev.ui.splash_min_ms {
            splash_ms.set(s.ui.splash_min_ms);
        }
        if s.storage_root != prev.storage_root {
            storage_root.set(s.storage_root.clone());
        }
        if s.storage_roots != prev.storage_roots {
            storage_roots.set(s.storage_roots.clone());
        }
        if s.cloud_sync.enabled != prev.cloud_sync.enabled {
            cloud_enabled.set(s.cloud_sync.enabled);
        }
        if s.cloud_sync.remote_url != prev.cloud_sync.remote_url {
            cloud_remote.set(s.cloud_sync.remote_url.clone());
        }
        if s.cloud_sync.clone_path != prev.cloud_sync.clone_path {
            cloud_clone.set(s.cloud_sync.clone_path.clone());
        }
        if s.cloud_sync.commit_message != prev.cloud_sync.commit_message {
            cloud_commit_msg.set(s.cloud_sync.commit_message.clone());
        }
        if s.telemetry_enabled != prev.telemetry_enabled {
            telemetry_enabled.set(s.telemetry_enabled);
        }
        if s.cloud_sync.recent_repos != prev.cloud_sync.recent_repos {
            let mut cs = s.cloud_sync.clone();
            cs.record_recent_repo();
            cloud_recent_repos.set(cs.recent_repos);
        }
        last_prop.set(s);
    });

    let cloud_last_status = s_now.cloud_sync.last_status.clone();
    let cloud_last_branch = s_now.cloud_sync.last_branch.clone();
    let default_clone_hint = format!("{data_root_show}/cloud");
    let mut save_blocked = use_signal(|| false);
    let remote_missing = use_memo(move || {
        CloudSyncSettings {
            enabled: cloud_enabled(),
            remote_url: cloud_remote(),
            clone_path: cloud_clone(),
            ..Default::default()
        }
        .missing_remote(std::path::Path::new(&data_root()))
    });
    let remote_error = save_blocked() && remote_missing();

    let mode_str = match proxy_mode() {
        ProxyMode::Env => "env",
        ProxyMode::None => "none",
        ProxyMode::Custom => "custom",
    };
    let density_str = match density() {
        UiDensity::Comfortable => "comfortable",
        UiDensity::Compact => "compact",
    };
    let custom_list = custom_themes();
    let active_custom = active_custom_id()
        .filter(|id| custom_list.iter().any(|c| &c.id == id));
    let theme_select_val = if let Some(ref cid) = active_custom {
        format!("custom:{cid}")
    } else {
        format!("builtin:{}", theme().serde_key())
    };
    let accent_str = match accent() {
        AccentIntensity::Soft => "soft",
        AccentIntensity::Normal => "normal",
        AccentIntensity::Strong => "strong",
    };
    let resp_tab_str = match default_resp_tab() {
        DefaultResponseTab::Pretty => "pretty",
        DefaultResponseTab::Raw => "raw",
        DefaultResponseTab::Headers => "headers",
    };
    let tab_size_str = if tab_size() >= 4 { "4" } else { "2" };

    rsx! {
        div { class: "settings-page",
            div { class: "settings-page-head",
                div { class: "settings-header-meta",
                    h3 { "Settings & Preferences" }
                    span { class: "settings-data-path", title: "{data_root_show}", "Data: {data_root_show}" }
                }
                button {
                    class: "btn btn-ghost vars-close-btn",
                    r#type: "button",
                    title: "Back to workbench",
                    aria_label: "Close settings",
                    onclick: move |_| on_event.call(SettingsEvent::Close),
                    super::icons::ActionIcon { name: "close", size: 14 }
                    span { "Close" }
                }
            }

            div { class: "settings-layout",
                // Left Navigation Sidebar (categorized)
                aside { class: "settings-nav",
                    div { class: "settings-nav-section", "Interface" }
                    button {
                        r#type: "button",
                        class: if active_tab() == SettingsTab::Appearance { "settings-nav-item active" } else { "settings-nav-item" },
                        onclick: move |_| active_tab.set(SettingsTab::Appearance),
                        span { class: "settings-nav-icon", super::icons::ActionIcon { name: "theme", size: 18 } }
                        div { class: "settings-nav-text",
                            span { class: "settings-nav-title", "Appearance" }
                            span { class: "settings-nav-desc", "Theme, fonts & layout" }
                        }
                    }

                    div { class: "settings-nav-section", "Connectivity" }
                    button {
                        r#type: "button",
                        class: if active_tab() == SettingsTab::Network { "settings-nav-item active" } else { "settings-nav-item" },
                        onclick: move |_| active_tab.set(SettingsTab::Network),
                        span { class: "settings-nav-icon", super::icons::ActionIcon { name: "globe", size: 18 } }
                        div { class: "settings-nav-text",
                            span { class: "settings-nav-title", "Network & Proxy" }
                            span { class: "settings-nav-desc", "HTTP proxy settings" }
                        }
                    }
                    button {
                        r#type: "button",
                        class: if active_tab() == SettingsTab::Certificates { "settings-nav-item active" } else { "settings-nav-item" },
                        onclick: move |_| active_tab.set(SettingsTab::Certificates),
                        span { class: "settings-nav-icon", super::icons::ActionIcon { name: "lock", size: 18 } }
                        div { class: "settings-nav-text",
                            span { class: "settings-nav-title", "Certificates" }
                            span { class: "settings-nav-desc", "Client PEM identities" }
                        }
                    }

                    div { class: "settings-nav-section", "Storage & Sync" }
                    button {
                        r#type: "button",
                        class: if active_tab() == SettingsTab::Workspace { "settings-nav-item active" } else { "settings-nav-item" },
                        onclick: move |_| active_tab.set(SettingsTab::Workspace),
                        span { class: "settings-nav-icon", super::icons::ActionIcon { name: "folder", size: 18 } }
                        div { class: "settings-nav-text",
                            span { class: "settings-nav-title", "Workspace" }
                            span { class: "settings-nav-desc", "Data directory" }
                        }
                    }
                    button {
                        r#type: "button",
                        class: if active_tab() == SettingsTab::CloudSync { "settings-nav-item active" } else { "settings-nav-item" },
                        onclick: move |_| active_tab.set(SettingsTab::CloudSync),
                        span { class: "settings-nav-icon", super::icons::ActionIcon { name: "cloud", size: 18 } }
                        div { class: "settings-nav-text",
                            span { class: "settings-nav-title", "Git Cloud Sync" }
                            span { class: "settings-nav-desc", "Team sync & remote" }
                        }
                        span {
                            class: if cloud_enabled() { "settings-nav-badge on" } else { "settings-nav-badge" },
                            if cloud_enabled() { "ON" } else { "OFF" }
                        }
                    }
                }

                // Main Content Body
                div { class: "settings-page-body",
                    match active_tab() {
                        SettingsTab::Appearance => rsx! {
                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Theme & Color Scheme" }
                                    p { class: "hint", "Select UI color palette and green accent vibrance." }
                                }
                                div { class: "settings-grid-2",
                                    div { class: "settings-field",
                                        label { "Theme" }
                                        SelectMenu {
                                            value: theme_select_val.clone(),
                                            aria_label: "Theme".to_string(),
                                            on_change: move |val: String| {
                                                if let Some(cid) = val.strip_prefix("custom:") {
                                                    active_custom_id.set(Some(cid.to_string()));
                                                } else {
                                                    let key = val.strip_prefix("builtin:").unwrap_or(&val);
                                                    theme.set(UiTheme::from_key(key));
                                                    active_custom_id.set(None);
                                                }
                                            },
                                            options: custom_list
                                                .iter()
                                                .map(|ct| {
                                                    SelectOption::new(
                                                        format!("custom:{}", ct.id),
                                                        format!("{} (VS Code · {})", ct.name, if ct.is_light { "Light" } else { "Dark" }),
                                                    )
                                                    .in_group("Imported VS Code Themes")
                                                })
                                                .chain(UiTheme::all().iter().map(|t| {
                                                    SelectOption::new(
                                                        format!("builtin:{}", t.serde_key()),
                                                        format!("{} — {}", t.label(), t.description()),
                                                    )
                                                    .in_group("Built-in Themes")
                                                }))
                                                .collect::<Vec<_>>(),
                                        }
                                        div { class: "settings-theme-actions",
                                            button {
                                                r#type: "button",
                                                class: "btn btn-ghost",
                                                onclick: move |_| {
                                                    let Some((imported, errors)) =
                                                        crate::ui::theme_selector::pick_vscode_theme_files()
                                                    else {
                                                        return;
                                                    };
                                                    if !imported.is_empty() {
                                                        let mut list = custom_themes();
                                                        let mut latest_id = None;
                                                        let mut latest_name = String::new();
                                                        for ct in imported {
                                                            latest_id = Some(ct.id.clone());
                                                            latest_name = ct.name.clone();
                                                            if let Some(slot) =
                                                                list.iter_mut().find(|x| x.id == ct.id)
                                                            {
                                                                *slot = ct;
                                                            } else {
                                                                list.push(ct);
                                                            }
                                                        }
                                                        custom_themes.set(list);
                                                        if let Some(id) = latest_id {
                                                            active_custom_id.set(Some(id));
                                                        }
                                                        let msg = if errors.is_empty() {
                                                            format!("Added '{latest_name}' — click Save Changes to apply.")
                                                        } else {
                                                            format!(
                                                                "Added '{latest_name}', but {} failed: {}",
                                                                errors.len(),
                                                                errors.join("; ")
                                                            )
                                                        };
                                                        theme_import_note.set(Some(msg));
                                                    } else if !errors.is_empty() {
                                                        theme_import_note.set(Some(format!(
                                                            "Import failed: {}",
                                                            errors.join("; ")
                                                        )));
                                                    }
                                                },
                                                super::icons::ActionIcon { name: "import", size: 14 }
                                                span { "Import VS Code Theme…" }
                                            }
                                            if let Some(ref cid) = active_custom {
                                                {
                                                    let del_id = cid.clone();
                                                    rsx! {
                                                        button {
                                                            r#type: "button",
                                                            class: "btn btn-ghost",
                                                            onclick: move |_| {
                                                                let mut list = custom_themes();
                                                                list.retain(|c| c.id != del_id);
                                                                custom_themes.set(list);
                                                                active_custom_id.set(None);
                                                                theme_import_note.set(None);
                                                            },
                                                            super::icons::ActionIcon { name: "delete", size: 14 }
                                                            span { "Remove" }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if let Some(ref note) = theme_import_note() {
                                            p { class: "hint", style: "margin-top: 6px;", "{note}" }
                                        }
                                    }
                                    div { class: "settings-field",
                                        label { "Accent Intensity" }
                                        SelectMenu {
                                            value: accent_str.to_string(),
                                            aria_label: "Accent intensity".to_string(),
                                            on_change: move |v: String| {
                                                accent.set(match v.as_str() {
                                                    "soft" => AccentIntensity::Soft,
                                                    "strong" => AccentIntensity::Strong,
                                                    _ => AccentIntensity::Normal,
                                                });
                                            },
                                            options: vec![
                                                SelectOption::new("soft", "Subtle Soft"),
                                                SelectOption::new("normal", "Standard"),
                                                SelectOption::new("strong", "High Vibrance"),
                                            ],
                                        }
                                    }
                                    div { class: "settings-field",
                                        label { "Custom Accent Color" }
                                        {
                                            let custom_ac = accent_color();
                                            let ac_picker = custom_ac.clone().unwrap_or_else(|| "#26c260".to_string());
                                            let ac_is_custom = custom_ac.is_some();
                                            rsx! {
                                                div { class: "method-color-row",
                                                    input {
                                                        class: "method-color-picker",
                                                        r#type: "color",
                                                        aria_label: "Custom accent color",
                                                        value: "{ac_picker}",
                                                        oninput: move |evt| {
                                                            accent_color.set(MethodColors::normalize_hex(&evt.value()));
                                                        },
                                                    }
                                                    span { class: "method-color-hex",
                                                        if ac_is_custom { "{ac_picker}" } else { "Theme default" }
                                                    }
                                                    if ac_is_custom {
                                                        button {
                                                            r#type: "button",
                                                            class: "btn btn-ghost btn-xs method-color-reset",
                                                            title: "Reset accent color to theme default",
                                                            onclick: move |_| accent_color.set(None),
                                                            "Reset"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Request Method Colors" }
                                    p { class: "hint", "Override HTTP method colors (e.g. POST yellow, GET blue). Applies to badges, tabs, and sidebar file labels." }
                                }
                                div { class: "method-colors-grid",
                                    for &(key, label, default_hex) in MethodColors::ALL {
                                        {
                                            let custom = method_colors().get_for(key).map(|s| s.to_string());
                                            let is_custom = custom.is_some();
                                            let picker_val = custom.clone().unwrap_or_else(|| default_hex.to_string());
                                            let preview_style = match custom.as_deref() {
                                                Some(hex) => format!(
                                                    "color: {hex}; background: color-mix(in srgb, {hex} 15%, transparent); border-color: color-mix(in srgb, {hex} 30%, transparent);"
                                                ),
                                                None => String::new(),
                                            };
                                            rsx! {
                                                div { class: "method-color-row", key: "mc-{key}",
                                                    span {
                                                        class: "method-badge method-{key}",
                                                        style: "{preview_style}",
                                                        "{label}"
                                                    }
                                                    input {
                                                        class: "method-color-picker",
                                                        r#type: "color",
                                                        aria_label: "{label} method color",
                                                        value: "{picker_val}",
                                                        oninput: move |evt| {
                                                            let mut mc = method_colors();
                                                            mc.set_for(key, Some(evt.value()));
                                                            method_colors.set(mc);
                                                        },
                                                    }
                                                    span { class: "method-color-hex", "{picker_val}" }
                                                    if is_custom {
                                                        button {
                                                            r#type: "button",
                                                            class: "btn btn-ghost btn-xs method-color-reset",
                                                            title: "Reset {label} to theme default",
                                                            onclick: move |_| {
                                                                let mut mc = method_colors();
                                                                mc.set_for(key, None);
                                                                method_colors.set(mc);
                                                            },
                                                            "Reset"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                div { class: "settings-card-foot",
                                    button {
                                        r#type: "button",
                                        class: "btn btn-ghost",
                                        disabled: method_colors().is_empty(),
                                        onclick: move |_| method_colors.set(MethodColors::default()),
                                        "Reset method colors to theme"
                                    }
                                }
                            }

                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Fonts & Corners" }
                                    p { class: "hint", "Choose UI and code font families and adjust corner rounding." }
                                }
                                div { class: "settings-grid-2",
                                    div { class: "settings-field",
                                        label { "UI Font Family" }
                                        select {
                                            value: "{ui_font_family().serde_key()}",
                                            onchange: move |evt: Event<FormData>| {
                                                ui_font_family.set(UiFontFamily::from_key(&evt.value()));
                                            },
                                            option { value: "default", "Inter (Default)" }
                                            option { value: "system", "System UI" }
                                            option { value: "rounded", "Rounded Sans" }
                                            option { value: "mono", "Monospace" }
                                        }
                                    }
                                    div { class: "settings-field",
                                        label { "Code / Editor Font" }
                                        select {
                                            value: "{mono_font_family().serde_key()}",
                                            onchange: move |evt: Event<FormData>| {
                                                mono_font_family.set(MonoFontFamily::from_key(&evt.value()));
                                            },
                                            option { value: "default", "JetBrains Mono (Default)" }
                                            option { value: "sf_mono", "SF Mono / Menlo" }
                                            option { value: "fira_code", "Fira Code / Cascadia" }
                                            option { value: "system_mono", "System Monospace" }
                                        }
                                    }
                                    div { class: "settings-field",
                                        label { "Corner Radius" }
                                        select {
                                            value: "{corner_radius().serde_key()}",
                                            onchange: move |evt: Event<FormData>| {
                                                corner_radius.set(CornerRadius::from_key(&evt.value()));
                                            },
                                            option { value: "sharp", "Sharp" }
                                            option { value: "rounded", "Rounded (Default)" }
                                            option { value: "soft", "Soft" }
                                        }
                                    }
                                }
                            }

                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Typography & Zoom" }
                                    p { class: "hint", "Adjust zoom and font sizes. Tip: Use ⌘+ / ⌘- in workbench to zoom UI (⌘0 resets)." }
                                }
                                div { class: "settings-slider-group",
                                    div { class: "settings-slider-row",
                                        div { class: "slider-label-wrap",
                                            span { class: "slider-name", "UI Zoom" }
                                            span { class: "slider-badge", "{zoom()}%" }
                                        }
                                        input {
                                            r#type: "range",
                                            min: "{UiSettings::ZOOM_MIN_PERCENT}",
                                            max: "{UiSettings::ZOOM_MAX_PERCENT}",
                                            step: "{UiSettings::ZOOM_STEP_PERCENT}",
                                            value: "{zoom()}",
                                            oninput: move |evt| {
                                                if let Ok(v) = evt.value().parse::<u32>() {
                                                    zoom.set(UiSettings::clamp_zoom_percent(v));
                                                }
                                            },
                                        }
                                    }
                                    {font_size_slider_row("UI Font Size", ui_font)}
                                    {font_size_slider_row("Input Areas Font Size", input_font)}
                                    {font_size_slider_row("Request Body & Script Font Size", editor_font)}
                                    {font_size_slider_row("Response Body Font Size", response_font)}
                                    div { class: "settings-slider-row",
                                        div { class: "slider-label-wrap",
                                            span { class: "slider-name", "Line Height" }
                                            span { class: "slider-badge", "{line_height_pct() as f32 / 100.0:.2}" }
                                        }
                                        input {
                                            r#type: "range",
                                            min: "{UiSettings::LINE_HEIGHT_MIN_PCT}",
                                            max: "{UiSettings::LINE_HEIGHT_MAX_PCT}",
                                            step: "5",
                                            value: "{line_height_pct()}",
                                            oninput: move |evt| {
                                                if let Ok(v) = evt.value().parse::<u32>() {
                                                    line_height_pct.set(UiSettings::clamp_line_height_pct(v));
                                                }
                                            },
                                        }
                                    }
                                }
                            }

                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Dimensions & Panes" }
                                    p { class: "hint", "Customize default widths and heights for workbench panels." }
                                }
                                div { class: "settings-slider-group",
                                    div { class: "settings-slider-row",
                                        div { class: "slider-label-wrap",
                                            span { class: "slider-name", "Sidebar Width" }
                                            span { class: "slider-badge", "{sidebar_w()} px" }
                                        }
                                        input {
                                            r#type: "range",
                                            min: "{UiSettings::SIDEBAR_MIN_PX}",
                                            max: "{UiSettings::SIDEBAR_MAX_PX}",
                                            value: "{sidebar_w()}",
                                            oninput: move |evt| {
                                                if let Ok(v) = evt.value().parse::<u32>() {
                                                    sidebar_w.set(UiSettings::clamp_sidebar_width(v));
                                                }
                                            },
                                        }
                                    }
                                    div { class: "settings-slider-row",
                                        div { class: "slider-label-wrap",
                                            span { class: "slider-name", "Request Pane Height" }
                                            span {
                                                class: "slider-badge",
                                                if request_h() == 0 {
                                                    "Auto (60%)"
                                                } else {
                                                    "{request_h()} px"
                                                }
                                            }
                                        }
                                        input {
                                            r#type: "range",
                                            min: "{UiSettings::REQUEST_PANE_MIN_PX}",
                                            max: "{UiSettings::REQUEST_PANE_MAX_PX}",
                                            value: "{request_h()}",
                                            oninput: move |evt| {
                                                if let Ok(v) = evt.value().parse::<u32>() {
                                                    request_h.set(UiSettings::clamp_request_pane_height(v));
                                                }
                                            },
                                        }
                                    }
                                    div { class: "settings-slider-row",
                                        div { class: "slider-label-wrap",
                                            span { class: "slider-name", "Console Height" }
                                            span { class: "slider-badge", "{console_h()} px" }
                                        }
                                        input {
                                            r#type: "range",
                                            min: "{UiSettings::CONSOLE_MIN_PX}",
                                            max: "{UiSettings::CONSOLE_MAX_PX}",
                                            value: "{console_h()}",
                                            oninput: move |evt| {
                                                if let Ok(v) = evt.value().parse::<u32>() {
                                                    console_h.set(UiSettings::clamp_console_height(v));
                                                }
                                            },
                                        }
                                    }
                                    div { class: "settings-slider-row",
                                        div { class: "slider-label-wrap",
                                            span { class: "slider-name", "Toolbar Height" }
                                            span { class: "slider-badge", "{toolbar_h()} px" }
                                        }
                                        input {
                                            r#type: "range",
                                            min: "{UiSettings::TOOLBAR_MIN_PX}",
                                            max: "{UiSettings::TOOLBAR_MAX_PX}",
                                            value: "{toolbar_h()}",
                                            oninput: move |evt| {
                                                if let Ok(v) = evt.value().parse::<u32>() {
                                                    toolbar_h.set(UiSettings::clamp_toolbar_height(v));
                                                }
                                            },
                                        }
                                    }
                                    div { class: "settings-slider-row",
                                        div { class: "slider-label-wrap",
                                            span { class: "slider-name", "Splash Hold Duration" }
                                            span { class: "slider-badge", "{splash_ms()} ms" }
                                        }
                                        input {
                                            r#type: "range",
                                            min: "{UiSettings::SPLASH_MIN_MS}",
                                            max: "{UiSettings::SPLASH_MAX_MS}",
                                            step: "20",
                                            value: "{splash_ms()}",
                                            oninput: move |evt| {
                                                if let Ok(v) = evt.value().parse::<u32>() {
                                                    splash_ms.set(UiSettings::clamp_splash_min_ms(v));
                                                }
                                            },
                                        }
                                    }
                                }
                            }

                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Editor & Layout Behavior" }
                                    p { class: "hint", "Editor wrapping, indentation, padding density, and defaults." }
                                }
                                div { class: "settings-grid-2",
                                    div { class: "settings-field",
                                        label { "Padding Density" }
                                        SelectMenu {
                                            value: density_str.to_string(),
                                            aria_label: "Density".to_string(),
                                            on_change: move |v: String| {
                                                density.set(match v.as_str() {
                                                    "compact" => UiDensity::Compact,
                                                    _ => UiDensity::Comfortable,
                                                });
                                            },
                                            options: vec![
                                                SelectOption::new("comfortable", "Comfortable (Standard)"),
                                                SelectOption::new("compact", "Compact (Dense)"),
                                            ],
                                        }
                                    }
                                    div { class: "settings-field",
                                        label { "Editor Tab Size" }
                                        SelectMenu {
                                            value: tab_size_str.to_string(),
                                            aria_label: "Tab size".to_string(),
                                            on_change: move |v: String| {
                                                tab_size.set(UiSettings::clamp_tab_size(v.parse().unwrap_or(2)));
                                            },
                                            options: vec![
                                                SelectOption::new("2", "2 Spaces"),
                                                SelectOption::new("4", "4 Spaces"),
                                            ],
                                        }
                                    }
                                    div { class: "settings-field",
                                        label { "Default Response Tab" }
                                        SelectMenu {
                                            value: resp_tab_str.to_string(),
                                            aria_label: "Default response tab".to_string(),
                                            on_change: move |v: String| {
                                                default_resp_tab.set(match v.as_str() {
                                                    "raw" => DefaultResponseTab::Raw,
                                                    "headers" => DefaultResponseTab::Headers,
                                                    _ => DefaultResponseTab::Pretty,
                                                });
                                            },
                                            options: vec![
                                                SelectOption::new("pretty", "Pretty (Formatted)"),
                                                SelectOption::new("raw", "Raw Text"),
                                                SelectOption::new("headers", "Response Headers"),
                                            ],
                                        }
                                    }
                                    /* Workbench Split Layout disabled for now
                                    div { class: "settings-field",
                                        label { "Workbench Split Layout" }
                                        SelectMenu {
                                            value: match workbench_layout() {
                                                WorkbenchLayout::Column => "column",
                                                WorkbenchLayout::Row => "row",
                                            }
                                            .to_string(),
                                            aria_label: "Layout".to_string(),
                                            on_change: move |v: String| {
                                                workbench_layout.set(match v.as_str() {
                                                    "row" => WorkbenchLayout::Row,
                                                    _ => WorkbenchLayout::Column,
                                                });
                                            },
                                            options: vec![
                                                SelectOption::new("column", "Stacked (Top / Bottom)"),
                                                SelectOption::new("row", "Side-by-Side (Left / Right)"),
                                            ],
                                        }
                                    }
                                    */
                                }

                                div { class: "settings-toggles-list",
                                    label { class: "settings-toggle-row",
                                        input {
                                            r#type: "checkbox",
                                            checked: wrap_editor(),
                                            onchange: move |evt| wrap_editor.set(evt.checked()),
                                        }
                                        div { class: "toggle-meta",
                                            span { class: "toggle-label", "Soft-wrap editor text" }
                                            span { class: "toggle-desc", "Wrap long lines in body, script editors, and preview" }
                                        }
                                    }
                                    label { class: "settings-toggle-row",
                                        input {
                                            r#type: "checkbox",
                                            checked: reduce_motion(),
                                            onchange: move |evt| reduce_motion.set(evt.checked()),
                                        }
                                        div { class: "toggle-meta",
                                            span { class: "toggle-label", "Reduce UI motion" }
                                            span { class: "toggle-desc", "Disable subtle transition animations and slide effects" }
                                        }
                                    }
                                    label { class: "settings-toggle-row",
                                        input {
                                            r#type: "checkbox",
                                            checked: show_status(),
                                            onchange: move |evt| show_status.set(evt.checked()),
                                        }
                                        div { class: "toggle-meta",
                                            span { class: "toggle-label", "Show bottom status bar" }
                                            span { class: "toggle-desc", "Display active mock ports, background sync state, and messages" }
                                        }
                                    }
                                    label { class: "settings-toggle-row",
                                        input {
                                            r#type: "checkbox",
                                            checked: telemetry_enabled(),
                                            onchange: move |evt| telemetry_enabled.set(evt.checked()),
                                        }
                                        div { class: "toggle-meta",
                                            span { class: "toggle-label", "Send anonymous daily usage stats" }
                                            span { class: "toggle-desc", "Opt-in 1x/day random ID, app version, OS, and CPU arch (no GeoIP, requests, or PII)" }
                                        }
                                    }
                                }

                                div { class: "settings-card-foot",
                                    button {
                                        r#type: "button",
                                        class: "btn btn-ghost",
                                        onclick: move |_| {
                                            let d = UiSettings::default();
                                            zoom.set(d.zoom_percent);
                                            ui_font.set(d.ui_font_size_px);
                                            input_font.set(d.input_font_size_px);
                                            editor_font.set(d.editor_font_size_px);
                                            response_font.set(d.response_font_size_px);
                                            sidebar_w.set(d.sidebar_width_px);
                                            request_h.set(d.request_pane_height_px);
                                            console_h.set(d.console_height_px);
                                            density.set(d.density);
                                            wrap_editor.set(d.wrap_editor_text);
                                            tab_size.set(d.tab_size);
                                            theme.set(d.theme);
                                            accent.set(d.accent_intensity);
                                            accent_color.set(d.accent_color);
                                            ui_font_family.set(d.ui_font_family);
                                            mono_font_family.set(d.mono_font_family);
                                            corner_radius.set(d.corner_radius);
                                            line_height_pct.set(d.editor_line_height_pct);
                                            reduce_motion.set(d.reduce_motion);
                                            show_status.set(d.show_status_bar);
                                            default_resp_tab.set(d.default_response_tab);
                                            workbench_layout.set(d.layout);
                                            splash_ms.set(d.splash_min_ms);
                                            toolbar_h.set(d.toolbar_height_px);
                                        },
                                        "Reset appearance to defaults"
                                    }
                                }
                            }
                        },

                        SettingsTab::Network => rsx! {
                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "HTTP Proxy" }
                                    p { class: "hint", "Route outbound HTTP/HTTPS requests through an HTTP proxy or environment variables." }
                                }
                                div { class: "settings-field",
                                    label { "Proxy Mode" }
                                    SelectMenu {
                                        value: mode_str.to_string(),
                                        aria_label: "Proxy mode".to_string(),
                                        on_change: move |v: String| {
                                            proxy_mode.set(match v.as_str() {
                                                "none" => ProxyMode::None,
                                                "custom" => ProxyMode::Custom,
                                                _ => ProxyMode::Env,
                                            });
                                        },
                                        options: vec![
                                            SelectOption::new("env", "System Environment (HTTP_PROXY / HTTPS_PROXY / ALL_PROXY)"),
                                            SelectOption::new("none", "Direct Connection (No Proxy)"),
                                            SelectOption::new("custom", "Custom Host & Port"),
                                        ],
                                    }
                                }
                                if proxy_mode() == ProxyMode::Custom {
                                    div { class: "settings-field",
                                        label { "Custom Proxy Address" }
                                        input {
                                            r#type: "text",
                                            placeholder: "127.0.0.1:8080 or http://proxy.corp.internal:3128",
                                            value: "{host_port}",
                                            oninput: move |evt| host_port.set(evt.value()),
                                        }
                                        p { class: "hint", "Supports host:port or full url with optional basic authentication credentials." }
                                    }
                                }
                            }
                        },

                        SettingsTab::Certificates => rsx! {
                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Client Certificates (mTLS)" }
                                    p { class: "hint", "Authenticate to corporate or protected endpoints using client-side certificates." }
                                }
                                label { class: "settings-toggle-row",
                                    input {
                                        r#type: "checkbox",
                                        checked: cert_enabled(),
                                        onchange: move |evt| cert_enabled.set(evt.checked()),
                                    }
                                    div { class: "toggle-meta",
                                        span { class: "toggle-label", "Enable client certificate authentication" }
                                        span { class: "toggle-desc", "Attach PEM identity certificate and private key to requests" }
                                    }
                                }
                                div { class: "settings-field",
                                    label { "PEM Certificate File Path" }
                                    input {
                                        r#type: "text",
                                        placeholder: "{data_root_show}/certs/client.pem",
                                        value: "{cert_path}",
                                        oninput: move |evt| cert_path.set(evt.value()),
                                    }
                                }
                                div { class: "settings-field",
                                    label { "Certificate Passphrase" }
                                    input {
                                        r#type: "password",
                                        placeholder: "Passphrase (optional for unencrypted PEM)",
                                        value: "{cert_pass}",
                                        oninput: move |evt| cert_pass.set(evt.value()),
                                    }
                                }
                                div { class: "settings-callout",
                                    span { class: "callout-icon", super::icons::ActionIcon { name: "lightbulb", size: 16 } }
                                    p { class: "hint",
                                        "PEM cert + key bundled in a single file is automatically wired when enabled. For encrypted secrets and tokens, use the local Vault ({data_root_show}/vault.json) via {{{{vault:key}}}}."
                                    }
                                }
                            }
                        },

                        SettingsTab::Workspace => rsx! {
                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Workspace storage" }
                                    p { class: "hint", "Switch Blitz data directory (collections, envs, vault). Use project-local `.blitz` for git repos." }
                                }
                                div { class: "settings-field",
                                    label { "Active data directory" }
                                    input {
                                        r#type: "text",
                                        placeholder: "{data_root_show}",
                                        value: "{storage_root}",
                                        oninput: move |evt| storage_root.set(evt.value()),
                                    }
                                }
                                div { class: "settings-field",
                                    label { "Bookmarked workspaces" }
                                    {
                                        let roots = storage_roots();
                                        rsx! {
                                            if !roots.is_empty() {
                                                div { class: "settings-workspace-list",
                                                    for (ri, path) in roots.iter().enumerate() {
                                                        {
                                                            let path = path.clone();
                                                            let path_rm = path.clone();
                                                            rsx! {
                                                                div { key: "{ri}-{path}", class: "settings-workspace-row",
                                                                    button {
                                                                        r#type: "button",
                                                                        class: "btn btn-ghost btn-sm settings-workspace-pick",
                                                                        onclick: move |_| storage_root.set(path.clone()),
                                                                        "{path}"
                                                                    }
                                                                    button {
                                                                        r#type: "button",
                                                                        class: "btn btn-ghost btn-sm",
                                                                        title: "Remove bookmark",
                                                                        onclick: move |_| {
                                                                            let mut list = storage_roots();
                                                                            list.retain(|p| p != &path_rm);
                                                                            storage_roots.set(list);
                                                                        },
                                                                        super::icons::ActionIcon { name: "close", size: 13 }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "settings-inline-row",
                                        input {
                                            r#type: "text",
                                            placeholder: "Add path…",
                                            value: "{bookmark_draft}",
                                            oninput: move |evt| bookmark_draft.set(evt.value()),
                                        }
                                        button {
                                            r#type: "button",
                                            class: "btn btn-secondary btn-sm",
                                            onclick: move |_| {
                                                let p = bookmark_draft().trim().to_string();
                                                if p.is_empty() { return; }
                                                let mut list = storage_roots();
                                                if !list.iter().any(|x| x == &p) {
                                                    list.push(p);
                                                    storage_roots.set(list);
                                                }
                                                bookmark_draft.set(String::new());
                                            },
                                            "Bookmark"
                                        }
                                        button {
                                            r#type: "button",
                                            class: "btn btn-secondary btn-sm",
                                            onclick: move |_| {
                                                let root = data_root();
                                                if !root.is_empty() {
                                                    storage_root.set(root);
                                                }
                                            },
                                            "Use current"
                                        }
                                    }
                                }
                            }
                        },

                        SettingsTab::CloudSync => rsx! {
                            div { class: "cloud-sync-hero",
                                div { class: "cloud-sync-hero-main",
                                    div { class: "cloud-sync-hero-icon",
                                        super::icons::ActionIcon { name: "cloud", size: 22 }
                                    }
                                    div { class: "cloud-sync-hero-copy",
                                        div { class: "cloud-sync-hero-title-row",
                                            h4 { "Git Cloud Sync" }
                                            span {
                                                class: if cloud_enabled() { "cloud-status-pill on" } else { "cloud-status-pill" },
                                                if cloud_enabled() { "Sync Enabled" } else { "Paused" }
                                            }
                                            if !cloud_last_branch.is_empty() {
                                                span { class: "cloud-branch-chip",
                                                    super::icons::ActionIcon { name: "branch", size: 13 }
                                                    span { "{cloud_last_branch}" }
                                                }
                                            }
                                        }
                                        p { class: "hint",
                                            if !cloud_last_status.is_empty() {
                                                "Last status: {cloud_last_status}"
                                            } else {
                                                "Share collections and environment schemas with your team via Git."
                                            }
                                        }
                                    }
                                }
                                label { class: "cloud-switch",
                                    input {
                                        r#type: "checkbox",
                                        checked: cloud_enabled(),
                                        onchange: move |evt| cloud_enabled.set(evt.checked()),
                                    }
                                    span { class: "cloud-switch-label",
                                        if cloud_enabled() { "Enabled" } else { "Enable" }
                                    }
                                }
                            }

                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Repository & Local Clone" }
                                    p { class: "hint", "Point Blitz to your team Git repository and local working folder." }
                                }
                                div { class: "settings-field",
                                    label { r#for: "cloud-remote-url",
                                        "Remote Git Repository URL"
                                        if cloud_enabled() {
                                            span { class: "field-required", aria_hidden: "true", " *" }
                                        }
                                    }
                                    div { class: "settings-inline-row",
                                        input {
                                            id: "cloud-remote-url",
                                            r#type: "text",
                                            class: if remote_error { "field-invalid" } else { "" },
                                            aria_required: "{cloud_enabled()}",
                                            aria_invalid: "{remote_error}",
                                            placeholder: "https://github.com/your-org/your-repo.git",
                                            value: "{cloud_remote}",
                                            oninput: move |evt| cloud_remote.set(evt.value()),
                                        }
                                    }
                                    if remote_error {
                                        p { class: "field-error", "Enter your team's repository URL, or turn off Git Cloud Sync." }
                                    }
                                    p { class: "hint", "HTTPS or SSH Git URL for your shared Blitz workspace. Current workspace is automatically backed up to backups/ before switching, and failed switches never clear local data." }
                                    {
                                        let recents = cloud_recent_repos();
                                        let filter_q = cloud_repo_filter().trim().to_ascii_lowercase();
                                        let filtered_recents: Vec<_> = recents
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, e)| {
                                                filter_q.is_empty()
                                                    || e.short_name().to_ascii_lowercase().contains(&filter_q)
                                                    || e.display_target().to_ascii_lowercase().contains(&filter_q)
                                                    || e.last_branch.to_ascii_lowercase().contains(&filter_q)
                                            })
                                            .collect();
                                        let cur_rem = cloud_remote();
                                        let cur_cl = cloud_clone();
                                        let live_rem = s_now.cloud_sync.remote_url.clone();
                                        let live_cl = s_now.cloud_sync.clone_path.clone();
                                        let in_local_mode = live_rem.is_empty() && live_cl.is_empty();
                                        rsx! {
                                            if !recents.is_empty() || !in_local_mode {
                                                div { class: "cloud-recent-section",
                                                    div {
                                                        style: "display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-top: 10px; margin-bottom: 6px;",
                                                        div { class: "cloud-preset-label", style: "margin: 0;", "Local & Recent Git Repositories" }
                                                        if recents.len() >= 3 {
                                                            input {
                                                                r#type: "text",
                                                                placeholder: "Filter repos…",
                                                                value: "{cloud_repo_filter}",
                                                                style: "max-width: 190px; padding: 3px 8px; font-size: 12px;",
                                                                oninput: move |evt| cloud_repo_filter.set(evt.value()),
                                                            }
                                                        }
                                                    }
                                                    div { class: "repo-switcher-list",
                                                        div {
                                                            class: if in_local_mode { "repo-switcher-row is-active" } else { "repo-switcher-row" },
                                                            div { class: "repo-switcher-main",
                                                                span { class: "repo-switcher-icon",
                                                                    super::icons::ActionIcon { name: "folder", size: 15 }
                                                                }
                                                                div { class: "repo-switcher-copy",
                                                                    div { class: "repo-switcher-title",
                                                                        span { "Local Workspace" }
                                                                        if in_local_mode {
                                                                            span { class: "cloud-status-pill on", style: "padding: 1px 7px; font-size: 10px;", "Active" }
                                                                        }
                                                                    }
                                                                    div { class: "repo-switcher-meta", "Stored only on this machine (no Git sync)" }
                                                                }
                                                            }
                                                            div { class: "repo-switcher-actions",
                                                                if !in_local_mode {
                                                                    button {
                                                                        r#type: "button",
                                                                        class: "btn btn-secondary btn-sm",
                                                                        title: "Disconnect Git sync and switch to a local-only workspace (current workspace is backed up first)",
                                                                        onclick: move |_| {
                                                                            cloud_enabled.set(false);
                                                                            cloud_remote.set(String::new());
                                                                            cloud_clone.set(String::new());
                                                                            let cur = settings();
                                                                            let mut cs = cur.cloud_sync.clone();
                                                                            cs.enabled = false;
                                                                            cs.remote_url.clear();
                                                                            cs.clone_path.clear();
                                                                            cs.recent_repos = cloud_recent_repos();
                                                                            on_event.call(SettingsEvent::Save(AppSettings {
                                                                                proxy: cur.proxy,
                                                                                client_cert: cur.client_cert,
                                                                                ui: cur.ui,
                                                                                cloud_sync: cs,
                                                                                storage_root: cur.storage_root,
                                                                                storage_roots: cur.storage_roots,
                                                                                last_seen_version: cur.last_seen_version,
                                                                                last_seen_mcp_tools: cur.last_seen_mcp_tools,
                                                                                telemetry_enabled: telemetry_enabled(),
                                                                            }));
                                                                        },
                                                                        "Use Local"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        for (ri, entry) in filtered_recents.iter().copied() {
                                                            {
                                                                let short = entry.short_name();
                                                                let target = entry.display_target();
                                                                let branch = entry.last_branch.clone();
                                                                let is_selected = entry.matches(&cur_rem, &cur_cl);
                                                                let is_live = entry.matches(&live_rem, &live_cl);
                                                                let rem_pick = entry.remote_url.clone();
                                                                let cl_pick = entry.clone_path.clone();
                                                                let rem_sw = entry.remote_url.clone();
                                                                let cl_sw = entry.clone_path.clone();
                                                                let rem_rm = entry.remote_url.clone();
                                                                let cl_rm = entry.clone_path.clone();
                                                                rsx! {
                                                                    div {
                                                                        key: "recent-git-{ri}-{target}",
                                                                        class: if is_selected || is_live { "repo-switcher-row is-active" } else { "repo-switcher-row" },
                                                                        button {
                                                                            r#type: "button",
                                                                            class: "repo-switcher-main",
                                                                            title: "Select {target}",
                                                                            onclick: move |_| {
                                                                                cloud_remote.set(rem_pick.clone());
                                                                                cloud_clone.set(cl_pick.clone());
                                                                                cloud_enabled.set(true);
                                                                            },
                                                                            span { class: "repo-switcher-icon",
                                                                                super::icons::ActionIcon { name: "branch", size: 15 }
                                                                            }
                                                                            div { class: "repo-switcher-copy",
                                                                                div { class: "repo-switcher-title",
                                                                                    span { "{short}" }
                                                                                    if !branch.is_empty() {
                                                                                        span { class: "cloud-branch-chip", style: "padding: 1px 7px; font-size: 10px;", "{branch}" }
                                                                                    }
                                                                                    if is_live {
                                                                                        span { class: "cloud-status-pill on", style: "padding: 1px 7px; font-size: 10px;", "Active" }
                                                                                    }
                                                                                }
                                                                                div { class: "repo-switcher-meta", "{target}" }
                                                                            }
                                                                        }
                                                                        div { class: "repo-switcher-actions",
                                                                        if !is_live {
                                                                            button {
                                                                                r#type: "button",
                                                                                class: "btn btn-secondary btn-sm",
                                                                                title: "Switch immediately to this Git repository and load only its files",
                                                                                onclick: move |_| {
                                                                                    cloud_remote.set(rem_sw.clone());
                                                                                    cloud_clone.set(cl_sw.clone());
                                                                                    cloud_enabled.set(true);
                                                                                    let cur = settings();
                                                                                    let mut cs = CloudSyncSettings {
                                                                                        enabled: true,
                                                                                        remote_url: rem_sw.trim().to_string(),
                                                                                        clone_path: cl_sw.trim().to_string(),
                                                                                        commit_message: cloud_commit_msg().trim().to_string(),
                                                                                        last_status: String::new(),
                                                                                        last_branch: String::new(),
                                                                                        recent_repos: cloud_recent_repos(),
                                                                                    };
                                                                                    cs.record_recent_repo();
                                                                                    on_event.call(SettingsEvent::Save(AppSettings {
                                                                                        proxy: ProxySettings {
                                                                                            mode: proxy_mode(),
                                                                                            host_port: host_port(),
                                                                                        },
                                                                                        client_cert: ClientCertSettings {
                                                                                            cert_path: cert_path(),
                                                                                            passphrase: cert_pass(),
                                                                                            enabled: cert_enabled(),
                                                                                        },
                                                                                        ui: UiSettings {
                                                                                            ui_font_size_px: ui_font(),
                                                                                            input_font_size_px: input_font(),
                                                                                            editor_font_size_px: editor_font(),
                                                                                            response_font_size_px: response_font(),
                                                                                            sidebar_width_px: sidebar_w(),
                                                                                            request_pane_height_px: request_h(),
                                                                                            request_split_pct: settings().ui.request_split_pct,
                                                                                            console_height_px: console_h(),
                                                                                            density: density(),
                                                                                            wrap_editor_text: wrap_editor(),
                                                                                            tab_size: tab_size(),
                                                                                            theme: theme(),
                                                                                            custom_themes: custom_themes(),
                                                                                            active_custom_theme_id: active_custom_id(),
                                                                                            accent_intensity: accent(),
                                                                                            reduce_motion: reduce_motion(),
                                                                                            show_status_bar: show_status(),
                                                                                            default_response_tab: default_resp_tab(),
                                                                                            layout: workbench_layout(),
                                                                                            layout_default_migrated: true,
                                                                                            splash_min_ms: splash_ms(),
                                                                                            zoom_percent: zoom(),
                                                                                            history_collapsed: cur.ui.history_collapsed,
                                                                                            toolbar_height_px: toolbar_h(),
                                                                                            console_log_error_payloads: cur.ui.console_log_error_payloads,
                                                                                            method_colors: method_colors(),
                                                                                            accent_color: accent_color(),
                                                                                            ui_font_family: ui_font_family(),
                                                                                            mono_font_family: mono_font_family(),
                                                                                            corner_radius: corner_radius(),
                                                                                            editor_line_height_pct: line_height_pct(),
                                                                                        }
                                                                                        .clamped(),
                                                                                        cloud_sync: cs,
                                                                                        storage_root: {
                                                                                            let r = storage_root().trim().to_string();
                                                                                            if r.is_empty() { data_root() } else { r }
                                                                                        },
                                                                                        storage_roots: storage_roots(),
                                                                                        last_seen_version: cur.last_seen_version,
                                                                                        last_seen_mcp_tools: cur.last_seen_mcp_tools,
                                                                                        telemetry_enabled: telemetry_enabled(),
                                                                                    }));
                                                                                },
                                                                                "Switch"
                                                                            }
                                                                        }
                                                                        button {
                                                                            r#type: "button",
                                                                            class: "btn btn-ghost btn-sm",
                                                                            title: "Remove from recent Git repositories",
                                                                            onclick: move |_| {
                                                                                let mut list = cloud_recent_repos();
                                                                                list.retain(|e| !e.matches(&rem_rm, &cl_rm));
                                                                                cloud_recent_repos.set(list);
                                                                            },
                                                                            super::icons::ActionIcon { name: "close", size: 13 }
                                                                        }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                div { class: "settings-field",
                                    label { "Local Clone Directory" }
                                    div { class: "settings-inline-row",
                                        input {
                                            r#type: "text",
                                            placeholder: "{default_clone_hint}",
                                            value: "{cloud_clone}",
                                            oninput: move |evt| cloud_clone.set(evt.value()),
                                        }
                                        button {
                                            r#type: "button",
                                            class: "btn btn-secondary btn-sm",
                                            title: "Pick folder",
                                            onclick: move |_| {
                                                if let Some(dir) = rfd::FileDialog::new()
                                                    .set_title("Choose Git Cloud Sync clone directory")
                                                    .pick_folder()
                                                {
                                                    cloud_clone.set(dir.display().to_string());
                                                }
                                            },
                                            "Browse…"
                                        }
                                        if !cloud_clone().trim().is_empty() {
                                            button {
                                                r#type: "button",
                                                class: "btn btn-ghost btn-sm",
                                                title: "Reset to default app directory",
                                                onclick: move |_| cloud_clone.set(String::new()),
                                                "Reset"
                                            }
                                        }
                                    }
                                    p { class: "hint", "Leave blank to use default directory ({default_clone_hint})." }
                                }
                            }

                            div { class: "settings-card",
                                div { class: "settings-card-head",
                                    h4 { "Commit & Workflow" }
                                    p { class: "hint", "Customize commit messages or use smart automatic summaries." }
                                }
                                div { class: "settings-field",
                                    label { "Commit Message Override" }
                                    input {
                                        r#type: "text",
                                        placeholder: "Auto-generated from changed files (recommended)",
                                        value: "{cloud_commit_msg}",
                                        oninput: move |evt| cloud_commit_msg.set(evt.value()),
                                    }
                                    div { class: "cloud-preset-row",
                                        span { class: "cloud-preset-label", "Quick presets:" }
                                        button {
                                            r#type: "button",
                                            class: if cloud_commit_msg().trim().is_empty() { "cloud-preset-chip active" } else { "cloud-preset-chip" },
                                            onclick: move |_| cloud_commit_msg.set(String::new()),
                                            "Auto"
                                        }
                                        button {
                                            r#type: "button",
                                            class: if cloud_commit_msg().trim() == "sync: update collections" { "cloud-preset-chip active" } else { "cloud-preset-chip" },
                                            onclick: move |_| cloud_commit_msg.set("sync: update collections".to_string()),
                                            "sync: update collections"
                                        }
                                        button {
                                            r#type: "button",
                                            class: if cloud_commit_msg().trim() == "chore: update environments" { "cloud-preset-chip active" } else { "cloud-preset-chip" },
                                            onclick: move |_| cloud_commit_msg.set("chore: update environments".to_string()),
                                            "chore: update environments"
                                        }
                                    }
                                }
                                div { class: "cloud-steps-grid",
                                    div { class: "cloud-step-item",
                                        span { class: "cloud-step-num", "1" }
                                        div {
                                            div { class: "cloud-step-title", "Save Commits" }
                                            div { class: "cloud-step-desc", "Saving requests or envs snapshots clean JSON locally." }
                                        }
                                    }
                                    div { class: "cloud-step-item",
                                        span { class: "cloud-step-num", "2" }
                                        div {
                                            div { class: "cloud-step-title", "Cloud Sync" }
                                            div { class: "cloud-step-desc", "Pulls team changes, rebases, and pushes to branch." }
                                        }
                                    }
                                    div { class: "cloud-step-item",
                                        span { class: "cloud-step-num", "3" }
                                        div {
                                            div { class: "cloud-step-title", "Secrets Stay Local" }
                                            div { class: "cloud-step-desc", "Vault keys and secret env values are never pushed." }
                                        }
                                    }
                                }
                            }
                        },
                    }
                }
            }

            div { class: "settings-page-actions",
                if remote_error {
                    span { class: "field-error", role: "alert", "Not saved: Remote Git Repository URL is required while Git Cloud Sync is on." }
                } else {
                    span { class: "settings-actions-hint", "Changes take effect when you click Save Changes." }
                }
                div { class: "settings-actions-btns",
                    button {
                        r#type: "button",
                        class: "btn btn-ghost",
                        onclick: move |_| on_event.call(SettingsEvent::Close),
                        "Cancel"
                    }
                    button {
                    r#type: "button",
                    class: "btn btn-send",
                    onclick: move |_| {
                        let cur = settings();
                        let remote = cloud_remote().trim().to_string();
                        // Settings saved incomplete by older versions must not block unrelated tabs.
                        let cloud_edited = cloud_enabled() != cur.cloud_sync.enabled
                            || remote != cur.cloud_sync.remote_url
                            || cloud_clone().trim() != cur.cloud_sync.clone_path;
                        if remote_missing() && (cloud_edited || active_tab() == SettingsTab::CloudSync) {
                            save_blocked.set(true);
                            active_tab.set(SettingsTab::CloudSync);
                            return;
                        }
                        save_blocked.set(false);
                        on_event.call(SettingsEvent::Save(AppSettings {
                            proxy: ProxySettings {
                                mode: proxy_mode(),
                                host_port: host_port(),
                            },
                            client_cert: ClientCertSettings {
                                cert_path: cert_path(),
                                passphrase: cert_pass(),
                                enabled: cert_enabled(),
                            },
                            ui: UiSettings {
                                ui_font_size_px: ui_font(),
                                input_font_size_px: input_font(),
                                editor_font_size_px: editor_font(),
                                response_font_size_px: response_font(),
                                sidebar_width_px: sidebar_w(),
                                request_pane_height_px: request_h(),
                                request_split_pct: cur.ui.request_split_pct,
                                console_height_px: console_h(),
                                density: density(),
                                wrap_editor_text: wrap_editor(),
                                tab_size: tab_size(),
                                theme: theme(),
                                custom_themes: custom_themes(),
                                active_custom_theme_id: active_custom_id(),
                                accent_intensity: accent(),
                                reduce_motion: reduce_motion(),
                                show_status_bar: show_status(),
                                default_response_tab: default_resp_tab(),
                                layout: workbench_layout(),
                                layout_default_migrated: true,
                                splash_min_ms: splash_ms(),
                                zoom_percent: zoom(),
                                history_collapsed: cur.ui.history_collapsed,
                                toolbar_height_px: toolbar_h(),
                                console_log_error_payloads: cur.ui.console_log_error_payloads,
                                method_colors: method_colors(),
                                accent_color: accent_color(),
                                ui_font_family: ui_font_family(),
                                mono_font_family: mono_font_family(),
                                corner_radius: corner_radius(),
                                editor_line_height_pct: line_height_pct(),
                            }
                            .clamped(),
                            cloud_sync: {
                                let mut cs = CloudSyncSettings {
                                    enabled: cloud_enabled(),
                                    remote_url: remote,
                                    clone_path: cloud_clone().trim().to_string(),
                                    commit_message: cloud_commit_msg().trim().to_string(),
                                    last_status: cur.cloud_sync.last_status,
                                    last_branch: cur.cloud_sync.last_branch,
                                    recent_repos: cloud_recent_repos(),
                                };
                                cs.record_recent_repo();
                                cs
                            },
                            storage_root: {
                                let r = storage_root().trim().to_string();
                                if r.is_empty() { data_root() } else { r }
                            },
                            storage_roots: storage_roots(),
                            last_seen_version: cur.last_seen_version,
                            last_seen_mcp_tools: cur.last_seen_mcp_tools,
                            telemetry_enabled: telemetry_enabled(),
                        }));
                    },
                    "Save Changes"
                }
                }
            }
        }
    }
}

fn font_size_slider_row(label: &str, mut value: Signal<u32>) -> Element {
    rsx! {
        div { class: "settings-slider-row",
            div { class: "slider-label-wrap",
                span { class: "slider-name", "{label}" }
                span { class: "slider-badge", "{value()} px" }
            }
            input {
                r#type: "range",
                min: "{UiSettings::FONT_MIN_PX}",
                max: "{UiSettings::FONT_MAX_PX}",
                value: "{value()}",
                oninput: move |evt| {
                    if let Ok(v) = evt.value().parse::<u32>() {
                        value.set(UiSettings::clamp_font_size(v));
                    }
                },
            }
        }
    }
}
