use dioxus::prelude::*;

use crate::core::{parse_vscode_theme_file, CustomTheme, ThemeSelection, UiTheme};
use super::icons::ActionIcon;
use super::DismissBackdrop;

/// Open native file picker for VS Code `.json` / `.jsonc` theme files and parse them.
/// Returns `None` if user cancelled the dialog.
pub fn pick_vscode_theme_files() -> Option<(Vec<CustomTheme>, Vec<String>)> {
    let paths = rfd::FileDialog::new()
        .set_title("Import VS Code Theme")
        .add_filter("VS Code Theme", &["json", "jsonc"])
        .pick_files()?;

    let mut imported = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        match parse_vscode_theme_file(&path) {
            Ok(theme) => imported.push(theme),
            Err(err) => {
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file");
                errors.push(format!("{fname}: {err}"));
            }
        }
    }
    Some((imported, errors))
}

/// Compact theme icon button with popup picker (built-in + imported VS Code themes) for top bar.
#[allow(dead_code)]
#[component]
pub fn ThemeSelector(
    theme: UiTheme,
    #[props(default)] custom_themes: Vec<CustomTheme>,
    #[props(default)] active_custom_theme_id: Option<String>,
    on_change: EventHandler<ThemeSelection>,
    #[props(default)] on_import_vscode: EventHandler<()>,
    #[props(default)] on_delete_custom: EventHandler<String>,
) -> Element {
    let mut menu_open = use_signal(|| false);

    let active_custom = active_custom_theme_id
        .as_deref()
        .and_then(|id| custom_themes.iter().find(|t| t.id == id));
    let active_title = active_custom
        .map(|c| format!("Theme: {}", c.name))
        .unwrap_or_else(|| format!("Theme: {}", theme.label()));

    rsx! {
        div { class: "theme-selector-wrap",
            if menu_open() {
                DismissBackdrop {
                    z_index: 900,
                    on_dismiss: move |_| menu_open.set(false),
                }
            }
            button {
                class: if menu_open() { "top-icon top-icon-only top-icon-on" } else { "top-icon top-icon-only" },
                title: "{active_title}",
                aria_label: "Theme",
                onclick: move |_| menu_open.set(!menu_open()),
                ActionIcon { name: "theme", size: 17 }
            }
            if menu_open() {
                div { class: "theme-menu",
                    div { class: "theme-menu-actions",
                        button {
                            class: "theme-menu-import-btn",
                            title: "Import VS Code color theme (.json / .jsonc)",
                            onclick: move |_| {
                                menu_open.set(false);
                                on_import_vscode.call(());
                            },
                            ActionIcon { name: "import", size: 14 }
                            span { "Import VS Code Theme…" }
                        }
                    }

                    if !custom_themes.is_empty() {
                        div {
                            class: "theme-menu-section",
                            div { class: "theme-menu-header", "Imported VS Code Themes" }
                            for ct in custom_themes.iter() {
                                {
                                    let ct_id = ct.id.clone();
                                    let ct_id_sel = ct_id.clone();
                                    let ct_id_del = ct_id.clone();
                                    let ct_name = ct.name.clone();
                                    let ct_dot = ct.dot_color.clone();
                                    let ct_desc = if ct.is_light {
                                        "VS Code · Light"
                                    } else {
                                        "VS Code · Dark"
                                    };
                                    let is_active = active_custom_theme_id.as_deref() == Some(ct_id.as_str());
                                    let row_class = if is_active {
                                        "theme-menu-row theme-menu-row-active"
                                    } else {
                                        "theme-menu-row"
                                    };
                                    rsx! {
                                        div {
                                            key: "custom-theme-{ct_id}",
                                            class: "theme-menu-row-wrap",
                                            button {
                                                class: "{row_class}",
                                                onclick: move |_| {
                                                    menu_open.set(false);
                                                    on_change.call(ThemeSelection::Custom(ct_id_sel.clone()));
                                                },
                                                span {
                                                    class: "theme-menu-dot",
                                                    style: "background: {ct_dot};",
                                                }
                                                div { class: "theme-menu-info",
                                                    span { class: "theme-menu-label", "{ct_name}" }
                                                    span { class: "theme-menu-desc", "{ct_desc}" }
                                                }
                                                if is_active {
                                                    span { class: "theme-menu-check", "✓" }
                                                }
                                            }
                                            button {
                                                class: "theme-menu-del",
                                                title: "Remove '{ct_name}'",
                                                aria_label: "Remove {ct_name}",
                                                onclick: move |_| {
                                                    on_delete_custom.call(ct_id_del.clone());
                                                },
                                                ActionIcon { name: "close", size: 12 }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    for group in UiTheme::grouped() {
                        div {
                            key: "{group.category}",
                            class: "theme-menu-section",
                            div { class: "theme-menu-header", "{group.category}" }
                            for t in group.themes {
                                {
                                    let item_theme = *t;
                                    let is_active = active_custom.is_none() && item_theme == theme;
                                    let row_class = if is_active {
                                        "theme-menu-row theme-menu-row-active"
                                    } else {
                                        "theme-menu-row"
                                    };
                                    rsx! {
                                        button {
                                            key: "{item_theme.class_token()}",
                                            class: "{row_class}",
                                            onclick: move |_| {
                                                menu_open.set(false);
                                                on_change.call(ThemeSelection::Builtin(item_theme));
                                            },
                                            span { class: "theme-menu-dot theme-dot-{item_theme.class_token()}" }
                                            div { class: "theme-menu-info",
                                                span { class: "theme-menu-label", "{item_theme.label()}" }
                                                span { class: "theme-menu-desc", "{item_theme.description()}" }
                                            }
                                            if is_active {
                                                span { class: "theme-menu-check", "✓" }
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
