//! History tab of the collection editor: past Collection Runner runs of that collection.

use std::path::PathBuf;

use dioxus::prelude::*;
use uuid::Uuid;

use crate::storage::run_history::{clear_runs, list_runs, load_run, RunRecord, MAX_RUNS};
use crate::ui::runner_panel::RunnerResultsView;

#[component]
pub fn RunHistory(
    collection_id: Uuid,
    collection_name: String,
    data_root: String,
    /// Reloads the list when a run ends.
    running: bool,
) -> Element {
    let mut opened = use_signal(|| None::<RunRecord>);
    let mut confirm_clear = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut runs = use_resource(use_reactive(
        (&collection_id, &data_root, &running),
        |(id, root, _)| async move {
            tokio::task::spawn_blocking(move || list_runs(&PathBuf::from(root), id))
                .await
                .unwrap_or_default()
        },
    ));

    // The editor stays mounted when another collection is selected.
    use_effect(use_reactive(&collection_id, move |_| {
        opened.set(None);
        confirm_clear.set(false);
        error.set(String::new());
    }));

    if let Some(run) = opened() {
        let when = run.at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string();
        return rsx! {
            div { class: "col-editor-section",
                div { class: "run-history-head",
                    button {
                        class: "btn btn-ghost btn-sm",
                        r#type: "button",
                        onclick: move |_| opened.set(None),
                        "← All runs"
                    }
                    strong { "{when}" }
                    if !run.environment.is_empty() {
                        span { class: "hint", "{run.environment}" }
                    }
                }
                RunnerResultsView { collection_name, report: run.report }
            }
        };
    }

    let list = runs().unwrap_or_default();
    rsx! {
        div { class: "col-editor-section",
            div { class: "run-history-head",
                label { class: "col-field-label", "Run History" }
                if !list.is_empty() {
                    button {
                        class: "btn btn-ghost btn-sm",
                        r#type: "button",
                        onblur: move |_| confirm_clear.set(false),
                        onclick: move |_| {
                            if !confirm_clear() {
                                confirm_clear.set(true);
                                return;
                            }
                            confirm_clear.set(false);
                            error.set(match clear_runs(&PathBuf::from(&data_root), collection_id) {
                                Ok(()) => String::new(),
                                Err(e) => format!("Could not clear the history: {e}"),
                            });
                            runs.restart();
                        },
                        if confirm_clear() { "Click again to delete all" } else { "Clear history" }
                    }
                }
            }
            p { class: "hint",
                "The last {MAX_RUNS} Collection Runner runs, with response previews. Stored only on this machine."
            }
            if !error().is_empty() {
                p { class: "field-error", "{error}" }
            }
            if runs().is_some() && list.is_empty() {
                p { class: "hint",
                    "No runs yet. Right-click the collection and choose Run Collection… to start one."
                }
            }
            for run in list {
                button {
                    key: "{run.path.display()}",
                    class: "run-history-row",
                    r#type: "button",
                    onclick: {
                        let path = run.path.clone();
                        move |_| match load_run(&path) {
                            Ok(rec) => {
                                error.set(String::new());
                                opened.set(Some(rec));
                            }
                            Err(e) => error.set(format!("Could not open this run: {e}")),
                        }
                    },
                    span { {run.at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()} }
                    span { class: "run-history-env", "{run.environment}" }
                    span { class: "run-history-pass", "{run.passed} passed" }
                    span { class: if run.failed > 0 { "run-history-fail" } else { "hint" }, "{run.failed} failed" }
                    span { class: "hint", "{run.duration_ms} ms" }
                    span { class: "run-history-stopped", if run.stopped { "Stopped" } }
                }
            }
        }
    }
}
