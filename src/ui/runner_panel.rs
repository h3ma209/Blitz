use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use super::{SelectMenu, SelectOption};
use uuid::Uuid;

use crate::core::{Collection, CollectionItem, Environment, HttpMethod, RequestDraft, RequestProtocol, RunnerPreset};
use crate::runtime::{
    load_data_rows, ordered_requests_with_folders, parse_data_rows, to_html, to_junit_xml, RunnerItemResult,
    RunnerProgressSnapshot, RunnerReport,
};
use crate::ui::loading::{SkeletonBars, Spinner};
use crate::ui::EmptyState;

#[derive(Clone, PartialEq)]
pub enum RunnerEvent {
    Close,
    Cancel,
    OpenRequest {
        collection_id: Uuid,
        request_id: Uuid,
    },
    Run {
        collection_id: Uuid,
        selected_request_ids: Vec<Uuid>,
        environment_id: Option<Uuid>,
        iterations: usize,
        delay_ms: u64,
        timeout_ms: Option<u64>,
        data_file: String,
        stop_on_error: bool,
        persist_vars: bool,
    },
    SavePreset {
        collection_id: Uuid,
        preset: RunnerPreset,
    },
    DeletePreset {
        collection_id: Uuid,
        preset_id: Uuid,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResultFilter {
    All,
    Passed,
    Failed,
}

/// Folder row of the scope tree, in depth-first order.
#[derive(Clone, PartialEq)]
struct FolderRow {
    path: String,
    name: String,
    depth: usize,
    has_children: bool,
}

fn collect_folder_rows(items: &[CollectionItem], prefix: &str, depth: usize, out: &mut Vec<FolderRow>) {
    for item in items {
        if let CollectionItem::Folder(f) = item {
            let path = if prefix.is_empty() {
                f.name.clone()
            } else {
                format!("{prefix}/{}", f.name)
            };
            out.push(FolderRow {
                path: path.clone(),
                name: f.name.clone(),
                depth,
                has_children: f.items.iter().any(|i| matches!(i, CollectionItem::Folder(_))),
            });
            collect_folder_rows(&f.items, &path, depth + 1, out);
        }
    }
}

/// Whether the guide line at `level` runs on past row `idx` to a later sibling.
fn guide_continues(rows: &[FolderRow], idx: usize, level: usize) -> bool {
    rows[idx + 1..]
        .iter()
        .find(|r| r.depth <= level + 1)
        .is_some_and(|r| r.depth == level + 1)
}

/// True if `path` is `folder` itself or lies anywhere below it.
fn path_within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Tick/untick a folder. Ticking one drops ticked descendants, since it covers them.
fn toggle_folder(scope: &mut Vec<String>, path: &str) {
    if let Some(pos) = scope.iter().position(|p| p == path) {
        scope.remove(pos);
    } else {
        scope.retain(|p| !path_within(p, path));
        scope.push(path.to_string());
    }
}

fn method_badge_class(method: &str) -> &'static str {
    match method.to_ascii_uppercase().as_str() {
        "GET" => "get",
        "POST" => "post",
        "PUT" => "put",
        "PATCH" => "patch",
        "DELETE" => "delete",
        "HEAD" => "head",
        "OPTIONS" => "options",
        "GRPC" => "grpc",
        "SSE" => "sse",
        _ => "get",
    }
}

fn request_method_rank(r: &RequestDraft) -> u8 {
    match r.protocol {
        RequestProtocol::Http => match r.method {
            HttpMethod::Get => 0,
            HttpMethod::Post => 1,
            HttpMethod::Put => 2,
            HttpMethod::Patch => 3,
            HttpMethod::Delete => 4,
            HttpMethod::Head => 5,
            HttpMethod::Options => 6,
        },
        _ => 10,
    }
}

fn format_markdown_summary(col_name: &str, rep: &RunnerReport) -> String {
    let total = rep.results.len();
    let passed = rep.passed_count();
    let failed = rep.failed_count();
    let pct = if total > 0 {
        (passed as f64 / total as f64) * 100.0
    } else {
        0.0
    };
    let mut out = format!(
        "### ⚡ Blitz Collection Run: **{col_name}**\n\n- **Result:** {passed}/{total} passed ({pct:.1}%), **{failed} failed**\n- **Run:** {}\n- **Assertions:** {}/{}\n- **Duration:** {} ms (avg {} ms, p95 {} ms)\n\n| Iter | Result | Method | Request | Status | Time |\n|---|---|---|---|---|---|\n",
        rep.stopped.as_deref().unwrap_or("Completed"),
        rep.passed_assertions(),
        rep.total_assertions(),
        rep.total_duration_ms(),
        rep.avg_duration_ms(),
        rep.p95_duration_ms(),
    );
    for r in &rep.results {
        let icon = if r.passed { "✅ PASS" } else { "❌ FAIL" };
        let status = r
            .status
            .map(|s| s.to_string())
            .unwrap_or_else(|| if r.error.is_some() { "ERR".into() } else { "—".into() });
        let time = r
            .elapsed_ms
            .map(|m| format!("{m} ms"))
            .unwrap_or_else(|| "—".into());
        let label = if r.folder_path.is_empty() {
            r.name.clone()
        } else {
            format!("{} / {}", r.folder_path, r.name)
        };
        out.push_str(&format!(
            "| #{} | {} | `{}` | {} | {} | {} |\n",
            r.iteration, icon, r.method, label, status, time
        ));
    }
    out
}

const DATA_FILE_TEMPLATE: &str = "username,email\nalice,alice@example.com\nbob,bob@example.com\n";

/// Rows of a data file being written, or what is still wrong with it.
fn check_data_text(text: &str) -> Result<Vec<HashMap<String, String>>, String> {
    if text.trim_start().starts_with('{') {
        return Err("JSON must be an array of objects, e.g. [{\"name\": \"alice\"}]".into());
    }
    let rows = parse_data_rows(text)?;
    // The parser pads "no data" with one empty row.
    if rows.iter().all(|r| r.is_empty()) {
        return Err("Add at least one data row below the header".into());
    }
    Ok(rows)
}

/// Write or edit an iteration data file without leaving the runner.
#[component]
fn DataFileEditor(
    path: String,
    text: Signal<String>,
    dirty: Signal<bool>,
    on_saved: EventHandler<(String, usize)>,
    on_close: EventHandler<()>,
) -> Element {
    let mut text = text;
    let mut dirty = dirty;
    let mut save_error = use_signal(|| None::<String>);
    let checked = check_data_text(&text());
    let row_count = checked.as_ref().map(Vec::len).unwrap_or(0);

    let save = move |target: Option<String>| {
        spawn(async move {
            let body = text();
            let target = target.or_else(|| {
                let name = if body.trim_start().starts_with('[') { "data.json" } else { "data.csv" };
                rfd::FileDialog::new()
                    .set_title("Save Iteration Data File")
                    .set_file_name(name)
                    .add_filter("Data Files", &["csv", "json"])
                    .save_file()
                    .map(|p| p.to_string_lossy().into_owned())
            });
            let Some(target) = target else { return };
            match std::fs::write(&target, body) {
                Ok(()) => {
                    dirty.set(false);
                    on_saved.call((target, row_count));
                }
                Err(e) => save_error.set(Some(format!("Cannot save file: {e}"))),
            }
        });
    };

    rsx! {
        div {
            class: "runner-output-pane",
            onkeydown: move |evt| {
                if evt.key() == Key::Escape {
                    // Close the editor only, not the whole runner page.
                    evt.stop_propagation();
                    on_close.call(());
                }
            },
            div { class: "runner-section-title",
                if path.is_empty() { "New data file" } else { "Edit data file" }
            }
            if !path.is_empty() {
                div { class: "runner-detail-url", "{path}" }
            }
            p { class: "hint",
                "CSV with a header row, or a JSON array of objects. Each row is one iteration; use a column in requests as "
                code { "{{{{username}}}}" }
                " or in scripts as "
                code { "pm.iterationData.get(\"username\")" }
                "."
            }
            textarea {
                class: "runner-data-editor",
                aria_label: "Data file content",
                spellcheck: "false",
                autofocus: true,
                value: "{text()}",
                oninput: move |evt| {
                    text.set(evt.value());
                    dirty.set(true);
                },
            }
            match &checked {
                Ok(rows) => {
                    let mut keys: Vec<&String> = rows.iter().flat_map(|r| r.keys()).collect();
                    keys.sort();
                    keys.dedup();
                    rsx! {
                        div { class: "hint", "{rows.len()} row(s), {keys.len()} variable(s)" }
                        div { class: "runner-data-table-wrap",
                            table { class: "runner-data-table",
                                thead {
                                    tr {
                                        th { "#" }
                                        for k in &keys {
                                            th { "{k}" }
                                        }
                                    }
                                }
                                tbody {
                                    for (i, row) in rows.iter().take(20).enumerate() {
                                        tr {
                                            td { "{i + 1}" }
                                            for k in &keys {
                                                td { {row.get(*k).cloned().unwrap_or_default()} }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if rows.len() > 20 {
                            div { class: "hint", "Showing the first 20 rows." }
                        }
                    }
                }
                Err(e) => rsx! {
                    div { class: "runner-detail-error", role: "alert", "{e}" }
                },
            }
            if let Some(e) = save_error() {
                div { class: "runner-detail-error", role: "alert", "{e}" }
            }
            div { class: "modal-actions",
                button {
                    class: "btn btn-ghost",
                    r#type: "button",
                    onclick: move |_| on_close.call(()),
                    "Close"
                }
                if !path.is_empty() {
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        disabled: checked.is_err(),
                        onclick: move |_| save(None),
                        "Save As…"
                    }
                }
                button {
                    class: "btn btn-send",
                    r#type: "button",
                    disabled: checked.is_err(),
                    onclick: move |_| save((!path.is_empty()).then(|| path.clone())),
                    if path.is_empty() { "Save & Use…" } else { "Save & Use" }
                }
            }
        }
    }
}

const SETUP_W_MIN: f64 = 300.0;
const SETUP_W_MAX: f64 = 640.0;
const SETUP_W_DEFAULT: f64 = 360.0;
/// Global so the width survives the page unmounting on tab switch.
static SETUP_W: GlobalSignal<f64> = Signal::global(|| SETUP_W_DEFAULT);

fn set_setup_width(w: f64) {
    *SETUP_W.write() = w.clamp(SETUP_W_MIN, SETUP_W_MAX);
}

#[component]
pub fn RunnerPanel(
    collections: Vec<Collection>,
    environments: Vec<Environment>,
    active_env_id: Option<Uuid>,
    selected_id: Option<Uuid>,
    /// "Run Collection…" from the sidebar: collection and environment to switch to.
    target: Signal<Option<(Uuid, Option<Uuid>)>>,
    running: bool,
    #[props(default)] progress: Option<RunnerProgressSnapshot>,
    report: Option<RunnerReport>,
    on_event: EventHandler<RunnerEvent>,
) -> Element {
    // In the screenshot window the left column shows how the recorded run was set up.
    let recorded = crate::ui::capture_window::job().map(|j| &j.setup);
    let mut sel_col = use_signal(|| selected_id.or_else(|| collections.first().map(|c| c.id)));
    let mut sel_env = use_signal(|| active_env_id);
    // Selected folder paths; empty = all folders. A path covers its whole subtree.
    let mut folder_scope = use_signal(|| recorded.and_then(|r| r.folder.clone()).into_iter().collect::<Vec<String>>());
    let mut collapsed_folders = use_signal(HashSet::<String>::new);
    let initial_excluded: HashSet<Uuid> = selected_id
        .or_else(|| collections.first().map(|c| c.id))
        .and_then(|cid| collections.iter().find(|c| c.id == cid))
        .map(|col| {
            ordered_requests_with_folders(col)
                .into_iter()
                .map(|(_, r)| r.id)
                .collect()
        })
        .unwrap_or_default();
    let mut excluded_ids = use_signal(move || initial_excluded);
    let mut custom_order = use_signal(Vec::<Uuid>::new);
    let mut dragging_id = use_signal(|| None::<Uuid>);
    let mut drop_target_id = use_signal(|| None::<Uuid>);
    let mut queue_search = use_signal(String::new);
    let mut iterations = use_signal(|| recorded.map_or(1, |r| r.iterations));
    let mut delay_ms = use_signal(|| recorded.map_or(0, |r| r.delay_ms));
    let mut data_file = use_signal(String::new);
    // None = each request keeps its own timeout.
    let mut timeout_ms = use_signal(|| None::<u64>);
    let mut data_editor_open = use_signal(|| false);
    let mut data_draft = use_signal(String::new);
    // Which file `data_draft` belongs to ("" = a new one), and whether it has unsaved edits.
    let mut data_draft_path = use_signal(String::new);
    let mut data_draft_dirty = use_signal(|| false);
    let mut data_open_error = use_signal(|| None::<String>);
    let mut stop_on_error = use_signal(|| false);
    // Headless runs do not write variables back.
    let mut persist_vars = use_signal(|| recorded.is_none());
    let mut preset_name = use_signal(String::new);
    let mut right_tab = use_signal(|| usize::from(running)); // 0 = Sequence, 1 = Results
    let mut queue_scroll_row = use_signal(|| 0usize);
    let mut split_drag = use_signal(|| None::<(f64, f64)>); // (start x, start width)

    use_effect(move || {
        let mut target = target;
        let Some((col, env)) = target() else { return };
        sel_col.set(Some(col));
        sel_env.set(env);
        folder_scope.set(Vec::new());
        collapsed_folders.set(HashSet::new());
        excluded_ids.set(HashSet::new());
        custom_order.set(Vec::new());
        queue_search.set(String::new());
        right_tab.set(0);
        target.set(None);
    });

    let active_col = sel_col().and_then(|id| collections.iter().find(|c| c.id == id));
    let mut folder_rows = Vec::new();
    if let Some(col) = active_col {
        collect_folder_rows(&col.items, "", 0, &mut folder_rows);
    }
    folder_rows.retain(|row| {
        !collapsed_folders()
            .iter()
            .any(|c| *c != row.path && path_within(&row.path, c))
    });

    let all_rows = active_col
        .map(ordered_requests_with_folders)
        .unwrap_or_default();
    let all_row_ids: Vec<Uuid> = all_rows.iter().map(|(_, r)| r.id).collect();
    let mut folder_req_ids: HashMap<String, Vec<Uuid>> = HashMap::new();
    for (fp, req) in &all_rows {
        if !fp.is_empty() {
            folder_req_ids.entry(fp.clone()).or_default().push(req.id);
        }
    }

    let scope = folder_scope();
    let scoped_rows: Vec<(String, RequestDraft)> = all_rows
        .into_iter()
        .filter(|(fp, _)| scope.is_empty() || scope.iter().any(|f| path_within(fp, f)))
        .collect();
    let scope_label = match scope.as_slice() {
        [] => "All Folders".to_string(),
        [one] => one.clone(),
        many => format!("{} folders: {}", many.len(), many.join(", ")),
    };

    // Apply custom drag/drop / preset ordering cleanly while preserving new/unseen IDs in tree order.
    let mut by_id: HashMap<Uuid, (String, RequestDraft)> =
        scoped_rows.iter().map(|(fp, r)| (r.id, (fp.clone(), r.clone()))).collect();
    let mut ordered_queue: Vec<(String, RequestDraft)> = Vec::with_capacity(scoped_rows.len());
    for id in custom_order().iter() {
        if let Some(item) = by_id.remove(id) {
            ordered_queue.push(item);
        }
    }
    for (fp, r) in &scoped_rows {
        if let Some(item) = by_id.remove(&r.id) {
            let _ = (fp, r);
            ordered_queue.push(item);
        }
    }

    let ordered_ids: Vec<Uuid> = ordered_queue.iter().map(|(_, r)| r.id).collect();
    let selected_ids: Vec<Uuid> = ordered_queue
        .iter()
        .filter(|(_, r)| !excluded_ids().contains(&r.id))
        .map(|(_, r)| r.id)
        .collect();

    let q_low = queue_search().trim().to_ascii_lowercase();
    let displayed_queue: Vec<(usize, String, RequestDraft)> = ordered_queue
        .iter()
        .enumerate()
        .filter(|(_, (fp, r))| {
            q_low.is_empty()
                || r.name.to_ascii_lowercase().contains(&q_low)
                || fp.to_ascii_lowercase().contains(&q_low)
                || r.url.to_ascii_lowercase().contains(&q_low)
                || r.method.as_str().to_ascii_lowercase().contains(&q_low)
        })
        .map(|(idx, (fp, r))| (idx, fp.clone(), r.clone()))
        .collect();

    let col_name = active_col
        .map(|c| c.name.clone())
        .unwrap_or_else(|| "Collection".to_string());

    let data_status = if data_file().trim().is_empty() {
        None
    } else {
        Some(load_data_rows(&data_file()))
    };

    let move_in_order = {
        let base_ids = ordered_ids.clone();
        move |from_id: Uuid, to_idx: usize| {
            let mut list = base_ids.clone();
            if let Some(pos) = list.iter().position(|id| *id == from_id) {
                let item = list.remove(pos);
                let insert_at = to_idx.min(list.len());
                list.insert(insert_at, item);
                custom_order.set(list);
            }
        }
    };

    rsx! {
        div { class: "stage-page runner-stage-page",
            div { class: "stage-page-head",
                h2 { "Collection Runner" }
                button {
                    class: "btn btn-ghost vars-close-btn",
                    r#type: "button",
                    title: "Close (Esc)",
                    onclick: move |_| on_event.call(RunnerEvent::Close),
                    crate::ui::icons::ActionIcon { name: "close", size: 14 }
                    span { "Close (Esc)" }
                }
            }
            div { class: "stage-page-body runner-modal-body",
                div {
                    class: if split_drag().is_some() { "runner-workspace-grid is-resizing" } else { "runner-workspace-grid" },
                    style: "--runner-setup-w: {SETUP_W}px;",
                    onmousemove: move |evt| {
                        if let Some((start_x, start_w)) = split_drag() {
                            set_setup_width(start_w + evt.client_coordinates().x - start_x);
                        }
                    },
                    onmouseup: move |_| split_drag.set(None),
                    onmouseleave: move |_| split_drag.set(None),
                    // Left Pane: Target, Flow Options & Interactive Drag-Drop Queue
                    div { class: "runner-setup-pane",
                        div { class: "runner-section-title", "Target & Execution Flow" }

                        label { class: "hint", "Collection" }
                        SelectMenu {
                            class: "runner-select".to_string(),
                            aria_label: "Collection".to_string(),
                            value: sel_col().map(|id| id.to_string()).unwrap_or_default(),
                            on_change: {
                                let cols_for_switch = collections.clone();
                                move |v: String| {
                                    if let Ok(id) = Uuid::parse_str(&v) {
                                        sel_col.set(Some(id));
                                        folder_scope.set(Vec::new());
                                        collapsed_folders.set(HashSet::new());
                                        let all_excl: HashSet<Uuid> = cols_for_switch
                                            .iter()
                                            .find(|c| c.id == id)
                                            .map(|col| {
                                                ordered_requests_with_folders(col)
                                                    .into_iter()
                                                    .map(|(_, r)| r.id)
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        excluded_ids.set(all_excl);
                                        custom_order.set(Vec::new());
                                    }
                                }
                            },
                            options: collections.iter().map(|c| SelectOption::new(c.id.to_string(), c.name.clone())).collect::<Vec<_>>(),
                        }

                        div { class: "runner-field",
                                label { class: "hint", "Folder Scope" }
                                details { class: "runner-folder-picker",
                                summary { title: "{scope_label}", "{scope_label}" }
                                div { class: "runner-folder-list",
                                    label { class: "runner-folder-row",
                                        input {
                                            r#type: "checkbox",
                                            checked: scope.is_empty(),
                                            disabled: scope.is_empty(),
                                            onchange: move |_| {
                                                folder_scope.set(Vec::new());
                                                excluded_ids.set(HashSet::new());
                                                custom_order.set(Vec::new());
                                            },
                                        }
                                        span { "All Folders" }
                                    }
                                    div { class: "tree runner-folder-tree",
                                    for (fi, row) in folder_rows.iter().cloned().enumerate() {
                                        {
                                            let FolderRow { path, name, depth, has_children } = row;
                                            let ticked = scope.contains(&path);
                                            let inherited = !ticked && scope.iter().any(|f| path_within(&path, f));
                                            // Something below is ticked, possibly hidden by a collapsed row.
                                            let partial = !ticked && !inherited && scope.iter().any(|f| path_within(f, &path));
                                            let collapsed = collapsed_folders().contains(&path);
                                            let pad = if depth == 0 { 6 } else { 8 + depth * 14 };
                                            let title = if inherited {
                                                format!("{path} (included by its parent folder)")
                                            } else if partial {
                                                format!("{path} (some subfolders selected)")
                                            } else {
                                                path.clone()
                                            };
                                            let chevron = if collapsed { "chevron-right" } else { "chevron-down" };
                                            let toggle_label = format!("{} {name}", if collapsed { "Expand" } else { "Collapse" });
                                            let row_class = match (inherited, partial) {
                                                (true, _) => "tree-row is-inherited",
                                                (_, true) => "tree-row is-partial",
                                                _ => "tree-row",
                                            };
                                            rsx! {
                                                div {
                                                    key: "fp-{fi}-{path}",
                                                    class: "{row_class}",
                                                    style: "padding-left: {pad}px;",
                                                    title: "{title}",
                                                    if depth > 0 {
                                                        div { class: "tree-guide-wrap", "aria-hidden": "true",
                                                            for lvl in 0..depth {
                                                                {
                                                                    let x = 10 + lvl * 14;
                                                                    let runs_on = guide_continues(&folder_rows, fi, lvl);
                                                                    let own = lvl + 1 == depth;
                                                                    rsx! {
                                                                        if runs_on {
                                                                            span { class: "tree-guide-vertical", style: "left: {x}px;" }
                                                                        }
                                                                        if own && runs_on {
                                                                            span { class: "tree-guide-arm", style: "left: {x}px;" }
                                                                        } else if own {
                                                                            span { class: "tree-guide-elbow", style: "left: {x}px;" }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                    if has_children {
                                                        button {
                                                            class: "tree-glyph runner-folder-toggle",
                                                            r#type: "button",
                                                            aria_label: "{toggle_label}",
                                                            aria_expanded: "{!collapsed}",
                                                            onclick: {
                                                                let path = path.clone();
                                                                move |_| {
                                                                    let mut set = collapsed_folders.write();
                                                                    if !set.remove(&path) {
                                                                        set.insert(path.clone());
                                                                    }
                                                                }
                                                            },
                                                            super::icons::ActionIcon {
                                                                name: chevron,
                                                                size: 14,
                                                            }
                                                        }
                                                    } else {
                                                        span { class: "tree-glyph" }
                                                    }
                                                    label { class: "tree-main",
                                                        input {
                                                            r#type: "checkbox",
                                                            checked: ticked || inherited,
                                                            disabled: inherited,
                                                            onchange: {
                                                                let path = path.clone();
                                                                move |_| {
                                                                    toggle_folder(&mut folder_scope.write(), &path);
                                                                    excluded_ids.set(HashSet::new());
                                                                    custom_order.set(Vec::new());
                                                                }
                                                            },
                                                        }
                                                        span { class: "tree-icon tree-icon-folder", aria_hidden: "true" }
                                                        span { class: "tree-label", "{name}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    }
                                }
                            }
                            }
                            div { class: "runner-field",
                                label { class: "hint", "Environment" }
                                SelectMenu {
                                    class: "runner-select".to_string(),
                                    aria_label: "Environment".to_string(),
                                    value: sel_env().map(|id| id.to_string()).unwrap_or_default(),
                                    on_change: move |v: String| sel_env.set(Uuid::parse_str(&v).ok()),
                                    options: std::iter::once(SelectOption::new("", "No Environment"))
                                        .chain(environments.iter().map(|e| SelectOption::new(e.id.to_string(), e.name.clone())))
                                        .collect::<Vec<_>>(),
                                }
                            }

                        div { class: "runner-two-col",
                            div { class: "runner-field",
                                label { class: "hint", "Iterations" }
                                input {
                                    r#type: "number",
                                    min: "1",
                                    max: "500",
                                    value: "{iterations()}",
                                    oninput: move |evt| {
                                        if let Ok(n) = evt.value().parse::<usize>() {
                                            iterations.set(n.clamp(1, 500));
                                        }
                                    }
                                }
                            }
                            div { class: "runner-field",
                                label { class: "hint", "Delay (ms)" }
                                input {
                                    r#type: "number",
                                    min: "0",
                                    step: "50",
                                    value: "{delay_ms()}",
                                    oninput: move |evt| {
                                        if let Ok(n) = evt.value().parse::<u64>() {
                                            delay_ms.set(n.min(60_000));
                                        }
                                    }
                                }
                            }
                        }

                        div { class: "runner-field",
                            label { class: "hint", "Request timeout (ms, 0 = none)" }
                            input {
                                r#type: "number",
                                min: "0",
                                step: "1000",
                                placeholder: "Use each request's own",
                                title: "Applies to every HTTP request in this run. Leave empty to keep each request's own timeout.",
                                value: timeout_ms().map(|ms| ms.to_string()).unwrap_or_default(),
                                oninput: move |evt| timeout_ms.set(evt.value().trim().parse().ok()),
                            }
                        }

                        div { class: "runner-field",
                            div { class: "runner-field-header",
                                label { class: "hint", "Data File (CSV or JSON array)" }
                                match &data_status {
                                    Some(Ok(rows)) => rsx! {
                                        span { class: "runner-data-badge ok", "{rows.len()} row(s)" }
                                    },
                                    Some(Err(_)) => rsx! {
                                        span { class: "runner-data-badge err", "Unreadable" }
                                    },
                                    None => rsx! {},
                                }
                            }
                            div { class: "runner-datafile-row",
                                input {
                                    r#type: "text",
                                    placeholder: "/path/to/data.csv or .json",
                                    value: "{data_file()}",
                                    oninput: move |evt| data_file.set(evt.value()),
                                }
                                button {
                                    class: "btn btn-sm btn-ghost",
                                    r#type: "button",
                                    title: "Browse CSV or JSON file",
                                    onclick: move |_| {
                                        spawn(async move {
                                            if let Some(path) = rfd::FileDialog::new()
                                                .set_title("Select Iteration Data File")
                                                .add_filter("Data Files", &["csv", "json"])
                                                .pick_file()
                                            {
                                                let path = path.to_string_lossy().into_owned();
                                                // One iteration per row, otherwise only the first row would run.
                                                if let Ok(rows) = load_data_rows(&path) {
                                                    iterations.set(rows.len().clamp(1, 500));
                                                }
                                                data_file.set(path);
                                            }
                                        });
                                    },
                                    "Browse…"
                                }
                                button {
                                    class: "btn btn-sm btn-ghost",
                                    r#type: "button",
                                    title: if data_file().trim().is_empty() { "Write a new data file here" } else { "Edit this data file here" },
                                    onclick: move |_| {
                                        data_open_error.set(None);
                                        let path = data_file().trim().to_string();
                                        // Reopening keeps unsaved edits of the same file.
                                        if !(data_draft_dirty() && data_draft_path() == path) {
                                            let text = if path.is_empty() {
                                                Ok(DATA_FILE_TEMPLATE.to_string())
                                            } else {
                                                std::fs::read_to_string(&path)
                                            };
                                            match text {
                                                Ok(t) => data_draft.set(t),
                                                Err(e) => {
                                                    data_open_error.set(Some(format!("Cannot open file: {e}")));
                                                    return;
                                                }
                                            }
                                            data_draft_path.set(path);
                                            data_draft_dirty.set(false);
                                        }
                                        data_editor_open.set(true);
                                    },
                                    if data_file().trim().is_empty() { "Create…" } else { "Edit…" }
                                }
                                if !data_file().is_empty() {
                                    button {
                                        class: "btn btn-sm btn-ghost",
                                        r#type: "button",
                                        title: "Clear data file",
                                        onclick: move |_| data_file.set(String::new()),
                                        super::icons::ActionIcon { name: "close", size: 13 }
                                    }
                                }
                            }
                            if let Some(err) = data_open_error() {
                                div { class: "runner-detail-error", role: "alert", "{err}" }
                            }
                            if let Some(Ok(rows)) = &data_status {
                                if !rows.is_empty() && !rows[0].is_empty() {
                                    {
                                        let mut keys: Vec<String> = rows[0].keys().cloned().collect();
                                        keys.sort();
                                        let preview_rows: Vec<_> = rows.iter().take(4).cloned().collect();
                                        rsx! {
                                            details { class: "runner-data-preview",
                                                summary { "Preview Data ({keys.len()} vars × {rows.len()} rows)" }
                                                div { class: "runner-data-table-wrap",
                                                    table { class: "runner-data-table",
                                                        thead {
                                                            tr {
                                                                th { "#" }
                                                                for k in &keys {
                                                                    th { key: "dh-{k}", "{k}" }
                                                                }
                                                            }
                                                        }
                                                        tbody {
                                                            for (ri, rmap) in preview_rows.iter().enumerate() {
                                                                tr { key: "dr-{ri}",
                                                                    td { "{ri + 1}" }
                                                                    for k in &keys {
                                                                        td { key: "dc-{ri}-{k}", "{rmap.get(k).map(String::as_str).unwrap_or(\"\")}" }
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

                        div { class: "runner-toggles",
                            label { class: "runner-check-row",
                                input {
                                    r#type: "checkbox",
                                    checked: stop_on_error(),
                                    onchange: move |evt| stop_on_error.set(evt.checked()),
                                }
                                span { "Stop run on first error / failed test" }
                            }
                            label { class: "runner-check-row",
                                input {
                                    r#type: "checkbox",
                                    checked: persist_vars(),
                                    onchange: move |evt| persist_vars.set(evt.checked()),
                                }
                                span { "Persist env, collection & cookie updates" }
                            }
                        }

                        div { class: "runner-run-footer",
                            if running {
                                button {
                                    class: "btn btn-ghost btn-cancel",
                                    style: "flex: 1; justify-content: center;",
                                    r#type: "button",
                                    onclick: move |_| on_event.call(RunnerEvent::Cancel),
                                    span { class: "loading-spinner-cancel" }
                                    span { "⏹ Stop Collection Run" }
                                }
                            } else {
                                button {
                                    class: "btn btn-send",
                                    style: "flex: 1; justify-content: center;",
                                    r#type: "button",
                                    disabled: sel_col().is_none() || selected_ids.is_empty(),
                                    onclick: {
                                        let sel_vec = selected_ids.clone();
                                        move |_| {
                                            if let Some(id) = sel_col() {
                                                right_tab.set(1);
                                                data_editor_open.set(false);
                                                on_event.call(RunnerEvent::Run {
                                                    collection_id: id,
                                                    selected_request_ids: sel_vec.clone(),
                                                    environment_id: sel_env(),
                                                    iterations: iterations(),
                                                    delay_ms: delay_ms(),
                                                    timeout_ms: timeout_ms(),
                                                    data_file: data_file(),
                                                    stop_on_error: stop_on_error(),
                                                    persist_vars: persist_vars(),
                                                });
                                            }
                                        }
                                    },
                                    "▶ Run {col_name} ({selected_ids.len()} reqs)"
                                }
                            }
                        }
                    }

                    div {
                        class: if split_drag().is_some() { "runner-split-resizer active" } else { "runner-split-resizer" },
                        role: "separator",
                        tabindex: "0",
                        aria_label: "Resize setup pane",
                        aria_orientation: "vertical",
                        aria_valuemin: "{SETUP_W_MIN}",
                        aria_valuemax: "{SETUP_W_MAX}",
                        aria_valuenow: "{SETUP_W}",
                        title: "Drag to resize (double-click to reset)",
                        onmousedown: move |evt| {
                            evt.prevent_default();
                            split_drag.set(Some((evt.client_coordinates().x, SETUP_W())));
                        },
                        ondoubleclick: move |_| set_setup_width(SETUP_W_DEFAULT),
                        onkeydown: move |evt| match evt.key() {
                            Key::ArrowLeft => set_setup_width(SETUP_W() - 16.0),
                            Key::ArrowRight => set_setup_width(SETUP_W() + 16.0),
                            _ => {}
                        },
                    }

                    // Right Pane: Execution Sequence (pre-run) & Live Results Inspector (during/post-run)
                    if data_editor_open() {
                        DataFileEditor {
                            path: data_draft_path(),
                            text: data_draft,
                            dirty: data_draft_dirty,
                            on_saved: move |(path, rows): (String, usize)| {
                                data_draft_path.set(path.clone());
                                data_file.set(path);
                                // One iteration per row, otherwise only the first row would run.
                                iterations.set(rows.clamp(1, 500));
                                data_editor_open.set(false);
                            },
                            on_close: move |_| data_editor_open.set(false),
                        }
                    } else {
                    div { class: "runner-output-pane",
                        if running || report.is_some() {
                            div { class: "runner-right-tabs",
                                button {
                                    class: if right_tab() == 1 { "vars-tab active" } else { "vars-tab" },
                                    r#type: "button",
                                    onclick: move |_| right_tab.set(1),
                                    if running && report.is_none() {
                                        "Live Run"
                                    } else {
                                        "Results"
                                    }
                                }
                                button {
                                    class: if right_tab() == 0 { "vars-tab active" } else { "vars-tab" },
                                    r#type: "button",
                                    onclick: move |_| right_tab.set(0),
                                    "Execution Sequence ({selected_ids.len()}/{ordered_queue.len()})"
                                }
                            }
                        }

                        if (!running && report.is_none()) || right_tab() == 0 {
                            div { class: "runner-queue-header",
                                span { class: "runner-section-title", style: "margin: 0;",
                                    "Execution Sequence ({selected_ids.len()}/{ordered_queue.len()}) · Drag to Reorder"
                                }
                            }

                            div { class: "runner-preset-bar", style: "margin-bottom: 8px; flex-wrap: wrap; gap: 6px; align-items: center;",
                                if let Some(col) = active_col {
                                    for preset in col.runner_presets.iter() {
                                        {
                                            let p_load = preset.clone();
                                            let p_del_id = preset.id;
                                            let p_col_id = col.id;
                                            let all_vis = all_row_ids.clone();
                                            let label = format!("{} ({})", preset.name, preset.request_ids.len());
                                            rsx! {
                                                span {
                                                    key: "preset-{preset.id}",
                                                    style: "display: inline-flex; align-items: center; gap: 2px;",
                                                    button {
                                                        class: "runner-preset-chip",
                                                        r#type: "button",
                                                        title: "Load playlist '{preset.name}'",
                                                        onclick: move |_| {
                                                            let allowed: HashSet<Uuid> = p_load.request_ids.iter().copied().collect();
                                                            let excl: HashSet<Uuid> = all_vis
                                                                .iter()
                                                                .copied()
                                                                .filter(|id| !allowed.contains(id))
                                                                .collect();
                                                            folder_scope.set(Vec::new());
                                                            custom_order.set(p_load.request_ids.clone());
                                                            excluded_ids.set(excl);
                                                            iterations.set(p_load.iterations.max(1));
                                                            delay_ms.set(p_load.delay_ms);
                                                            data_file.set(p_load.data_file.clone());
                                                            stop_on_error.set(p_load.stop_on_error);
                                                            persist_vars.set(p_load.persist_vars);
                                                            preset_name.set(p_load.name.clone());
                                                        },
                                                        "{label}"
                                                    }
                                                    button {
                                                        class: "runner-preset-chip",
                                                        r#type: "button",
                                                        title: "Delete playlist '{preset.name}'",
                                                        onclick: move |_| {
                                                            on_event.call(RunnerEvent::DeletePreset {
                                                                collection_id: p_col_id,
                                                                preset_id: p_del_id,
                                                            });
                                                        },
                                                        "×"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                input {
                                    class: "runner-queue-search",
                                    style: "max-width: 170px; padding: 3px 8px; font-size: 12px;",
                                    r#type: "text",
                                    placeholder: "Playlist name…",
                                    value: "{preset_name()}",
                                    oninput: move |evt| preset_name.set(evt.value()),
                                }
                                button {
                                    class: "runner-preset-chip",
                                    r#type: "button",
                                    disabled: sel_col().is_none() || selected_ids.is_empty() || preset_name().trim().is_empty(),
                                    title: "Save current selected routes, order, and run settings as a reusable playlist",
                                    onclick: {
                                        let sel_vec = selected_ids.clone();
                                        move |_| {
                                            if let Some(col_id) = sel_col() {
                                                let name = preset_name().trim().to_string();
                                                if !name.is_empty() && !sel_vec.is_empty() {
                                                    on_event.call(RunnerEvent::SavePreset {
                                                        collection_id: col_id,
                                                        preset: RunnerPreset {
                                                            id: Uuid::new_v4(),
                                                            name,
                                                            request_ids: sel_vec.clone(),
                                                            iterations: iterations().max(1),
                                                            delay_ms: delay_ms(),
                                                            data_file: data_file(),
                                                            stop_on_error: stop_on_error(),
                                                            persist_vars: persist_vars(),
                                                        },
                                                    });
                                                }
                                            }
                                        }
                                    },
                                    "Save Playlist"
                                }
                            }

                            div { class: "runner-queue-toolbar",
                                input {
                                    class: "runner-queue-search",
                                    r#type: "text",
                                    placeholder: "Filter requests by name, folder, method…",
                                    value: "{queue_search()}",
                                    oninput: move |evt| queue_search.set(evt.value()),
                                }
                                div { class: "runner-preset-bar",
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        onclick: move |_| excluded_ids.set(HashSet::new()),
                                        "All"
                                    }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        onclick: {
                                            let all_vis = ordered_ids.clone();
                                            move |_| excluded_ids.set(all_vis.iter().copied().collect())
                                        },
                                        "None"
                                    }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        title: "Invert checked selection",
                                        onclick: {
                                            let all_vis = ordered_ids.clone();
                                            move |_| {
                                                let cur = excluded_ids();
                                                let next: HashSet<Uuid> = all_vis
                                                    .iter()
                                                    .copied()
                                                    .filter(|id| !cur.contains(id))
                                                    .collect();
                                                excluded_ids.set(next);
                                            }
                                        },
                                        "Invert"
                                    }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        title: "Select safe read-only GET requests only",
                                        onclick: {
                                            let items = ordered_queue.clone();
                                            move |_| {
                                                let next: HashSet<Uuid> = items
                                                    .iter()
                                                    .filter(|(_, r)| r.method != HttpMethod::Get)
                                                    .map(|(_, r)| r.id)
                                                    .collect();
                                                excluded_ids.set(next);
                                            }
                                        },
                                        "GET Only"
                                    }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        title: "Select requests that have test assertions",
                                        onclick: {
                                            let items = ordered_queue.clone();
                                            move |_| {
                                                let next: HashSet<Uuid> = items
                                                    .iter()
                                                    .filter(|(_, r)| r.test_script.trim().is_empty())
                                                    .map(|(_, r)| r.id)
                                                    .collect();
                                                excluded_ids.set(next);
                                            }
                                        },
                                        "Has Tests"
                                    }
                                    span { class: "runner-preset-sep" }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        title: "Sort queue A → Z",
                                        onclick: {
                                            let mut items = ordered_queue.clone();
                                            move |_| {
                                                items.sort_by_key(|a| a.1.name.to_lowercase());
                                                custom_order.set(items.iter().map(|(_, r)| r.id).collect());
                                            }
                                        },
                                        "A→Z"
                                    }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        title: "Sort queue by HTTP method",
                                        onclick: {
                                            let mut items = ordered_queue.clone();
                                            move |_| {
                                                items.sort_by(|a, b| {
                                                    request_method_rank(&a.1)
                                                        .cmp(&request_method_rank(&b.1))
                                                        .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
                                                });
                                                custom_order.set(items.iter().map(|(_, r)| r.id).collect());
                                            }
                                        },
                                        "Method"
                                    }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        title: "Reverse current queue order",
                                        onclick: {
                                            let mut ids = ordered_ids.clone();
                                            move |_| {
                                                ids.reverse();
                                                custom_order.set(ids.clone());
                                            }
                                        },
                                        "Reverse"
                                    }
                                    button {
                                        class: "runner-preset-chip",
                                        r#type: "button",
                                        title: "Reset queue back to collection tree order",
                                        onclick: move |_| custom_order.set(Vec::new()),
                                        "Reset"
                                    }
                                }
                            }

                            {
                                let selected_queue: Vec<(usize, String, RequestDraft)> = ordered_queue
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, (_, r))| !excluded_ids().contains(&r.id))
                                    .map(|(idx, (fp, r))| (idx, fp.clone(), r.clone()))
                                    .collect();
                                let selected_orig_positions: Vec<usize> =
                                    selected_queue.iter().map(|(idx, _, _)| *idx).collect();
                                let q_len = displayed_queue.len();
                                let (q_start, q_end) = crate::ui::list_window(q_len, queue_scroll_row(), 100, 120);
                                let top_pad = q_start * 30;
                                let bot_pad = q_len.saturating_sub(q_end) * 30;
                                rsx! {
                                    div { class: "runner-dual-split",
                                        // LEFT COLUMN: Selected execution queue (drag & drop + up/down buttons + remove)
                                        div { class: "runner-dual-col",
                                            div { class: "runner-dual-col-head",
                                                span { "Selected Queue ({selected_queue.len()})" }
                                                span { class: "hint", "Drag or ↑↓ to reorder" }
                                            }
                                            div { class: "runner-req-checklist",
                                                if selected_queue.is_empty() {
                                                    div { class: "runner-queue-empty", "No requests selected. Click items on the right →" }
                                                } else {
                                                    for (sel_pos, (orig_pos, fp, req)) in selected_queue.into_iter().enumerate() {
                                                        {
                                                            let rid = req.id;
                                                            let is_drag = dragging_id() == Some(rid);
                                                            let is_drop = drop_target_id() == Some(rid) && dragging_id() != Some(rid);
                                                            let badge = if req.protocol == RequestProtocol::Http {
                                                                req.method.as_str()
                                                            } else {
                                                                req.protocol.badge_label()
                                                            };
                                                            let m_cls = method_badge_class(badge);
                                                            let has_tests = !req.test_script.trim().is_empty();
                                                            let has_pre = !req.pre_request_script.trim().is_empty();
                                                            let sel_len = selected_orig_positions.len();
                                                            let prev_orig = (sel_pos > 0).then(|| selected_orig_positions[sel_pos - 1]);
                                                            let next_orig = (sel_pos + 1 < sel_len).then(|| selected_orig_positions[sel_pos + 1]);
                                                            let row_cls = match (is_drag, is_drop) {
                                                                (true, _) => "runner-req-row is-dragging",
                                                                (_, true) => "runner-req-row is-drop-target",
                                                                (false, false) => "runner-req-row",
                                                            };
                                                            let move_up = {
                                                                let mut move_fn = move_in_order.clone();
                                                                move |evt: Event<MouseData>| {
                                                                    evt.stop_propagation();
                                                                    evt.prevent_default();
                                                                    if let Some(target_pos) = prev_orig {
                                                                        move_fn(rid, target_pos);
                                                                    }
                                                                }
                                                            };
                                                            let move_dn = {
                                                                let mut move_fn = move_in_order.clone();
                                                                move |evt: Event<MouseData>| {
                                                                    evt.stop_propagation();
                                                                    evt.prevent_default();
                                                                    if let Some(target_pos) = next_orig {
                                                                        move_fn(rid, target_pos);
                                                                    }
                                                                }
                                                            };
                                                            let handle_drop = {
                                                                let mut move_fn = move_in_order.clone();
                                                                move |evt: Event<DragData>| {
                                                                    evt.prevent_default();
                                                                    evt.stop_propagation();
                                                                    if let Some(src) = dragging_id() {
                                                                        if src != rid {
                                                                            move_fn(src, orig_pos);
                                                                        }
                                                                    }
                                                                    dragging_id.set(None);
                                                                    drop_target_id.set(None);
                                                                }
                                                            };
                                                            let cur_col_id = sel_col().unwrap_or_default();
                                                            rsx! {
                                                                div {
                                                                    key: "sel-{rid}-{sel_pos}",
                                                                    class: "{row_cls}",
                                                                    draggable: "true",
                                                                    ondragstart: move |evt| {
                                                                        evt.stop_propagation();
                                                                        dragging_id.set(Some(rid));
                                                                        let _ = evt.data.data_transfer().set_data(
                                                                            "text/plain",
                                                                            &rid.to_string(),
                                                                        );
                                                                    },
                                                                    ondragover: move |evt| {
                                                                        if dragging_id().is_some_and(|s| s != rid) {
                                                                            evt.prevent_default();
                                                                            drop_target_id.set(Some(rid));
                                                                        }
                                                                    },
                                                                    ondragleave: move |_| {
                                                                        if drop_target_id() == Some(rid) {
                                                                            drop_target_id.set(None);
                                                                        }
                                                                    },
                                                                    ondragend: move |_| {
                                                                        dragging_id.set(None);
                                                                        drop_target_id.set(None);
                                                                    },
                                                                    ondrop: handle_drop,
                                                                    span { class: "runner-drag-handle", title: "Drag to reorder", "⋮⋮" }
                                                                    span { class: "runner-req-idx", "{sel_pos + 1}" }
                                                                    span { class: "method-badge method-{m_cls}", "{badge}" }
                                                                    span { class: "runner-req-label",
                                                                        if !fp.is_empty() {
                                                                            span { class: "runner-req-folder", "{fp} / " }
                                                                        }
                                                                        "{req.name}"
                                                                    }
                                                                    if has_pre {
                                                                        span { class: "runner-mini-tag", "pre" }
                                                                    }
                                                                    if has_tests {
                                                                        span { class: "runner-mini-tag test", "tests" }
                                                                    }
                                                                    div { class: "runner-row-actions",
                                                                        button {
                                                                            class: "runner-row-btn",
                                                                            r#type: "button",
                                                                            title: "Move up",
                                                                            disabled: sel_pos == 0,
                                                                            onclick: move_up,
                                                                            super::icons::ActionIcon { name: "arrow-up", size: 13 }
                                                                        }
                                                                        button {
                                                                            class: "runner-row-btn",
                                                                            r#type: "button",
                                                                            title: "Move down",
                                                                            disabled: sel_pos + 1 >= sel_len,
                                                                            onclick: move_dn,
                                                                            super::icons::ActionIcon { name: "arrow-down", size: 13 }
                                                                        }
                                                                        button {
                                                                            class: "runner-row-btn",
                                                                            r#type: "button",
                                                                            title: "Remove from queue",
                                                                            onclick: move |evt| {
                                                                                evt.stop_propagation();
                                                                                let mut set = excluded_ids();
                                                                                set.insert(rid);
                                                                                excluded_ids.set(set);
                                                                            },
                                                                            super::icons::ActionIcon { name: "close", size: 13 }
                                                                        }
                                                                        button {
                                                                            class: "runner-row-btn",
                                                                            r#type: "button",
                                                                            title: "Open request in workbench",
                                                                            onclick: move |evt| {
                                                                                evt.stop_propagation();
                                                                                on_event.call(RunnerEvent::OpenRequest {
                                                                                    collection_id: cur_col_id,
                                                                                    request_id: rid,
                                                                                });
                                                                            },
                                                                            super::icons::ActionIcon { name: "arrow-up-right", size: 13 }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        // RIGHT COLUMN: All available requests grouped by folder
                                        div { class: "runner-dual-col",
                                            div { class: "runner-dual-col-head",
                                                span { "All Requests ({q_len})" }
                                                span { class: "hint", "Click to include" }
                                            }
                                            div {
                                                class: "runner-req-checklist",
                                                onscroll: move |evt: Event<ScrollData>| {
                                                    if q_len <= 100 {
                                                        return;
                                                    }
                                                    let row = (evt.data().scroll_top() / 30.0) as usize;
                                                    let bucket = (row / 30) * 30;
                                                    if queue_scroll_row() != bucket {
                                                        queue_scroll_row.set(bucket);
                                                    }
                                                },
                                                if displayed_queue.is_empty() {
                                                    div { class: "runner-queue-empty", "No matching requests in scope." }
                                                } else {
                                                    {
                                                        let slice: Vec<_> = displayed_queue.into_iter().skip(q_start).take(q_end - q_start).collect();
                                                        let mut prev_fp: Option<String> = None;
                                                        rsx! {
                                                            if top_pad > 0 {
                                                                div { style: "height: {top_pad}px; flex-shrink: 0;" }
                                                            }
                                                            for (pos, fp, req) in slice {
                                                                {
                                                                    let show_folder_header = !fp.is_empty() && prev_fp.as_deref() != Some(fp.as_str());
                                                                    prev_fp = Some(fp.clone());
                                                                    let f_ids = folder_req_ids.get(&fp).cloned().unwrap_or_default();
                                                                    let f_total = f_ids.len();
                                                                    let excl_now = excluded_ids();
                                                                    let f_checked_count = f_ids.iter().filter(|id| !excl_now.contains(id)).count();
                                                                    let f_all_checked = f_total > 0 && f_checked_count == f_total;
                                                                    let f_ids_toggle = f_ids;
                                                                    let rid = req.id;
                                                                    let checked = !excluded_ids().contains(&rid);
                                                                    let badge = if req.protocol == RequestProtocol::Http {
                                                                        req.method.as_str()
                                                                    } else {
                                                                        req.protocol.badge_label()
                                                                    };
                                                                    let m_cls = method_badge_class(badge);
                                                                    let has_tests = !req.test_script.trim().is_empty();
                                                                    let has_pre = !req.pre_request_script.trim().is_empty();
                                                                    let row_cls = if checked {
                                                                        "runner-req-row"
                                                                    } else {
                                                                        "runner-req-row is-dim"
                                                                    };
                                                                    let cur_col_id = sel_col().unwrap_or_default();
                                                                    rsx! {
                                                                        Fragment {
                                                                            key: "all-{rid}-{pos}",
                                                                            if show_folder_header {
                                                                                div {
                                                                                    class: "runner-folder-row",
                                                                                    style: "display: flex; align-items: center; gap: 6px; padding: 4px 8px; margin-top: 4px; border-bottom: 1px solid var(--border); font-weight: 600; font-size: 12px; opacity: 0.9;",
                                                                                    input {
                                                                                        r#type: "checkbox",
                                                                                        checked: f_all_checked,
                                                                                        onclick: move |evt| evt.stop_propagation(),
                                                                                        onchange: move |_| {
                                                                                            let mut set = excluded_ids();
                                                                                            if f_all_checked {
                                                                                                for id in &f_ids_toggle {
                                                                                                    set.insert(*id);
                                                                                                }
                                                                                            } else {
                                                                                                for id in &f_ids_toggle {
                                                                                                    set.remove(id);
                                                                                                }
                                                                                            }
                                                                                            excluded_ids.set(set);
                                                                                        }
                                                                                    }
                                                                                    span { class: "tree-icon tree-icon-folder", aria_hidden: "true" }
                                                                                    span { "{fp}" }
                                                                                    span { class: "hint", style: "margin-left: auto; font-weight: 400;", "{f_checked_count}/{f_total}" }
                                                                                }
                                                                            }
                                                                            div {
                                                                                class: "{row_cls}",
                                                                                style: "cursor: pointer;",
                                                                                onclick: move |_| {
                                                                                    let mut set = excluded_ids();
                                                                                    if !set.remove(&rid) {
                                                                                        set.insert(rid);
                                                                                    }
                                                                                    excluded_ids.set(set);
                                                                                },
                                                                                input {
                                                                                    r#type: "checkbox",
                                                                                    checked,
                                                                                    onclick: move |evt| evt.stop_propagation(),
                                                                                    onchange: move |evt| {
                                                                                        let mut set = excluded_ids();
                                                                                        if evt.checked() {
                                                                                            set.remove(&rid);
                                                                                        } else {
                                                                                            set.insert(rid);
                                                                                        }
                                                                                        excluded_ids.set(set);
                                                                                    }
                                                                                }
                                                                                span { class: "method-badge method-{m_cls}", "{badge}" }
                                                                                span { class: "runner-req-label", "{req.name}" }
                                                                                if has_pre {
                                                                                    span { class: "runner-mini-tag", "pre" }
                                                                                }
                                                                                if has_tests {
                                                                                    span { class: "runner-mini-tag test", "tests" }
                                                                                }
                                                                                div { class: "runner-row-actions",
                                                                                    button {
                                                                                        class: "runner-row-btn",
                                                                                        r#type: "button",
                                                                                        title: "Open request in workbench",
                                                                                        onclick: move |evt| {
                                                                                            evt.stop_propagation();
                                                                                            on_event.call(RunnerEvent::OpenRequest {
                                                                                                collection_id: cur_col_id,
                                                                                                request_id: rid,
                                                                                            });
                                                                                        },
                                                                                        super::icons::ActionIcon { name: "arrow-up-right", size: 13 }
                                                                                    }
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if bot_pad > 0 {
                                                                div { style: "height: {bot_pad}px; flex-shrink: 0;" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        } else if running && report.is_none() {
                            div { class: "runner-running-state",
                                {
                                    let snap = progress.clone().unwrap_or_default();
                                    let recent = snap.recent;
                                    let tot = if snap.total > 0 {
                                        snap.total
                                    } else {
                                        selected_ids.len().saturating_mul(iterations())
                                    };
                                    // No percentage: setNextRequest loops make the remaining count unknowable.
                                    let step = snap.position;
                                    let runs = snap.completed;
                                    let pct = if tot > 0 {
                                        (step.saturating_sub(1) as f64 / tot as f64) * 100.0
                                    } else {
                                        0.0
                                    };
                                    let cur = if snap.current_label.is_empty() {
                                        format!(
                                            "Executing {} request(s) × {} iteration(s)…",
                                            selected_ids.len(),
                                            iterations()
                                        )
                                    } else {
                                        snap.current_label
                                    };
                                    rsx! {
                                        div { class: "loading-row",
                                            Spinner {}
                                            span { class: "loading-text",
                                                "Step {step} / {tot} · {runs} request(s) run"
                                            }
                                            if snap.passed > 0 || snap.failed > 0 {
                                                span { class: "runner-assert-pill ok", "✓ {snap.passed}" }
                                                if snap.failed > 0 {
                                                    span { class: "runner-assert-pill fail", "✕ {snap.failed}" }
                                                }
                                            }
                                        }
                                        div { class: "runner-detail-url", "{cur}" }
                                        div { class: "runner-progress-track", style: "max-width: 480px;",
                                            div {
                                                class: "runner-progress-pass",
                                                style: "width: {pct:.1}%;",
                                            }
                                        }
                                        if recent.is_empty() {
                                            SkeletonBars { n: 5 }
                                        } else {
                                            div { class: "runner-results-list",
                                                for r in recent {
                                                    div {
                                                        key: "live-{r.seq}",
                                                        class: if r.passed { "runner-result-item is-pass" } else { "runner-result-item is-fail" },
                                                        div {
                                                            class: "runner-result-summary",
                                                            style: "cursor: default;",
                                                            span { class: "runner-iter-pill", "#{r.iteration}" }
                                                            span {
                                                                class: if r.passed { "status-chip status-ok" } else { "status-chip status-err" },
                                                                "{outcome_label(r.passed, r.error.is_some())}"
                                                            }
                                                            span { class: "method-badge method-{method_badge_class(&r.method)}", "{r.method}" }
                                                            div { class: "runner-result-title",
                                                                if !r.folder_path.is_empty() {
                                                                    span { class: "runner-req-folder", "{r.folder_path} / " }
                                                                }
                                                                span { class: "runner-result-name", "{r.name}" }
                                                            }
                                                            if r.tests_total > 0 {
                                                                span {
                                                                    class: if r.tests_passed == r.tests_total { "runner-assert-pill ok" } else { "runner-assert-pill fail" },
                                                                    "{r.tests_passed}/{r.tests_total} tests"
                                                                }
                                                            }
                                                            span { class: "runner-result-status",
                                                                if let Some(s) = r.status {
                                                                    "{s}"
                                                                } else if r.error.is_some() {
                                                                    "ERR"
                                                                } else {
                                                                    "—"
                                                                }
                                                            }
                                                            span { class: "runner-result-time",
                                                                if let Some(ms) = r.elapsed_ms {
                                                                    "{ms} ms"
                                                                } else {
                                                                    "—"
                                                                }
                                                            }
                                                        }
                                                        if let Some(err) = &r.error {
                                                            div { class: "runner-detail-error", "{err}" }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        } else if let Some(rep) = report.as_ref() {
                            {
                                let all_vis_for_retry = ordered_ids.clone();
                                let col_for_open = sel_col().unwrap_or_default();
                                let s_env = sel_env();
                                let iters = iterations();
                                let del = delay_ms();
                                let timeout = timeout_ms();
                                let df = data_file();
                                let stop_e = stop_on_error();
                                let pers_v = persist_vars();
                                rsx! {
                                    RunnerResultsView {
                                        collection_name: col_name.clone(),
                                        report: rep.clone(),
                                        on_retry_failed: Some(EventHandler::new(move |failed_ids: Vec<Uuid>| {
                                            let failed_set: HashSet<Uuid> = failed_ids.iter().copied().collect();
                                            let excl: HashSet<Uuid> = all_vis_for_retry
                                                .iter()
                                                .copied()
                                                .filter(|id| !failed_set.contains(id))
                                                .collect();
                                            excluded_ids.set(excl);
                                            if let Some(id) = sel_col() {
                                                on_event.call(RunnerEvent::Run {
                                                    collection_id: id,
                                                    selected_request_ids: failed_ids,
                                                    environment_id: s_env,
                                                    iterations: iters,
                                                    delay_ms: del,
                                                    timeout_ms: timeout,
                                                    data_file: df.clone(),
                                                    stop_on_error: stop_e,
                                                    persist_vars: pers_v,
                                                });
                                            }
                                        })),
                                        on_open_request: Some(EventHandler::new(move |rid: Uuid| {
                                            on_event.call(RunnerEvent::OpenRequest {
                                                collection_id: col_for_open,
                                                request_id: rid,
                                            });
                                        })),
                                    }
                                }
                            }
                        } else {
                            EmptyState {
                                class: "runner-empty-state".to_string(),
                                icon: "play",
                                title: "Ready to run collection".to_string(),
                                description: "Drag rows or use ↑/↓ on the left to customize execution order. Pick scope, data files, and presets (GET Only / Has Tests), then click ▶ Run.".to_string(),
                            }
                        }
                    }
                    }
                }
            }
        }
    }
}

/// "36 runs of 17 request(s) (19 via setNextRequest)." when scripts re-ran requests.
fn run_summary(results: &[crate::runtime::runner::RunnerItemResult]) -> String {
    let total = results.len();
    let planned: HashSet<(usize, Uuid)> = results.iter().map(|r| (r.iteration, r.request_id)).collect();
    let requests: HashSet<Uuid> = results.iter().map(|r| r.request_id).collect();
    let reruns = total - planned.len();
    if reruns == 0 {
        format!("{total} request(s) run.")
    } else {
        format!("{total} runs of {} request(s) ({reruns} via setNextRequest).", requests.len())
    }
}

/// ERROR: the request or one of its scripts broke; FAIL: it ran but did not pass.
fn outcome_label(passed: bool, has_error: bool) -> &'static str {
    match (passed, has_error) {
        (true, _) => "PASS",
        (false, true) => "ERROR",
        (false, false) => "FAIL",
    }
}

#[component]
pub fn RunnerResultsView(
    collection_name: String,
    report: RunnerReport,
    #[props(default)] on_retry_failed: Option<EventHandler<Vec<Uuid>>>,
    #[props(default)] on_open_request: Option<EventHandler<Uuid>>,
) -> Element {
    let mut filter = use_signal(|| ResultFilter::All);
    let mut iter_filter = use_signal(|| 0usize); // 0 = All iterations
    let mut result_search = use_signal(String::new);
    let mut expanded_rows = use_signal(HashSet::<usize>::new);
    let mut copied_md = use_signal(|| false);

    let total = report.results.len();
    let passed = report.passed_count();
    let failed = report.failed_count();
    let pass_pct = if total > 0 {
        (passed as f64 / total as f64) * 100.0
    } else {
        0.0
    };
    let total_asserts = report.total_assertions();
    let passed_asserts = report.passed_assertions();
    let total_ms = report.total_duration_ms();
    let avg_ms = report.avg_duration_ms();
    let p95_ms = report.p95_duration_ms();
    let slowest = report
        .max_duration_ms()
        .map(|(ms, n)| (ms, n.to_string()));
    let max_iter = report.results.iter().map(|r| r.iteration).max().unwrap_or(1);

    // Unique failed request IDs for Re-run Failed
    let mut failed_req_ids: Vec<Uuid> = Vec::new();
    for r in &report.results {
        if !r.passed && !failed_req_ids.contains(&r.request_id) {
            failed_req_ids.push(r.request_id);
        }
    }

    let r_search_low = result_search().trim().to_ascii_lowercase();
    let filtered_results: Vec<(usize, &RunnerItemResult)> = report
        .results
        .iter()
        .enumerate()
        .filter(|(_, r)| match filter() {
            ResultFilter::All => true,
            ResultFilter::Passed => r.passed,
            ResultFilter::Failed => !r.passed,
        })
        .filter(|(_, r)| iter_filter() == 0 || r.iteration == iter_filter())
        .filter(|(_, r)| {
            r_search_low.is_empty()
                || r.name.to_ascii_lowercase().contains(&r_search_low)
                || r.folder_path.to_ascii_lowercase().contains(&r_search_low)
                || r.url.to_ascii_lowercase().contains(&r_search_low)
                || r.method.to_ascii_lowercase().contains(&r_search_low)
                || r.status
                    .is_some_and(|s| s.to_string().contains(&r_search_low))
        })
        .collect();

    let rep_xml = report.clone();
    let col_xml = collection_name.clone();
    let rep_html = report.clone();
    let col_html = collection_name.clone();
    let rep_json = report.clone();
    let col_json = collection_name.clone();
    let rep_md = report.clone();
    let col_md = collection_name.clone();

    rsx! {
        div { class: "runner-results-view",
            // Completed vs. stopped early
            if let Some(reason) = &report.stopped {
                div { class: "runner-outcome is-stopped", role: "status",
                    strong { "⏹ Run stopped early" }
                    span { "{reason}. Results below cover only the {total} request(s) that finished." }
                }
            } else {
                div { class: "runner-outcome is-done", role: "status",
                    strong { "✓ Run completed" }
                    span { "{run_summary(&report.results)}" }
                }
            }

            // Standout KPI Cards Grid
            div { class: "runner-kpi-grid",
                div { class: "runner-kpi-card is-rate",
                    div { class: "runner-rate-head",
                        span { class: "runner-kpi-label", "Pass Rate" }
                        span { class: if failed == 0 { "runner-kpi-val is-ok" } else { "runner-kpi-val is-err" }, "{pass_pct:.0}%" }
                    }
                    div { class: "runner-rate-bar",
                        if passed > 0 {
                            span { class: "runner-rate-seg is-pass", style: "flex-grow: {passed}", "{passed} passed" }
                        }
                        if failed > 0 {
                            span { class: "runner-rate-seg is-fail", style: "flex-grow: {failed}", "{failed} failed" }
                        }
                    }
                }
                div { class: "runner-kpi-card",
                    span { class: "runner-kpi-label", "Assertions" }
                    span { class: "runner-kpi-val", "{passed_asserts}/{total_asserts}" }
                    span { class: "runner-kpi-sub",
                        if total_asserts == 0 {
                            "No test scripts"
                        } else if passed_asserts == total_asserts {
                            "All assertions passing"
                        } else {
                            "{total_asserts.saturating_sub(passed_asserts)} assertion(s) failed"
                        }
                    }
                }
                div { class: "runner-kpi-card",
                    span { class: "runner-kpi-label", "Latency (Avg / P95)" }
                    span { class: "runner-kpi-val", "{avg_ms} / {p95_ms} ms" }
                    span { class: "runner-kpi-sub", "Total network time: {total_ms} ms" }
                }
                if let Some((slow_ms, slow_name)) = slowest {
                    div { class: "runner-kpi-card",
                        span { class: "runner-kpi-label", "Slowest Endpoint" }
                        span { class: "runner-kpi-val", "{slow_ms} ms" }
                        span { class: "runner-kpi-sub runner-kpi-truncate", title: "{slow_name}", "{slow_name}" }
                    }
                }
            }

            // Progress Bar
            div { class: "runner-progress-track",
                div {
                    class: "runner-progress-pass",
                    style: "width: {pass_pct:.1}%;",
                }
            }

            // Controls, Retry Failed, Search & Export Toolbar
            div { class: "runner-results-header",
                div { class: "runner-filter-bar",
                    button {
                        class: if filter() == ResultFilter::All { "runner-filter-btn active" } else { "runner-filter-btn" },
                        r#type: "button",
                        onclick: move |_| filter.set(ResultFilter::All),
                        "All ({total})"
                    }
                    button {
                        class: if filter() == ResultFilter::Passed { "runner-filter-btn active pass" } else { "runner-filter-btn" },
                        r#type: "button",
                        onclick: move |_| filter.set(ResultFilter::Passed),
                        "Passed ({passed})"
                    }
                    button {
                        class: if filter() == ResultFilter::Failed { "runner-filter-btn active fail" } else { "runner-filter-btn" },
                        r#type: "button",
                        onclick: move |_| filter.set(ResultFilter::Failed),
                        "Failed ({failed})"
                    }
                    if max_iter > 1 {
                        SelectMenu {
                            class: "runner-iter-select".to_string(),
                            aria_label: "Iteration".to_string(),
                            value: iter_filter().to_string(),
                            on_change: move |v: String| iter_filter.set(v.parse().unwrap_or(0)),
                            options: std::iter::once(SelectOption::new("0", format!("All Iters ({max_iter})")))
                                .chain((1..=max_iter).map(|n| SelectOption::new(n.to_string(), format!("Iter #{n}"))))
                                .collect::<Vec<_>>(),
                        }
                    }
                    input {
                        class: "runner-results-search",
                        r#type: "text",
                        placeholder: "Filter results…",
                        value: "{result_search()}",
                        oninput: move |evt| result_search.set(evt.value()),
                    }
                }
                div { class: "runner-export-actions",
                    if !failed_req_ids.is_empty() {
                        if let Some(retry_cb) = on_retry_failed {
                            button {
                                class: "btn btn-sm runner-retry-btn",
                                r#type: "button",
                                title: "Re-run only the failed requests",
                                onclick: {
                                    let ids = failed_req_ids.clone();
                                    move |_| retry_cb.call(ids.clone())
                                },
                                "↻ Re-run Failed ({failed_req_ids.len()})"
                            }
                        }
                    }
                    button {
                        class: "btn btn-sm btn-ghost",
                        r#type: "button",
                        title: "Copy Markdown summary for PR / Slack",
                        onclick: move |_| {
                            let md = format_markdown_summary(&col_md, &rep_md);
                            crate::ui::copy_to_clipboard(&md);
                            copied_md.set(true);
                        },
                        if copied_md() { "✓ Copied MD" } else { "Copy MD" }
                    }
                    button {
                        class: "btn btn-sm btn-ghost",
                        r#type: "button",
                        title: "Export structured JSON report",
                        onclick: move |_| {
                            let payload = serde_json::json!({
                                "collection": col_json,
                                "passed": rep_json.passed_count(),
                                "failed": rep_json.failed_count(),
                                "completed": rep_json.stopped.is_none(),
                                "stopped_reason": rep_json.stopped,
                                "avg_ms": rep_json.avg_duration_ms(),
                                "p95_ms": rep_json.p95_duration_ms(),
                                "results": rep_json.results,
                            });
                            let raw = serde_json::to_string_pretty(&payload).unwrap_or_default();
                            let slug = col_json.to_lowercase().replace(' ', "_");
                            spawn(async move {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("Export JSON Runner Report")
                                    .set_file_name(format!("{slug}_report.json"))
                                    .add_filter("JSON", &["json"])
                                    .save_file()
                                {
                                    let _ = std::fs::write(path, raw);
                                }
                            });
                        },
                        "JSON…"
                    }
                    button {
                        class: "btn btn-sm btn-ghost",
                        r#type: "button",
                        title: "Export runner report as JUnit XML for CI/CD",
                        onclick: move |_| {
                            let xml = to_junit_xml(&col_xml, &rep_xml);
                            let slug = col_xml.to_lowercase().replace(' ', "_");
                            spawn(async move {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("Export JUnit XML Report")
                                    .set_file_name(format!("{slug}_junit.xml"))
                                    .add_filter("XML", &["xml"])
                                    .save_file()
                                {
                                    let _ = std::fs::write(path, xml);
                                }
                            });
                        },
                        "JUnit XML…"
                    }
                    button {
                        class: "btn btn-sm btn-ghost",
                        r#type: "button",
                        title: "Export runner report as self-contained HTML",
                        onclick: move |_| {
                            let html = to_html(&col_html, &rep_html);
                            let slug = col_html.to_lowercase().replace(' ', "_");
                            spawn(async move {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("Export HTML Report")
                                    .set_file_name(format!("{slug}_report.html"))
                                    .add_filter("HTML", &["html"])
                                    .save_file()
                                {
                                    let _ = std::fs::write(path, html);
                                }
                            });
                        },
                        "HTML…"
                    }
                }
            }

            // Expandable Result Rows
            div { class: "runner-results-list",
                if filtered_results.is_empty() {
                    div { class: "runner-queue-empty", "No matching results for this filter." }
                } else {
                    for (idx, r) in filtered_results {
                        {
                            let is_open = expanded_rows().contains(&idx);
                            let m_cls = method_badge_class(&r.method);
                            let r_assert_total = r.test_results.len();
                            let r_assert_pass = r.test_results.iter().filter(|t| t.passed).count();
                            let rid = r.request_id;
                            rsx! {
                                div {
                                    key: "res-{idx}-{r.iteration}",
                                    class: if r.passed { "runner-result-item is-pass" } else { "runner-result-item is-fail" },
                                    div {
                                        class: "runner-result-summary",
                                        onclick: move |_| {
                                            let mut set = expanded_rows();
                                            if set.contains(&idx) {
                                                set.remove(&idx);
                                            } else {
                                                set.insert(idx);
                                            }
                                            expanded_rows.set(set);
                                        },
                                        span { class: "runner-chevron",
                                            if is_open {
                                                super::icons::ActionIcon { name: "chevron-down", size: 14 }
                                            } else {
                                                super::icons::ActionIcon { name: "chevron-right", size: 14 }
                                            }
                                        }
                                        span { class: "runner-iter-pill", "#{r.iteration}" }
                                        span {
                                            class: if r.passed { "status-chip status-ok" } else { "status-chip status-err" },
                                            "{outcome_label(r.passed, r.error.is_some())}"
                                        }
                                        span { class: "method-badge method-{m_cls}", "{r.method}" }
                                        div { class: "runner-result-title",
                                            if !r.folder_path.is_empty() {
                                                span { class: "runner-req-folder", "{r.folder_path} / " }
                                            }
                                            span { class: "runner-result-name", "{r.name}" }
                                        }
                                        if r_assert_total > 0 {
                                            span {
                                                class: if r_assert_pass == r_assert_total { "runner-assert-pill ok" } else { "runner-assert-pill fail" },
                                                "{r_assert_pass}/{r_assert_total} tests"
                                            }
                                        }
                                        span { class: "runner-result-status",
                                            if let Some(s) = r.status {
                                                "{s}"
                                            } else if r.error.is_some() {
                                                "ERR"
                                            } else {
                                                "—"
                                            }
                                        }
                                        span { class: "runner-result-time",
                                            if let Some(ms) = r.elapsed_ms {
                                                "{ms} ms"
                                            } else {
                                                "—"
                                            }
                                        }
                                    }

                                    if is_open {
                                        div { class: "runner-result-details",
                                            div { class: "runner-detail-top",
                                                div { class: "runner-detail-url", "{r.url}" }
                                                if let Some(open_cb) = on_open_request {
                                                    button {
                                                        class: "btn btn-sm btn-ghost",
                                                        r#type: "button",
                                                        onclick: move |_| open_cb.call(rid),
                                                        "↗ Open in Workbench"
                                                    }
                                                }
                                            }
                                            if let Some(err) = &r.error {
                                                div { class: "runner-detail-error", "{err}" }
                                            }
                                            if !r.test_results.is_empty() {
                                                div { class: "runner-assertion-list",
                                                    for (ti, t) in r.test_results.iter().enumerate() {
                                                        div {
                                                            key: "t-{idx}-{ti}",
                                                            class: if t.passed { "runner-assertion-row ok" } else { "runner-assertion-row fail" },
                                                            span { class: "runner-assertion-icon", if t.passed { "✓" } else { "✗" } }
                                                            span { class: "runner-assertion-name", "{t.name}" }
                                                            if !t.passed && !t.message.is_empty() {
                                                                span { class: "runner-assertion-msg", "— {t.message}" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            if !r.request_body.is_empty() {
                                                details { class: "runner-preview-details",
                                                    summary { "Request Body" }
                                                    pre { class: "runner-preview-body", "{r.request_body}" }
                                                }
                                            }
                                            if !r.response_headers.is_empty() {
                                                details { class: "runner-preview-details",
                                                    summary { "Response Headers ({r.response_headers.len()})" }
                                                    div { class: "runner-headers-kv",
                                                        for (hi, (hk, hv)) in r.response_headers.iter().enumerate() {
                                                            div { key: "hdr-{idx}-{hi}", class: "runner-hdr-row",
                                                                span { class: "runner-hdr-k", "{hk}" }
                                                                span { class: "runner-hdr-v", "{hv}" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            if !r.response_preview.is_empty() {
                                                details { class: "runner-preview-details",
                                                    summary { "Response Preview" }
                                                    pre { class: "runner-preview-body", "{r.response_preview}" }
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

            if !report.console.is_empty() {
                details { class: "runner-console-details",
                    summary { "Console Output ({report.console.len()} lines)" }
                    pre { class: "response-body runner-console", "{report.console_text()}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_scope_covers_subtrees_not_name_prefixes() {
        assert!(path_within("Todos", "Todos"));
        assert!(path_within("Todos/Read", "Todos"));
        assert!(!path_within("Todos-Auth", "Todos"));
        assert!(!path_within("", "Todos"));

        let mut scope = Vec::new();
        toggle_folder(&mut scope, "Todos/Read");
        toggle_folder(&mut scope, "Users");
        toggle_folder(&mut scope, "Todos");
        assert_eq!(scope, ["Users", "Todos"]);
        toggle_folder(&mut scope, "Users");
        assert_eq!(scope, ["Todos"]);
    }

    #[test]
    fn folder_tree_rows_and_guides() {
        use crate::core::collection::Folder;
        // A > (A1 > A1a, A2), B
        let mut a1 = Folder::new("A1");
        a1.items.push(CollectionItem::Folder(Folder::new("A1a")));
        let mut a = Folder::new("A");
        a.items.push(CollectionItem::Folder(a1));
        a.items.push(CollectionItem::Folder(Folder::new("A2")));
        let items = [CollectionItem::Folder(a), CollectionItem::Folder(Folder::new("B"))];
        let mut rows = Vec::new();
        collect_folder_rows(&items, "", 0, &mut rows);

        let got: Vec<_> = rows.iter().map(|r| (r.path.as_str(), r.depth, r.has_children)).collect();
        assert_eq!(
            got,
            [("A", 0, true), ("A/A1", 1, true), ("A/A1/A1a", 2, false), ("A/A2", 1, false), ("B", 0, false)]
        );
        assert!(guide_continues(&rows, 1, 0)); // A1 -> A2
        assert!(guide_continues(&rows, 2, 0)); // passes A1a on its way to A2
        assert!(!guide_continues(&rows, 2, 1)); // A1a is the last child of A1
        assert!(!guide_continues(&rows, 3, 0)); // A2 is the last child of A
    }

    #[test]
    fn data_text_check_reports_unusable_input() {
        assert_eq!(check_data_text(DATA_FILE_TEMPLATE).unwrap().len(), 2);
        assert_eq!(check_data_text(r#"[{"a":1},{"a":2}]"#).unwrap()[1]["a"], "2");
        for bad in ["", "only,header\n", "[]", "[1,2]", r#"{"a":1}"#, r#"[{"a":1"#] {
            assert!(check_data_text(bad).is_err(), "{bad:?}");
        }
    }
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    use crate::runtime::runner::RunnerItemResult;

    fn item(request_id: Uuid, iteration: usize) -> RunnerItemResult {
        RunnerItemResult {
            request_id,
            name: String::new(),
            folder_path: String::new(),
            method: "GET".into(),
            url: String::new(),
            status: Some(200),
            elapsed_ms: None,
            passed: true,
            error: None,
            test_results: Vec::new(),
            response_headers: Vec::new(),
            request_body: String::new(),
            response_preview: String::new(),
            iteration,
        }
    }

    #[test]
    fn summary_counts_reruns() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(run_summary(&[item(a, 1), item(b, 1), item(a, 2)]), "3 request(s) run.");
        assert_eq!(
            run_summary(&[item(a, 1), item(b, 1), item(a, 1), item(a, 1)]),
            "4 runs of 2 request(s) (2 via setNextRequest)."
        );
    }
}
