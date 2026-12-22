//! Sidebar request history panel — extracted from `sidebar.rs`.
//! Supports reopening, replaying, diffing against the active response, saving to a collection,
//! and saving responses as examples.

use dioxus::prelude::*;
use uuid::Uuid;

use crate::core::{HistoryEntry, RequestProtocol};
use super::icons::ActionIcon;
use super::sidebar::{SidebarAction, SidebarEvent};
use super::workbench::method_class;

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let t: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{t}…")
    }
}

#[component]
pub fn SidebarHistory(
    history: Signal<Vec<HistoryEntry>>,
    history_collapsed: bool,
    active_collection_id: Option<Uuid>,
    on_event: EventHandler<SidebarEvent>,
) -> Element {
    rsx! {
        div { class: "sidebar-history",
            button {
                class: "sidebar-history-toggle",
                r#type: "button",
                title: if history_collapsed { "Expand history" } else { "Collapse history" },
                onclick: move |_| on_event.call(SidebarEvent::new(
                    SidebarAction::ToggleHistoryCollapse,
                    None,
                    None,
                )),
                span { class: "sidebar-history-chevron",
                    if history_collapsed {
                        ActionIcon { name: "chevron-right", size: 14 }
                    } else {
                        ActionIcon { name: "chevron-down", size: 14 }
                    }
                }
                span { class: "type-label", "History" }
            }
            if !history_collapsed {
                {
                    let history_guard = history.read();
                    if history_guard.is_empty() {
                        rsx! { p { class: "hint", "Empty — Send to log." } }
                    } else {
                        rsx! {
                            div { class: "history-list",
                                for entry in history_guard.iter().take(40) {
                                    {
                                        let id = entry.id;
                                        let method = entry.method;
                                        let url = truncate(&entry.url, 42);
                                        let has_body = entry.response_example.is_some();
                                        let status = entry
                                            .status
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| "—".into());
                                        let status_cls = match entry.status {
                                            Some(s) if (200..400).contains(&s) => "history-status status-ok",
                                            Some(_) => "history-status status-err",
                                            None => "history-status status-pending",
                                        };
                                        let when = entry.at.with_timezone(&chrono::Local).format("%H:%M:%S").to_string();
                                        rsx! {
                                            div { class: "history-row",
                                                button {
                                                    class: "history-main",
                                                    title: "{entry.url}",
                                                    onclick: move |_| on_event.call(SidebarEvent::new(
                                                        SidebarAction::OpenHistory,
                                                        Some(id),
                                                        None,
                                                    )),
                                                    if entry.draft.protocol != RequestProtocol::Http {
                                                        span { class: "method-badge method-{entry.draft.protocol.badge_class()}",
                                                            "{entry.draft.protocol.badge_label()}"
                                                        }
                                                    } else {
                                                        span { class: "method-badge method-{method_class(method)}",
                                                            "{method.as_str()}"
                                                        }
                                                    }
                                                    span { class: "{status_cls}", "{status}" }
                                                    span { class: "tree-label", "{url}" }
                                                    span { class: "history-time", "{when}" }
                                                }
                                                button {
                                                    class: "btn-icon",
                                                    title: "Replay request immediately",
                                                    aria_label: "Replay",
                                                    onclick: move |_| on_event.call(SidebarEvent::new(
                                                        SidebarAction::ReplayHistory,
                                                        Some(id),
                                                        None,
                                                    )),
                                                    ActionIcon { name: "play", size: 15 }
                                                }
                                                if has_body {
                                                    button {
                                                        class: "btn-icon",
                                                        title: "Diff response against active response",
                                                        aria_label: "Diff response",
                                                        onclick: move |_| on_event.call(SidebarEvent::new(
                                                            SidebarAction::DiffHistory,
                                                            Some(id),
                                                            None,
                                                        )),
                                                        ActionIcon { name: "git-compare", size: 15 }
                                                    }
                                                }
                                                button {
                                                    class: "btn-icon",
                                                    title: "Save to collection",
                                                    aria_label: "Save to collection",
                                                    onclick: move |_| on_event.call(SidebarEvent::new(
                                                        SidebarAction::SaveHistoryToCollection,
                                                        Some(id),
                                                        active_collection_id,
                                                    )),
                                                    ActionIcon { name: "save", size: 17 }
                                                }
                                                button {
                                                    class: "btn-icon",
                                                    title: "Save response as example on matching request",
                                                    aria_label: "Save as example",
                                                    onclick: move |_| on_event.call(SidebarEvent::new(
                                                        SidebarAction::SaveHistoryAsExample,
                                                        Some(id),
                                                        None,
                                                    )),
                                                    ActionIcon { name: "duplicate", size: 17 }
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
}
