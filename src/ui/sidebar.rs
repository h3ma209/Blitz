use std::collections::HashSet;

use dioxus::prelude::*;

use super::DismissBackdrop;
use uuid::Uuid;

use crate::core::{
    ancestor_ids_for_request, ancestor_ids_for_tree_node, collapsed_except_expanded,
    collection_spec_drift, filter_tree_rows, flatten_collections_filtered,
    flatten_collections_searchable, is_internal_mcp_test_collection, paste_target_parent_id,
    search_highlight_term, Collection,
    CollectionSortMode, HistoryEntry, HttpMethod, RequestProtocol, TreeRowKind,
};

use super::sidebar_shortcuts::{
    label_copy, label_cut, label_delete, label_duplicate, label_open, label_paste, label_rename,
    tree_key_action, CtxMenuItem, TreeKeyAction,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarAction {
    SelectRequest,
    SelectCollection,
    ToggleExpand,
    NewCollection,
    NewFolder,
    NewRequest,
    Rename,
    Delete,
    Duplicate,
    Favorite,
    Sort,
    MoveItem,
    BatchDelete,
    BatchMove,
    BatchDuplicate,
    CopyId,
    Copy,
    Cut,
    Paste,
    OpenHistory,
    SaveHistoryToCollection,
    SaveHistoryAsExample,
    ImportCollection,
    ExportCollection,
    ExportStaticDoc,
    ExportSwaggerDoc,
    ToggleHistoryCollapse,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SidebarEvent {
    pub action: SidebarAction,
    pub id: Option<Uuid>,
    pub ids: Vec<Uuid>,
    pub collection_id: Option<Uuid>,
    /// Drop target (collection or folder) for [`SidebarAction::MoveItem`] or [`SidebarAction::BatchMove`].
    pub target_id: Option<Uuid>,
    /// New name for [`SidebarAction::Rename`] (set on Enter confirm).
    pub name: Option<String>,
    /// Sorting variation for [`SidebarAction::Sort`].
    pub sort_mode: Option<CollectionSortMode>,
}

impl SidebarEvent {
    fn new(action: SidebarAction, id: Option<Uuid>, collection_id: Option<Uuid>) -> Self {
        Self {
            action,
            id,
            ids: id.map(|i| vec![i]).unwrap_or_default(),
            collection_id,
            target_id: None,
            name: None,
            sort_mode: None,
        }
    }

    pub fn sort(
        mode: CollectionSortMode,
        target_parent_id: Option<Uuid>,
        collection_id: Option<Uuid>,
    ) -> Self {
        Self {
            action: SidebarAction::Sort,
            id: target_parent_id,
            ids: target_parent_id.map(|i| vec![i]).unwrap_or_default(),
            collection_id,
            target_id: None,
            name: None,
            sort_mode: Some(mode),
        }
    }

    pub fn batch(action: SidebarAction, ids: Vec<Uuid>, target_id: Option<Uuid>) -> Self {
        Self {
            action,
            id: ids.first().copied(),
            ids,
            collection_id: None,
            target_id,
            name: None,
            sort_mode: None,
        }
    }

    fn rename(id: Uuid, collection_id: Uuid, name: String) -> Self {
        Self {
            action: SidebarAction::Rename,
            id: Some(id),
            ids: vec![id],
            collection_id: Some(collection_id),
            target_id: None,
            name: Some(name),
            sort_mode: None,
        }
    }
}

#[derive(Clone, PartialEq)]
struct TreeSelection {
    id: Uuid,
    collection_id: Uuid,
    kind: TreeRowKind,
}

#[derive(Clone, PartialEq)]
struct ContextMenuState {
    x: f64,
    y: f64,
    kind: TreeRowKind,
    id: Uuid,
    collection_id: Uuid,
}

#[component]
pub fn Sidebar(
    collections: Signal<Vec<Collection>>,
    active_collection_id: Option<Uuid>,
    active_request_id: Option<Uuid>,
    history: Signal<Vec<HistoryEntry>>,
    #[props(default = true)] history_collapsed: bool,
    on_event: EventHandler<SidebarEvent>,
) -> Element {
    // Empty = all folded (Postman-style). Parent remounts via `key=fold_epoch` to refold.
    let mut expanded = use_signal(HashSet::<Uuid>::new);
    let mut dragging = use_signal(|| None::<Uuid>);
    let mut drop_target = use_signal(|| None::<Uuid>);
    let mut ctx_menu = use_signal(|| None::<ContextMenuState>);
    let mut renaming_id = use_signal(|| None::<Uuid>);
    let mut rename_draft = use_signal(String::new);
    let mut search = use_signal(String::new);
    let mut focused_row = use_signal(|| None::<TreeSelection>);
    let mut selected_ids = use_signal(HashSet::<Uuid>::new);
    let mut last_selected_id = use_signal(|| None::<Uuid>);
    let mut last_scrolled_req = use_signal(|| None::<Uuid>);
    let mut tree_scroll_row = use_signal(|| 0usize);
    let mut sort_menu_open = use_signal(|| false);
    let mut active_sort_mode = use_signal(CollectionSortMode::default);

    let rows_memo = use_memo(move || {
        let cols: Vec<Collection> = collections
            .read()
            .iter()
            .filter(|c| !is_internal_mcp_test_collection(&c.name))
            .cloned()
            .collect();
        let query = search();
        if !query.trim().is_empty() {
            // While searching, uncollapse all nodes with empty collapsed set and build search index
            let flat = flatten_collections_searchable(&cols, &HashSet::new());
            filter_tree_rows(flat, &query)
        } else {
            let exp = expanded();
            let collapsed = collapsed_except_expanded(&cols, &exp);
            flatten_collections_filtered(&cols, &collapsed)
        }
    });

    let query_raw = search();
    let query_active = !query_raw.trim().is_empty();
    let total_matches = rows_memo.read().len();
    const MAX_SEARCH_RENDER: usize = 150;
    let truncated_search = query_active && total_matches > MAX_SEARCH_RENDER;
    let rendered_len = if truncated_search {
        MAX_SEARCH_RENDER
    } else {
        total_matches
    };
    // Auto-track and reveal active request (expand ancestor folders/collections and scroll into view)
    // Redirection ONLY happens when switching between request files, NOT when clicking or opening folders/collections.
    let (win_start, win_end) = tree_window(rendered_len, tree_scroll_row());
    use_effect(move || {
        let cur_req = active_request_id;
        if cur_req == last_scrolled_req() {
            return;
        }
        last_scrolled_req.set(cur_req);
        if let Some(req_id) = cur_req {
            if let Some(pos) = rows_memo.peek().iter().position(|r| r.id == req_id) {
                tree_scroll_row.set(pos.saturating_sub(6));
            }
            let ancestors = ancestor_ids_for_request(&collections.peek(), req_id);
            if !ancestors.is_empty() {
                let mut set = expanded.peek().clone();
                let mut changed = false;
                for aid in ancestors {
                    if set.insert(aid) {
                        changed = true;
                    }
                }
                if changed {
                    expanded.set(set);
                }
            }
            // Smoothly scroll active request row into view if needed
            let script = format!(
                r#"
                setTimeout(() => {{
                    const el = document.getElementById("tree-row-" + {id});
                    if (el) {{
                        el.scrollIntoView({{ behavior: 'smooth', block: 'nearest' }});
                    }}
                }}, 30);
                "#,
                id = serde_json::to_string(&req_id.to_string()).unwrap_or_else(|_| "\"\"".into())
            );
            spawn(async move {
                let _ = document::eval(&script).await;
            });
        }
    });

    let empty = collections.read().is_empty() || (query_active && total_matches == 0);
    let highlight_term = search_highlight_term(&query_raw);
    let drifted_cols: HashSet<Uuid> = collections
        .read()
        .iter()
        .filter(|c| collection_spec_drift(c))
        .map(|c| c.id)
        .collect();

    rsx! {
        aside {
            class: "sidebar",
            tabindex: "0",
            onkeydown: move |evt| {
                if evt.key() == Key::Escape {
                    ctx_menu.set(None);
                    if !selected_ids().is_empty() {
                        selected_ids.set(HashSet::new());
                    }
                    if renaming_id().is_some() {
                        renaming_id.set(None);
                        rename_draft.set(String::new());
                    }
                } else if (evt.modifiers().meta() || evt.modifiers().ctrl())
                    && !evt.modifiers().shift()
                    && renaming_id().is_none()
                    && (evt.code() == Code::KeyA
                        || matches!(evt.key(), Key::Character(ref c) if c.eq_ignore_ascii_case("a")))
                {
                    evt.prevent_default();
                    selected_ids.set(rows_memo.read().iter().map(|r| r.id).collect());
                }
            },
            onclick: move |_| {
                ctx_menu.set(None);
                if renaming_id().is_some() {
                    renaming_id.set(None);
                    rename_draft.set(String::new());
                }
            },
            oncontextmenu: move |evt| {
                // Bubbled from chrome / empty area (tree rows stop_propagation).
                evt.prevent_default();
                let coords = evt.client_coordinates();
                ctx_menu.set(Some(ContextMenuState {
                    x: coords.x,
                    y: coords.y,
                    kind: TreeRowKind::Collection,
                    id: Uuid::nil(),
                    collection_id: Uuid::nil(),
                }));
            },

            div {
                class: "sidebar-collections",
                onscroll: move |evt: Event<ScrollData>| {
                    if rendered_len <= TREE_VIRTUAL_THRESHOLD {
                        return;
                    }
                    let row = (evt.data().scroll_top() / TREE_ROW_PX) as usize;
                    let bucket = (row / TREE_BUCKET_STEP) * TREE_BUCKET_STEP;
                    if bucket != tree_scroll_row() {
                        tree_scroll_row.set(bucket);
                    }
                },
            div { class: "sidebar-section-head",
                h3 { class: "type-label", "Collections" }
                div { class: "sidebar-actions",
                    button {
                        class: "btn-icon sidebar-action-pill",
                        title: "Import Postman v2.1 JSON",
                        aria_label: "Import Postman v2.1 JSON",
                        onclick: move |_| on_event.call(SidebarEvent::new(
                            SidebarAction::ImportCollection,
                            None,
                            active_collection_id,
                        )),
                        super::icons::ActionIcon { name: "import", size: 15 }
                    }
                    button {
                        class: "btn-icon sidebar-action-pill",
                        title: "Export active collection",
                        aria_label: "Export active collection",
                        onclick: move |_| on_event.call(SidebarEvent::new(
                            SidebarAction::ExportCollection,
                            None,
                            active_collection_id,
                        )),
                        super::icons::ActionIcon { name: "export", size: 15 }
                    }
                    div { class: "sidebar-sort-wrap",
                        button {
                            class: if sort_menu_open() {
                                "btn-icon sidebar-action-pill is-active"
                            } else {
                                "btn-icon sidebar-action-pill"
                            },
                            title: format!("Sort parents & children ({})", active_sort_mode().label()),
                            aria_label: "Sort options",
                            onclick: move |evt| {
                                evt.stop_propagation();
                                sort_menu_open.set(!sort_menu_open());
                            },
                            super::icons::ActionIcon { name: "sort", size: 15 }
                        }
                        if sort_menu_open() {
                            DismissBackdrop {
                                z_index: 890,
                                on_dismiss: move |_| sort_menu_open.set(false),
                            }
                            div {
                                class: "sidebar-sort-popover",
                                onclick: move |evt| evt.stop_propagation(),
                                div { class: "sidebar-sort-header", "Sort Collections & Children" }
                                for mode in CollectionSortMode::all().iter().copied() {
                                    {
                                        let is_cur = active_sort_mode() == mode;
                                        rsx! {
                                            button {
                                                key: "{mode.label()}",
                                                class: if is_cur { "sidebar-sort-item active" } else { "sidebar-sort-item" },
                                                onclick: move |_| {
                                                    active_sort_mode.set(mode);
                                                    sort_menu_open.set(false);
                                                    on_event.call(SidebarEvent::sort(
                                                        mode,
                                                        None,
                                                        active_collection_id,
                                                    ));
                                                },
                                                div { class: "sidebar-sort-item-top",
                                                    span { class: "sidebar-sort-check", if is_cur { "✓" } else { "" } }
                                                    span { class: "sidebar-sort-item-label", "{mode.label()}" }
                                                }
                                                span { class: "sidebar-sort-item-hint", "{mode.hint()}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    button {
                        class: "btn-icon sidebar-action-pill",
                        title: "New collection",
                        aria_label: "New collection",
                        onclick: move |_| on_event.call(SidebarEvent::new(
                            SidebarAction::NewCollection,
                            None,
                            None,
                        )),
                        super::icons::ActionIcon { name: "add", size: 15 }
                    }
                }
            }
            SidebarSearchInput {
                query_active,
                rows: rows_memo,
                focused_row,
                expanded,
                search,
                tree_scroll_row,
                collections,
                on_search: move |val: String| search.set(val),
                on_event,
            }

            if !selected_ids().is_empty() {
                {
                    let sel_count = selected_ids().len();
                    let sel_ids_del: Vec<Uuid> = selected_ids().into_iter().collect();
                    let sel_ids_dup: Vec<Uuid> = selected_ids().into_iter().collect();
                    let sel_ids_move: Vec<Uuid> = selected_ids().into_iter().collect();
                    let all_row_ids: Vec<Uuid> = rows_memo.read().iter().map(|r| r.id).collect();
                    let all_selected = !all_row_ids.is_empty() && all_row_ids.iter().all(|id| selected_ids().contains(id));
                    rsx! {
                        div { class: "sidebar-multiselect-bar",
                            div { class: "sidebar-multiselect-count",
                                input {
                                    r#type: "checkbox",
                                    class: "tree-checkbox multiselect-master-check",
                                    checked: all_selected,
                                    title: if all_selected { "Deselect all" } else { "Select all" },
                                    onclick: {
                                        let all_row_ids = all_row_ids.clone();
                                        move |evt| {
                                            evt.stop_propagation();
                                            if all_selected {
                                                selected_ids.set(HashSet::new());
                                            } else {
                                                selected_ids.set(all_row_ids.iter().copied().collect());
                                            }
                                        }
                                    },
                                }
                                span { class: "multiselect-badge", "{sel_count}" }
                                span { "selected" }
                            }
                            div { class: "sidebar-multiselect-actions",
                                button {
                                    class: "sidebar-multiselect-btn",
                                    title: if all_selected { "Deselect all items" } else { "Select all visible items (⌘A)" },
                                    onclick: {
                                        let all_row_ids = all_row_ids.clone();
                                        move |evt| {
                                            evt.stop_propagation();
                                            if all_selected {
                                                selected_ids.set(HashSet::new());
                                            } else {
                                                selected_ids.set(all_row_ids.iter().copied().collect());
                                            }
                                        }
                                    },
                                    if all_selected { "Deselect All" } else { "Select All" }
                                }
                                button {
                                    class: "sidebar-multiselect-btn",
                                    title: "Move selected items to a folder or collection",
                                    onclick: move |evt| {
                                        evt.stop_propagation();
                                        on_event.call(SidebarEvent::batch(
                                            SidebarAction::BatchMove,
                                            sel_ids_move.clone(),
                                            None,
                                        ));
                                    },
                                    "Move"
                                }
                                button {
                                    class: "sidebar-multiselect-btn",
                                    title: "Duplicate selected items",
                                    onclick: move |evt| {
                                        evt.stop_propagation();
                                        on_event.call(SidebarEvent::batch(
                                            SidebarAction::BatchDuplicate,
                                            sel_ids_dup.clone(),
                                            None,
                                        ));
                                        selected_ids.set(HashSet::new());
                                    },
                                    "Duplicate"
                                }
                                button {
                                    class: "sidebar-multiselect-btn danger",
                                    title: "Delete selected items",
                                    onclick: move |evt| {
                                        evt.stop_propagation();
                                        on_event.call(SidebarEvent::batch(
                                            SidebarAction::BatchDelete,
                                            sel_ids_del.clone(),
                                            None,
                                        ));
                                        selected_ids.set(HashSet::new());
                                    },
                                    "Delete"
                                }
                                button {
                                    class: "sidebar-multiselect-btn btn-clear",
                                    title: "Clear selection (Esc)",
                                    onclick: move |evt| {
                                        evt.stop_propagation();
                                        selected_ids.set(HashSet::new());
                                    },
                                    super::icons::ActionIcon { name: "close", size: 13 }
                                }
                            }
                        }
                    }
                }
            }

            if empty {
                div {
                    class: "empty-state",
                    oncontextmenu: move |evt| {
                        evt.prevent_default();
                        evt.stop_propagation();
                        let coords = evt.client_coordinates();
                        ctx_menu.set(Some(ContextMenuState {
                            x: coords.x,
                            y: coords.y,
                            kind: TreeRowKind::Collection,
                            id: Uuid::nil(),
                            collection_id: Uuid::nil(),
                        }));
                    },
                    p {
                        if search().trim().is_empty() {
                            "No collections yet."
                        } else {
                            "No items match \"{search}\"."
                        }
                    }
                    if !search().trim().is_empty() {
                        span { class: "tree-search-hint",
                            "Tip: Use folder: or req: to filter (e.g. folder:auth or req:users)"
                        }
                    }
                    button {
                        class: "btn btn-ghost",
                        onclick: move |_| on_event.call(SidebarEvent::new(
                            SidebarAction::NewCollection,
                            None,
                            None,
                        )),
                        "Create collection"
                    }
                }
            } else {
                div {
                    class: if !selected_ids().is_empty() { "tree multi-selecting" } else { "tree" },
                    tabindex: "0",
                    onkeydown: move |evt| {
                        let all_rows = rows_memo.read();
                        if !selected_ids().is_empty() {
                            if let Some(action) = tree_key_action(&evt) {
                                match action {
                                    TreeKeyAction::Delete => {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        let ids: Vec<Uuid> = selected_ids().into_iter().collect();
                                        on_event.call(SidebarEvent::batch(
                                            SidebarAction::BatchDelete,
                                            ids,
                                            None,
                                        ));
                                        selected_ids.set(HashSet::new());
                                        return;
                                    }
                                    TreeKeyAction::Duplicate => {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        let ids: Vec<Uuid> = selected_ids().into_iter().collect();
                                        on_event.call(SidebarEvent::batch(
                                            SidebarAction::BatchDuplicate,
                                            ids,
                                            None,
                                        ));
                                        selected_ids.set(HashSet::new());
                                        return;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        let Some(action) = tree_key_action(&evt) else {
                            return;
                        };
                        evt.prevent_default();
                        evt.stop_propagation();
                        match action {
                            TreeKeyAction::NavDown => {
                                let next_row = if let Some(sel) = focused_row() {
                                    if let Some(pos) = all_rows.iter().position(|r| r.id == sel.id) {
                                        all_rows.get(pos + 1).cloned()
                                    } else {
                                        all_rows.first().cloned()
                                    }
                                } else {
                                    all_rows.first().cloned()
                                };
                                if let Some(row) = next_row {
                                    if let Some(pos) = all_rows.iter().position(|r| r.id == row.id) {
                                        tree_scroll_row.set(pos.saturating_sub(6));
                                    }
                                    focused_row.set(Some(TreeSelection {
                                        id: row.id,
                                        collection_id: row.collection_id,
                                        kind: row.kind,
                                    }));
                                    let rid = row.id;
                                    let script = format!(
                                        r#"setTimeout(() => {{
                                            const el = document.getElementById("tree-row-" + {id});
                                            if (el) el.scrollIntoView({{ behavior: 'smooth', block: 'nearest' }});
                                        }}, 10);"#,
                                        id = serde_json::to_string(&rid.to_string()).unwrap_or_else(|_| "\"\"".into())
                                    );
                                    spawn(async move {
                                        let _ = document::eval(&script).await;
                                    });
                                }
                            }
                            TreeKeyAction::NavUp => {
                                let prev_row = if let Some(sel) = focused_row() {
                                    if let Some(pos) = all_rows.iter().position(|r| r.id == sel.id) {
                                        if pos > 0 {
                                            all_rows.get(pos - 1).cloned()
                                        } else {
                                            None
                                        }
                                    } else {
                                        all_rows.first().cloned()
                                    }
                                } else {
                                    all_rows.first().cloned()
                                };
                                if let Some(row) = prev_row {
                                    if let Some(pos) = all_rows.iter().position(|r| r.id == row.id) {
                                        tree_scroll_row.set(pos.saturating_sub(6));
                                    }
                                    focused_row.set(Some(TreeSelection {
                                        id: row.id,
                                        collection_id: row.collection_id,
                                        kind: row.kind,
                                    }));
                                    let rid = row.id;
                                    let script = format!(
                                        r#"setTimeout(() => {{
                                            const el = document.getElementById("tree-row-" + {id});
                                            if (el) el.scrollIntoView({{ behavior: 'smooth', block: 'nearest' }});
                                        }}, 10);"#,
                                        id = serde_json::to_string(&rid.to_string()).unwrap_or_else(|_| "\"\"".into())
                                    );
                                    spawn(async move {
                                        let _ = document::eval(&script).await;
                                    });
                                }
                            }
                            TreeKeyAction::NavRight => {
                                if let Some(sel) = focused_row() {
                                    if matches!(sel.kind, TreeRowKind::Collection | TreeRowKind::Folder) {
                                        if !expanded().contains(&sel.id) {
                                            let mut set = expanded();
                                            set.insert(sel.id);
                                            expanded.set(set);
                                            on_event.call(SidebarEvent::new(
                                                SidebarAction::ToggleExpand,
                                                Some(sel.id),
                                                Some(sel.collection_id),
                                            ));
                                        } else if let Some(pos) = all_rows.iter().position(|r| r.id == sel.id) {
                                            if let Some(child) = all_rows.get(pos + 1) {
                                                focused_row.set(Some(TreeSelection {
                                                    id: child.id,
                                                    collection_id: child.collection_id,
                                                    kind: child.kind.clone(),
                                                }));
                                            }
                                        }
                                    }
                                }
                            }
                            TreeKeyAction::NavLeft => {
                                if let Some(sel) = focused_row() {
                                    if matches!(sel.kind, TreeRowKind::Collection | TreeRowKind::Folder) && expanded().contains(&sel.id) {
                                        let mut set = expanded();
                                        set.remove(&sel.id);
                                        expanded.set(set);
                                        on_event.call(SidebarEvent::new(
                                            SidebarAction::ToggleExpand,
                                            Some(sel.id),
                                            Some(sel.collection_id),
                                        ));
                                    } else if let Some(parent_id) = paste_target_parent_id(&collections.read(), sel.id) {
                                        if let Some(parent_row) = all_rows.iter().find(|r| r.id == parent_id) {
                                            focused_row.set(Some(TreeSelection {
                                                id: parent_row.id,
                                                collection_id: parent_row.collection_id,
                                                kind: parent_row.kind.clone(),
                                            }));
                                        }
                                    }
                                }
                            }
                            TreeKeyAction::Delete => {
                                if let Some(sel) = focused_row() {
                                    on_event.call(SidebarEvent::new(
                                        SidebarAction::Delete,
                                        Some(sel.id),
                                        Some(sel.collection_id),
                                    ));
                                }
                            }
                            TreeKeyAction::Duplicate => {
                                if let Some(sel) = focused_row() {
                                    on_event.call(SidebarEvent::new(
                                        SidebarAction::Duplicate,
                                        Some(sel.id),
                                        Some(sel.collection_id),
                                    ));
                                }
                            }
                            TreeKeyAction::Copy => {
                                if let Some(sel) = focused_row() {
                                    on_event.call(SidebarEvent::new(
                                        SidebarAction::Copy,
                                        Some(sel.id),
                                        Some(sel.collection_id),
                                    ));
                                }
                            }
                            TreeKeyAction::Cut => {
                                if let Some(sel) = focused_row() {
                                    on_event.call(SidebarEvent::new(
                                        SidebarAction::Cut,
                                        Some(sel.id),
                                        Some(sel.collection_id),
                                    ));
                                }
                            }
                            TreeKeyAction::Paste => {
                                if let Some(sel) = focused_row() {
                                    if let Some(parent) =
                                        paste_target_parent_id(&collections.read(), sel.id)
                                    {
                                        on_event.call(SidebarEvent::new(
                                            SidebarAction::Paste,
                                            Some(parent),
                                            Some(sel.collection_id),
                                        ));
                                    }
                                }
                            }
                            TreeKeyAction::Rename => {
                                if let Some(sel) = focused_row() {
                                    let current = tree_row_name(&collections.read(), sel.id);
                                    renaming_id.set(Some(sel.id));
                                    rename_draft.set(current);
                                }
                            }
                            TreeKeyAction::Open => {
                                if let Some(sel) = focused_row() {
                                    let from_search = !search().trim().is_empty();
                                    if from_search {
                                        reveal_search_selection(
                                            &collections.read(),
                                            &mut expanded,
                                            &mut search,
                                            &mut tree_scroll_row,
                                            sel.id,
                                            &sel.kind,
                                        );
                                    }
                                    if matches!(sel.kind, TreeRowKind::Request { .. }) {
                                        on_event.call(SidebarEvent::new(
                                            SidebarAction::SelectRequest,
                                            Some(sel.id),
                                            Some(sel.collection_id),
                                        ));
                                    } else if matches!(sel.kind, TreeRowKind::Collection) {
                                        if from_search {
                                            on_event.call(SidebarEvent::new(
                                                SidebarAction::SelectCollection,
                                                Some(sel.id),
                                                Some(sel.collection_id),
                                            ));
                                        } else {
                                            let mut set = expanded();
                                            if set.contains(&sel.id) {
                                                set.remove(&sel.id);
                                            } else {
                                                set.insert(sel.id);
                                            }
                                            expanded.set(set);
                                            on_event.call(SidebarEvent::new(
                                                SidebarAction::ToggleExpand,
                                                Some(sel.id),
                                                Some(sel.collection_id),
                                            ));
                                        }
                                    } else if matches!(sel.kind, TreeRowKind::Folder) && !from_search {
                                        let mut set = expanded();
                                        if set.contains(&sel.id) {
                                            set.remove(&sel.id);
                                        } else {
                                            set.insert(sel.id);
                                        }
                                        expanded.set(set);
                                        on_event.call(SidebarEvent::new(
                                            SidebarAction::ToggleExpand,
                                            Some(sel.id),
                                            Some(sel.collection_id),
                                        ));
                                    }
                                }
                            }
                        }
                    },
                    if win_start > 0 {
                        div {
                            aria_hidden: "true",
                            style: "height: {win_start as f64 * TREE_ROW_PX}px; flex: none;",
                        }
                    }
                    {
                        let rows_guard = rows_memo.read();
                        let rendered_slice = &rows_guard[..rendered_len];
                        rsx! {
                            for (idx, row) in rendered_slice
                                .iter()
                                .enumerate()
                                .skip(win_start)
                                .take(win_end.saturating_sub(win_start))
                            {
                                {
                                    let row_id = row.id;
                                    let col_id = row.collection_id;
                                    let depth = row.depth as usize;
                                    let has_following_sibling = rendered_slice
                                        .get(idx + 1)
                                        .map(|next| (next.depth as usize) >= depth)
                                        .unwrap_or(false);
                            let name = row.name.clone();
                            let kind = row.kind.clone();
                            let favorite = row.favorite;
                            let row_icon = row.icon.clone();
                            let row_color = row.icon_color.clone();
                            let is_req = matches!(kind, TreeRowKind::Request { .. });
                            let is_col = matches!(kind, TreeRowKind::Collection);
                            let is_folder = matches!(kind, TreeRowKind::Folder);
                            let row_active = if is_req {
                                active_request_id == Some(row_id)
                            } else if is_col {
                                active_collection_id == Some(row_id) && active_request_id.is_none()
                            } else {
                                false
                            };
                            let is_collapsed = !expanded().contains(&row_id);
                            let is_drop = drop_target() == Some(row_id);
                            let can_drop = is_col || is_folder;
                            let is_renaming = renaming_id() == Some(row_id);
                            let pad = if depth == 0 { 6 } else { 8 + (depth as i64) * 14 };
                            let glyph = if is_folder || is_col {
                                if is_collapsed { "▸" } else { "▾" }
                            } else {
                                glyph_for(&kind)
                            };
                            let spec_drift = is_col && drifted_cols.contains(&row_id);
                            let label = if favorite {
                                format!("★ {name}")
                            } else if spec_drift {
                                format!("{name} • spec")
                            } else {
                                name.clone()
                            };
                            let start_name = name.clone();
                            let kind_for_ctx = kind.clone();
                            let kind_for_click = kind.clone();

                            let is_selected_multi = selected_ids().contains(&row_id);
                            let mut row_class = String::from("tree-row");
                            if row_active {
                                row_class.push_str(" active");
                            }
                            if is_selected_multi {
                                row_class.push_str(" tree-selected-multi");
                            }
                            if is_drop && can_drop {
                                row_class.push_str(" drop-target");
                            }
                            if dragging() == Some(row_id) {
                                row_class.push_str(" dragging");
                            }
                            if focused_row().map(|s| s.id) == Some(row_id) {
                                row_class.push_str(" tree-selected");
                            }

                            rsx! {
                                div {
                                    key: "{row_id}",
                                    id: "tree-row-{row_id}",
                                    class: "{row_class}",
                                    style: "padding-left: {pad}px;",
                                    draggable: if !is_col { "true" } else { "false" },
                                    ondragstart: move |evt| {
                                        if !is_col {
                                            evt.stop_propagation();
                                            dragging.set(Some(row_id));
                                            if !selected_ids().contains(&row_id) {
                                                selected_ids.set(HashSet::from([row_id]));
                                            }
                                            let _ = evt.data.data_transfer().set_data(
                                                "text/plain",
                                                &row_id.to_string(),
                                            );
                                        }
                                    },
                                    ondragend: move |_| {
                                        dragging.set(None);
                                        drop_target.set(None);
                                    },
                                    ondragover: move |evt| {
                                        if can_drop {
                                            if let Some(src) = dragging() {
                                                if src != row_id && !selected_ids().contains(&row_id) {
                                                    evt.prevent_default();
                                                    drop_target.set(Some(row_id));
                                                }
                                            }
                                        }
                                    },
                                    ondragleave: move |_| {
                                        if drop_target() == Some(row_id) {
                                            drop_target.set(None);
                                        }
                                    },
                                    ondrop: move |evt| {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        if can_drop {
                                            if let Some(src) = dragging() {
                                                let sel = selected_ids();
                                                if sel.contains(&src) && sel.len() > 1 {
                                                    let ids: Vec<Uuid> = sel.into_iter().collect();
                                                    on_event.call(SidebarEvent::batch(
                                                        SidebarAction::BatchMove,
                                                        ids,
                                                        Some(row_id),
                                                    ));
                                                    selected_ids.set(HashSet::new());
                                                } else {
                                                    on_event.call(SidebarEvent {
                                                        action: SidebarAction::MoveItem,
                                                        id: Some(src),
                                                        ids: vec![src],
                                                        collection_id: Some(col_id),
                                                        target_id: Some(row_id),
                                                        name: None,
                                                        sort_mode: None,
                                                    });
                                                }
                                            }
                                        }
                                        dragging.set(None);
                                        drop_target.set(None);
                                    },
                                    oncontextmenu: move |evt| {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        let coords = evt.client_coordinates();
                                        let sel = selected_ids();
                                        if !sel.contains(&row_id) {
                                            selected_ids.set(HashSet::new());
                                        }
                                        focused_row.set(Some(TreeSelection {
                                            id: row_id,
                                            collection_id: col_id,
                                            kind: kind_for_ctx.clone(),
                                        }));
                                        ctx_menu.set(Some(ContextMenuState {
                                            x: coords.x,
                                            y: coords.y,
                                            kind: kind_for_ctx.clone(),
                                            id: row_id,
                                            collection_id: col_id,
                                        }));
                                    },
                                    if depth > 0 {
                                        div {
                                            class: "tree-guide-wrap",
                                            "aria-hidden": "true",
                                            for lvl in 0..depth {
                                                {
                                                    let line_x = 10 + (lvl as i64) * 14;
                                                    let is_last_level = lvl == depth - 1;
                                                    if is_last_level {
                                                        let branch_color = type_guide_color(&kind);
                                                        if has_following_sibling {
                                                            rsx! {
                                                                div {
                                                                    key: "branch-{lvl}",
                                                                    style: "display: contents;",
                                                                    span {
                                                                        class: "tree-guide-vertical",
                                                                        style: "left: {line_x}px; background-color: {branch_color};",
                                                                    }
                                                                    span {
                                                                        class: "tree-guide-arm",
                                                                        style: "left: {line_x}px; border-color: {branch_color};",
                                                                    }
                                                                }
                                                            }
                                                        } else {
                                                            rsx! {
                                                                span {
                                                                    key: "elbow-{lvl}",
                                                                    class: "tree-guide-elbow",
                                                                    style: "left: {line_x}px; border-color: {branch_color};",
                                                                }
                                                            }
                                                        }
                                                    } else {
                                                        let anc_color = ancestor_guide_color(lvl);
                                                        rsx! {
                                                            span {
                                                                key: "anc-{lvl}",
                                                                class: "tree-guide-vertical",
                                                                style: "left: {line_x}px; background-color: {anc_color};",
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    div {
                                        class: "tree-main",
                                        onclick: move |evt| {
                                                if is_renaming {
                                                    evt.stop_propagation();
                                                    return;
                                                }
                                                evt.stop_propagation();
                                                ctx_menu.set(None);

                                                let is_meta = evt.modifiers().meta() || evt.modifiers().ctrl();
                                                let is_shift = evt.modifiers().shift();
                                                let from_search = !search().trim().is_empty();

                                                if is_meta {
                                                    let mut set = selected_ids();
                                                    if set.contains(&row_id) {
                                                        set.remove(&row_id);
                                                    } else {
                                                        set.insert(row_id);
                                                    }
                                                    last_selected_id.set(Some(row_id));
                                                    selected_ids.set(set);
                                                    focused_row.set(Some(TreeSelection {
                                                        id: row_id,
                                                        collection_id: col_id,
                                                        kind: kind_for_click.clone(),
                                                    }));
                                                    return;
                                                } else if is_shift {
                                                    let mut set = selected_ids();
                                                    if let Some(last_id) = last_selected_id() {
                                                        let rows_ref = rows_memo.read();
                                                        let p1 = rows_ref.iter().position(|r| r.id == last_id);
                                                        let p2 = rows_ref.iter().position(|r| r.id == row_id);
                                                        if let (Some(a), Some(b)) = (p1, p2) {
                                                            let (start, end) = if a < b { (a, b) } else { (b, a) };
                                                            for r in &rows_ref[start..=end] {
                                                                set.insert(r.id);
                                                            }
                                                        } else {
                                                            set.insert(row_id);
                                                        }
                                                    } else {
                                                        set.insert(row_id);
                                                    }
                                                    last_selected_id.set(Some(row_id));
                                                    selected_ids.set(set);
                                                    focused_row.set(Some(TreeSelection {
                                                        id: row_id,
                                                        collection_id: col_id,
                                                        kind: kind_for_click.clone(),
                                                    }));
                                                    return;
                                                } else {
                                                    // Plain click clears multi-selection so clicking a request opens it directly.
                                                    // To toggle multi-selection, user clicks the row's checkbox or uses Cmd/Shift.
                                                    if !selected_ids().is_empty() {
                                                        selected_ids.set(HashSet::new());
                                                    }
                                                    last_selected_id.set(Some(row_id));
                                                }

                                                if from_search && !is_meta && !is_shift {
                                                    reveal_search_selection(
                                                        &collections.read(),
                                                        &mut expanded,
                                                        &mut search,
                                                        &mut tree_scroll_row,
                                                        row_id,
                                                        &kind_for_click,
                                                    );
                                                }

                                                focused_row.set(Some(TreeSelection {
                                                    id: row_id,
                                                    collection_id: col_id,
                                                    kind: kind_for_click.clone(),
                                                }));
                                                if is_req {
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::SelectRequest,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                } else if is_col {
                                                    if from_search {
                                                        on_event.call(SidebarEvent::new(
                                                            SidebarAction::SelectCollection,
                                                            Some(row_id),
                                                            Some(col_id),
                                                        ));
                                                    } else {
                                                        let mut set = expanded();
                                                        if set.contains(&row_id) {
                                                            set.remove(&row_id);
                                                        } else {
                                                            set.insert(row_id);
                                                        }
                                                        expanded.set(set);
                                                        on_event.call(SidebarEvent::new(
                                                            SidebarAction::ToggleExpand,
                                                            Some(row_id),
                                                            Some(col_id),
                                                        ));
                                                    }
                                                } else if is_folder && !from_search {
                                                    let mut set = expanded();
                                                    if set.contains(&row_id) {
                                                        set.remove(&row_id);
                                                    } else {
                                                        set.insert(row_id);
                                                    }
                                                    expanded.set(set);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::ToggleExpand,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                }
                                            },
                                        input {
                                            r#type: "checkbox",
                                            class: "tree-checkbox",
                                            checked: is_selected_multi,
                                            title: "Select item",
                                            onclick: move |evt| {
                                                evt.stop_propagation();
                                                let mut set = selected_ids();
                                                if set.contains(&row_id) {
                                                    set.remove(&row_id);
                                                } else {
                                                    set.insert(row_id);
                                                }
                                                last_selected_id.set(Some(row_id));
                                                selected_ids.set(set);
                                            },
                                        }
                                        span {
                                            class: "tree-glyph",
                                            onclick: move |evt| {
                                                if is_col || is_folder {
                                                    evt.stop_propagation();
                                                    let mut set = expanded();
                                                    if set.contains(&row_id) {
                                                        set.remove(&row_id);
                                                    } else {
                                                        set.insert(row_id);
                                                    }
                                                    expanded.set(set);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::ToggleExpand,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                }
                                            },
                                            if is_folder || is_col {
                                                if is_collapsed {
                                                    super::icons::ActionIcon { name: "chevron-right", size: 14 }
                                                } else {
                                                    super::icons::ActionIcon { name: "chevron-down", size: 14 }
                                                }
                                            } else {
                                                "{glyph}"
                                            }
                                        }
                                        if is_col {
                                            super::icons::CollectionIcon {
                                                icon: row_icon,
                                                color: row_color,
                                                size: 16,
                                            }
                                        } else if is_folder {
                                            span {
                                                class: "tree-icon tree-icon-folder",
                                                title: "Folder",
                                                aria_hidden: "true",
                                            }
                                        } else if let TreeRowKind::Request { method, protocol } = kind {
                                            if protocol != RequestProtocol::Http {
                                                span { class: "method-badge method-{protocol.badge_class()}",
                                                    "{protocol.badge_label()}"
                                                }
                                            } else {
                                                span { class: "method-badge method-{method_class(method)}",
                                                    "{method.as_str()}"
                                                }
                                            }
                                        }
                                        if is_renaming {
                                            input {
                                                class: "tree-rename-input",
                                                value: "{rename_draft()}",
                                                autofocus: true,
                                                onclick: move |evt| evt.stop_propagation(),
                                                onmousedown: move |evt| evt.stop_propagation(),
                                                oninput: move |evt| {
                                                    rename_draft.set(evt.value());
                                                },
                                                onkeydown: move |evt| {
                                                    evt.stop_propagation();
                                                    match evt.key() {
                                                        Key::Enter => {
                                                            let raw = rename_draft();
                                                            let next = sanitize_item_name(&raw);
                                                            renaming_id.set(None);
                                                            rename_draft.set(String::new());
                                                            if !next.is_empty() {
                                                                on_event.call(SidebarEvent::rename(
                                                                    row_id, col_id, next,
                                                                ));
                                                            }
                                                        }
                                                        Key::Escape => {
                                                            renaming_id.set(None);
                                                            rename_draft.set(String::new());
                                                        }
                                                        _ => {}
                                                    }
                                                },
                                            }
                                        } else {
                                            {
                                                highlight_tree_label(&label, highlight_term)
                                            }
                                        }
                                    }
                                    div { class: "tree-row-actions",
                                        if is_col {
                                            button {
                                                class: "btn-icon",
                                                title: "Edit collection (Overview, Auth, Scripts, Vars, Runs)",
                                                aria_label: "Edit collection",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::SelectCollection,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "sliders", size: 17 }
                                            }
                                            button {
                                                class: "btn-icon",
                                                title: "Favorite",
                                                aria_label: "Favorite",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Favorite,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "star", size: 17 }
                                            }
                                            button {
                                                class: "btn-icon",
                                                title: "Duplicate",
                                                aria_label: "Duplicate",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Duplicate,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "duplicate", size: 17 }
                                            }
                                            button {
                                                class: "btn-icon",
                                                title: "New request",
                                                aria_label: "New request",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewRequest,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "request", size: 17 }
                                            }
                                            button {
                                                class: "btn-icon",
                                                title: "New folder",
                                                aria_label: "New folder",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewFolder,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "folder-new", size: 17 }
                                            }
                                        }
                                        if is_folder {
                                            button {
                                                class: "btn-icon",
                                                title: "New request",
                                                aria_label: "New request",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewRequest,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "request", size: 17 }
                                            }
                                            button {
                                                class: "btn-icon",
                                                title: "New folder",
                                                aria_label: "New folder",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewFolder,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "folder-new", size: 17 }
                                            }
                                            button {
                                                class: "btn-icon",
                                                title: "Duplicate",
                                                aria_label: "Duplicate",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Duplicate,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "duplicate", size: 17 }
                                            }
                                        }
                                        if is_req {
                                            button {
                                                class: "btn-icon",
                                                title: "Duplicate",
                                                aria_label: "Duplicate",
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Duplicate,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                },
                                                super::icons::ActionIcon { name: "duplicate", size: 17 }
                                            }
                                        }
                                        button {
                                            class: "btn-icon",
                                            title: "Rename",
                                            aria_label: "Rename",
                                            onclick: move |evt| {
                                                evt.stop_propagation();
                                                ctx_menu.set(None);
                                                renaming_id.set(Some(row_id));
                                                rename_draft.set(start_name.clone());
                                            },
                                            super::icons::ActionIcon { name: "edit", size: 17 }
                                        }
                                        button {
                                            class: "btn-icon danger",
                                            title: "Delete",
                                            aria_label: "Delete",
                                            onclick: move |evt| {
                                                evt.stop_propagation();
                                                let sel = selected_ids();
                                                if sel.contains(&row_id) && sel.len() > 1 {
                                                    let ids: Vec<Uuid> = sel.into_iter().collect();
                                                    on_event.call(SidebarEvent::batch(
                                                        SidebarAction::BatchDelete,
                                                        ids,
                                                        None,
                                                    ));
                                                    selected_ids.set(HashSet::new());
                                                } else {
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Delete,
                                                        Some(row_id),
                                                        Some(col_id),
                                                    ));
                                                }
                                            },
                                            super::icons::ActionIcon { name: "delete", size: 17 }
                                        }
                                    }
                                }
                            }
                        }
                        }
                        }
                    }
                    if win_end < rendered_len {
                        div {
                            aria_hidden: "true",
                            style: "height: {(rendered_len - win_end) as f64 * TREE_ROW_PX}px; flex: none;",
                        }
                    }
                    if truncated_search {
                        div { class: "tree-search-limit-notice",
                            "Showing first {MAX_SEARCH_RENDER} of {total_matches} matches. Refine query to narrow."
                        }
                    }
                }
            }
            } // .sidebar-collections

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
                            super::icons::ActionIcon { name: "chevron-right", size: 14 }
                        } else {
                            super::icons::ActionIcon { name: "chevron-down", size: 14 }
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
                                    let status = entry
                                        .status
                                        .map(|s| s.to_string())
                                        .unwrap_or_else(|| "—".into());
                                    let status_cls = match entry.status {
                                        Some(s) if (200..400).contains(&s) => "history-status status-ok",
                                        Some(_) => "history-status status-err",
                                        None => "history-status status-pending",
                                    };
                                    let when = entry.at.format("%H:%M:%S").to_string();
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
                                                title: "Save to collection",
                                                aria_label: "Save to collection",
                                                onclick: move |_| on_event.call(SidebarEvent::new(
                                                    SidebarAction::SaveHistoryToCollection,
                                                    Some(id),
                                                    active_collection_id,
                                                )),
                                                super::icons::ActionIcon { name: "save", size: 17 }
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
                                                super::icons::ActionIcon { name: "duplicate", size: 17 }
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

            if let Some(menu) = ctx_menu() {
                {
                    let mx = menu.x;
                    let my = menu.y;
                    let mid = menu.id;
                    let mcol = menu.collection_id;
                    let mkind = menu.kind.clone();
                    let is_empty_menu = mid.is_nil();
                    rsx! {
                        DismissBackdrop {
                            z_index: 900,
                            on_dismiss: move |_| ctx_menu.set(None),
                        }
                        div {
                            class: "ctx-menu",
                            style: "left: {mx}px; top: {my}px;",
                            onclick: move |evt| evt.stop_propagation(),
                            if is_empty_menu {
                                CtxMenuItem {
                                    label: "New Collection",
                                    onclick: move |_| {
                                        ctx_menu.set(None);
                                        on_event.call(SidebarEvent::new(
                                            SidebarAction::NewCollection,
                                            None,
                                            None,
                                        ));
                                    },
                                }
                            } else if selected_ids().len() > 1 {
                                {
                                    let sel_count = selected_ids().len();
                                    let sel_ids_del: Vec<Uuid> = selected_ids().into_iter().collect();
                                    let sel_ids_dup: Vec<Uuid> = selected_ids().into_iter().collect();
                                    let sel_ids_move: Vec<Uuid> = selected_ids().into_iter().collect();
                                    rsx! {
                                        CtxMenuItem {
                                            label: format!("Move ({sel_count} items) to..."),
                                            onclick: move |_| {
                                                ctx_menu.set(None);
                                                on_event.call(SidebarEvent::batch(
                                                    SidebarAction::BatchMove,
                                                    sel_ids_move.clone(),
                                                    None,
                                                ));
                                            },
                                        }
                                        CtxMenuItem {
                                            label: format!("Duplicate ({sel_count} items)"),
                                            shortcut: Some(label_duplicate()),
                                            onclick: move |_| {
                                                ctx_menu.set(None);
                                                on_event.call(SidebarEvent::batch(
                                                    SidebarAction::BatchDuplicate,
                                                    sel_ids_dup.clone(),
                                                    None,
                                                ));
                                                selected_ids.set(HashSet::new());
                                            },
                                        }
                                        CtxMenuItem {
                                            label: format!("Delete ({sel_count} items)"),
                                            shortcut: Some(label_delete()),
                                            danger: true,
                                            onclick: move |_| {
                                                ctx_menu.set(None);
                                                on_event.call(SidebarEvent::batch(
                                                    SidebarAction::BatchDelete,
                                                    sel_ids_del.clone(),
                                                    None,
                                                ));
                                                selected_ids.set(HashSet::new());
                                            },
                                        }
                                        CtxMenuItem {
                                            label: "Clear selection".to_string(),
                                            onclick: move |_| {
                                                ctx_menu.set(None);
                                                selected_ids.set(HashSet::new());
                                            },
                                        }
                                    }
                                }
                            } else {
                                match mkind {
                                    TreeRowKind::Collection => {
                                        rsx! {
                                            CtxMenuItem {
                                                label: "Edit Collection / Icon…",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::SelectCollection,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "New Request",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewRequest,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "New Folder",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewFolder,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Rename",
                                                shortcut: Some(label_rename().to_string()),
                                                onclick: move |_| {
                                                    let current = tree_row_name(&collections.read(), mid);
                                                    ctx_menu.set(None);
                                                    renaming_id.set(Some(mid));
                                                    rename_draft.set(current);
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Duplicate",
                                                shortcut: Some(label_duplicate()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Duplicate,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Favorite",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Favorite,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Contents: Folders First (A → Z)",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::FoldersFirstAsc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Contents: Name (A → Z)",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::NameAsc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Contents: Name (Z → A)",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::NameDesc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Contents: By Method",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::MethodOrder,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Export",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::ExportCollection,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Export Static HTML Docs",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::ExportStaticDoc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Export Swagger UI Docs",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::ExportSwaggerDoc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Delete",
                                                shortcut: Some(label_delete()),
                                                danger: true,
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Delete,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                        }
                                    }
                                    TreeRowKind::Folder => {
                                        rsx! {
                                            CtxMenuItem {
                                                label: "New Request",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewRequest,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "New Folder",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::NewFolder,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Rename",
                                                shortcut: Some(label_rename().to_string()),
                                                onclick: move |_| {
                                                    let current = tree_row_name(&collections.read(), mid);
                                                    ctx_menu.set(None);
                                                    renaming_id.set(Some(mid));
                                                    rename_draft.set(current);
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Duplicate",
                                                shortcut: Some(label_duplicate()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Duplicate,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Cut",
                                                shortcut: Some(label_cut()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Cut,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Copy",
                                                shortcut: Some(label_copy()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Copy,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Paste",
                                                shortcut: Some(label_paste()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    if let Some(parent) =
                                                        paste_target_parent_id(&collections.read(), mid)
                                                    {
                                                        on_event.call(SidebarEvent::new(
                                                            SidebarAction::Paste,
                                                            Some(parent),
                                                            Some(mcol),
                                                        ));
                                                    }
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Folder: Folders First (A → Z)",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::FoldersFirstAsc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Folder: Name (A → Z)",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::NameAsc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Folder: Name (Z → A)",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::NameDesc,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Sort Folder: By Method",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::sort(
                                                        CollectionSortMode::MethodOrder,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Delete",
                                                shortcut: Some(label_delete()),
                                                danger: true,
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Delete,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                        }
                                    }
                                    TreeRowKind::Request { .. } => {
                                        rsx! {
                                            CtxMenuItem {
                                                label: "Open",
                                                shortcut: Some(label_open().to_string()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::SelectRequest,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Rename",
                                                shortcut: Some(label_rename().to_string()),
                                                onclick: move |_| {
                                                    let current = tree_row_name(&collections.read(), mid);
                                                    ctx_menu.set(None);
                                                    renaming_id.set(Some(mid));
                                                    rename_draft.set(current);
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Duplicate",
                                                shortcut: Some(label_duplicate()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Duplicate,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Cut",
                                                shortcut: Some(label_cut()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Cut,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Copy",
                                                shortcut: Some(label_copy()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Copy,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Paste",
                                                shortcut: Some(label_paste()),
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    if let Some(parent) =
                                                        paste_target_parent_id(&collections.read(), mid)
                                                    {
                                                        on_event.call(SidebarEvent::new(
                                                            SidebarAction::Paste,
                                                            Some(parent),
                                                            Some(mcol),
                                                        ));
                                                    }
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Copy ID",
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::CopyId,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
                                            }
                                            CtxMenuItem {
                                                label: "Delete",
                                                shortcut: Some(label_delete()),
                                                danger: true,
                                                onclick: move |_| {
                                                    ctx_menu.set(None);
                                                    on_event.call(SidebarEvent::new(
                                                        SidebarAction::Delete,
                                                        Some(mid),
                                                        Some(mcol),
                                                    ));
                                                },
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

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let t: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{t}…")
    }
}

/// Strip display-only favorite markers; never persist ★ in stored names.
fn sanitize_item_name(name: &str) -> String {
    name.trim()
        .trim_start_matches('★')
        .trim()
        .trim_end_matches(" *")
        .trim()
        .to_string()
}

fn tree_row_name(collections: &[Collection], id: Uuid) -> String {
    flatten_collections_filtered(collections, &HashSet::new())
        .into_iter()
        .find(|r| r.id == id)
        .map(|r| r.name)
        .unwrap_or_else(|| "Item".into())
}

fn glyph_for(kind: &TreeRowKind) -> &'static str {
    match kind {
        TreeRowKind::Collection => "▣",
        TreeRowKind::Folder => "▸",
        TreeRowKind::Request { .. } => "·",
    }
}

fn method_class(m: HttpMethod) -> &'static str {
    match m {
        HttpMethod::Get => "get",
        HttpMethod::Post => "post",
        HttpMethod::Put => "put",
        HttpMethod::Patch => "patch",
        HttpMethod::Delete => "delete",
        HttpMethod::Head => "head",
        HttpMethod::Options => "options",
    }
}

fn type_guide_color(kind: &TreeRowKind) -> &'static str {
    match kind {
        TreeRowKind::Collection => "color-mix(in srgb, var(--accent) 45%, transparent)",
        TreeRowKind::Folder => "color-mix(in srgb, var(--warn) 45%, transparent)",
        TreeRowKind::Request { method, protocol } => {
            if *protocol != RequestProtocol::Http {
                match protocol {
                    RequestProtocol::WebSocket => "color-mix(in srgb, var(--proto-ws) 50%, transparent)",
                    RequestProtocol::Grpc => "color-mix(in srgb, var(--proto-grpc) 50%, transparent)",
                    RequestProtocol::Mqtt => "color-mix(in srgb, var(--proto-mqtt) 50%, transparent)",
                    RequestProtocol::Mcp => "color-mix(in srgb, var(--proto-mcp) 50%, transparent)",
                    RequestProtocol::Sse => "color-mix(in srgb, var(--proto-sse) 50%, transparent)",
                    RequestProtocol::GraphqlWs => "color-mix(in srgb, var(--proto-graphql-ws) 50%, transparent)",
                    RequestProtocol::SocketIo => "color-mix(in srgb, var(--proto-socketio) 50%, transparent)",
                    RequestProtocol::Http => "color-mix(in srgb, var(--method-get) 50%, transparent)",
                }
            } else {
                match method {
                    HttpMethod::Get => "color-mix(in srgb, var(--method-get) 50%, transparent)",
                    HttpMethod::Post => "color-mix(in srgb, var(--method-post) 50%, transparent)",
                    HttpMethod::Put => "color-mix(in srgb, var(--method-put) 50%, transparent)",
                    HttpMethod::Patch => "color-mix(in srgb, var(--method-patch) 50%, transparent)",
                    HttpMethod::Delete => "color-mix(in srgb, var(--method-delete) 50%, transparent)",
                    HttpMethod::Head => "color-mix(in srgb, var(--method-head) 50%, transparent)",
                    HttpMethod::Options => "color-mix(in srgb, var(--method-options) 50%, transparent)",
                }
            }
        }
    }
}

fn ancestor_guide_color(level: usize) -> &'static str {
    if level == 0 {
        "color-mix(in srgb, var(--accent) 26%, transparent)"
    } else {
        "color-mix(in srgb, var(--warn) 26%, transparent)"
    }
}

fn highlight_tree_label(label: &str, query: &str) -> Element {
    let q = query.trim();
    if q.is_empty() {
        return rsx! { span { class: "tree-label", "{label}" } };
    }
    // Fast path: ASCII substring matching without heap allocation
    if label.is_ascii() && q.is_ascii() {
        let lower_label = label.to_ascii_lowercase();
        let lower_q = q.to_ascii_lowercase();
        if let Some(idx) = lower_label.find(&lower_q) {
            let end = idx + q.len();
            let before = &label[..idx];
            let matched = &label[idx..end];
            let after = &label[end..];
            return rsx! {
                span { class: "tree-label",
                    "{before}"
                    mark { class: "tree-search-match", "{matched}" }
                    "{after}"
                }
            };
        }
    } else {
        let lower_label = label.to_lowercase();
        let lower_q = q.to_lowercase();
        if let Some(byte_idx) = lower_label.find(&lower_q) {
            let char_start = lower_label[..byte_idx].chars().count();
            let char_len = lower_q.chars().count();
            let mut chars = label.chars();
            let before: String = chars.by_ref().take(char_start).collect();
            let matched: String = chars.by_ref().take(char_len).collect();
            let after: String = chars.collect();
            return rsx! {
                span { class: "tree-label",
                    "{before}"
                    mark { class: "tree-search-match", "{matched}" }
                    "{after}"
                }
            };
        }
    }
    rsx! { span { class: "tree-label", "{label}" } }
}

const TREE_ROW_PX: f64 = 34.0;
const TREE_VIRTUAL_THRESHOLD: usize = 250;
const TREE_WINDOW_SPAN: usize = 140;
const TREE_BUCKET_STEP: usize = 40;

fn reveal_search_selection(
    collections: &[Collection],
    expanded: &mut Signal<HashSet<Uuid>>,
    search: &mut Signal<String>,
    tree_scroll_row: &mut Signal<usize>,
    row_id: Uuid,
    kind: &TreeRowKind,
) {
    let mut expand = ancestor_ids_for_tree_node(collections, row_id);
    if matches!(kind, TreeRowKind::Collection | TreeRowKind::Folder) && !expand.contains(&row_id) {
        expand.push(row_id);
    }
    let mut set = expanded();
    for id in expand {
        set.insert(id);
    }
    let collapsed = collapsed_except_expanded(collections, &set);
    expanded.set(set);
    search.set(String::new());
    let flat = flatten_collections_filtered(collections, &collapsed);
    if let Some(pos) = flat.iter().position(|r| r.id == row_id) {
        tree_scroll_row.set(pos.saturating_sub(6));
    }

    let script = format!(
        r#"setTimeout(() => {{
            const el = document.getElementById("tree-row-" + {id});
            if (el) el.scrollIntoView({{ behavior: 'smooth', block: 'nearest' }});
        }}, 30);"#,
        id = serde_json::to_string(&row_id.to_string()).unwrap_or_else(|_| "\"\"".into())
    );
    spawn(async move {
        let _ = document::eval(&script).await;
    });
}

// shortcut: window assumes 34px rows, rename field or a taller row drifts until the next scroll
fn tree_window(len: usize, anchor: usize) -> (usize, usize) {
    if len <= TREE_VIRTUAL_THRESHOLD {
        return (0, len);
    }
    let anchor = anchor.min(len - 1);
    let end = (anchor.saturating_sub(24) + TREE_WINDOW_SPAN).min(len);
    let start = end.saturating_sub(TREE_WINDOW_SPAN);
    (start, end)
}

#[component]
fn SidebarSearchInput(
    query_active: bool,
    rows: Memo<Vec<crate::core::TreeRow>>,
    mut focused_row: Signal<Option<TreeSelection>>,
    mut expanded: Signal<HashSet<Uuid>>,
    mut search: Signal<String>,
    mut tree_scroll_row: Signal<usize>,
    collections: Signal<Vec<Collection>>,
    on_search: EventHandler<String>,
    on_event: EventHandler<SidebarEvent>,
) -> Element {
    let mut draft = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);

    rsx! {
        input {
            class: "sidebar-search",
            r#type: "search",
            placeholder: "Search… (e.g. folder:auth, req:users)",
            title: "Search tree. ↑↓ navigate, Enter open, Esc clear.",
            value: "{draft}",
            oninput: move |evt: Event<FormData>| {
                let val = evt.value();
                draft.set(val.clone());
                let next_seq = seq() + 1;
                seq.set(next_seq);
                if val.trim().is_empty() {
                    on_search.call(String::new());
                } else {
                    spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                        if seq() == next_seq {
                            on_search.call(val);
                        }
                    });
                }
            },
            onkeydown: move |evt: KeyboardEvent| {
                if evt.key() == Key::Escape {
                    draft.set(String::new());
                    seq.set(seq() + 1);
                    on_search.call(String::new());
                    return;
                }
                let rows_guard = rows.read();
                if !query_active || rows_guard.is_empty() {
                    return;
                }
                let cur_pos = focused_row()
                    .and_then(|sel| rows_guard.iter().position(|r| r.id == sel.id))
                    .unwrap_or(0);
                match evt.key() {
                    Key::ArrowDown => {
                        evt.prevent_default();
                        if let Some(row) = rows_guard.get((cur_pos + 1).min(rows_guard.len() - 1)) {
                            focused_row.set(Some(TreeSelection {
                                id: row.id,
                                collection_id: row.collection_id,
                                kind: row.kind.clone(),
                            }));
                            if let Some(pos) = rows_guard.iter().position(|r| r.id == row.id) {
                                tree_scroll_row.set(pos.saturating_sub(6));
                            }
                        }
                    }
                    Key::ArrowUp => {
                        evt.prevent_default();
                        let pick = if cur_pos == 0 {
                            rows_guard.first()
                        } else {
                            rows_guard.get(cur_pos - 1)
                        };
                        if let Some(row) = pick {
                            focused_row.set(Some(TreeSelection {
                                id: row.id,
                                collection_id: row.collection_id,
                                kind: row.kind.clone(),
                            }));
                            if let Some(pos) = rows_guard.iter().position(|r| r.id == row.id) {
                                tree_scroll_row.set(pos.saturating_sub(6));
                            }
                        }
                    }
                    Key::Enter => {
                        evt.prevent_default();
                        let sel = focused_row().or_else(|| {
                            rows_guard.first().map(|row| TreeSelection {
                                id: row.id,
                                collection_id: row.collection_id,
                                kind: row.kind.clone(),
                            })
                        });
                        let Some(sel) = sel else {
                            return;
                        };
                        reveal_search_selection(
                            &collections.read(),
                            &mut expanded,
                            &mut search,
                            &mut tree_scroll_row,
                            sel.id,
                            &sel.kind,
                        );
                        draft.set(String::new());
                        on_search.call(String::new());
                        match sel.kind {
                            TreeRowKind::Request { .. } => {
                                on_event.call(SidebarEvent::new(
                                    SidebarAction::SelectRequest,
                                    Some(sel.id),
                                    Some(sel.collection_id),
                                ));
                            }
                            TreeRowKind::Collection => {
                                on_event.call(SidebarEvent::new(
                                    SidebarAction::SelectCollection,
                                    Some(sel.id),
                                    Some(sel.collection_id),
                                ));
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tree_window;

    #[test]
    fn short_tree_renders_every_row() {
        assert_eq!(tree_window(10, 0), (0, 10));
    }

    #[test]
    fn long_tree_keeps_a_window_around_the_anchor() {
        let (start, end) = tree_window(500, 200);
        assert!(start <= 200 && end > 200);
        assert!(end - start <= super::TREE_WINDOW_SPAN);
        assert_eq!(tree_window(500, 0).0, 0);
    }
}
