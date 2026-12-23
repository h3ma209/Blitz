use std::sync::Arc;

use dioxus::prelude::*;
use super::{SelectMenu, SelectOption};
use uuid::Uuid;

use crate::core::{
    diagnose_response, diff_bodies, DefaultResponseTab, DiagnosisFix, DiffLine, RequestDraft,
    ResponseView, SavedExample,
};
use super::json_highlight::{
    highlight_json_fragment, json_paint_range, render_json_highlight_html_with_fold,
    render_json_value_html, should_highlight_json, JSON_PAINT_CAP,
};
use super::loading::SkeletonBars;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RespTab {
    Body,
    Headers,
    Cookies,
    Tests,
    Diff,
    Visualize,
    Timeline,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyMode {
    Pretty,
    Raw,
    Preview,
}

#[derive(Clone, PartialEq, Eq)]
enum DiffBaseline {
    PreviousRun,
    Example(Uuid),
}

fn resp_tab_from_default(tab: DefaultResponseTab) -> (RespTab, BodyMode) {
    match tab {
        DefaultResponseTab::Pretty => (RespTab::Body, BodyMode::Pretty),
        DefaultResponseTab::Raw => (RespTab::Body, BodyMode::Raw),
        DefaultResponseTab::Headers => (RespTab::Headers, BodyMode::Pretty),
    }
}

#[derive(Default)]
struct PrettyCache {
    resp: Option<Arc<ResponseView>>,
    offset: usize,
    pretty: String,
    start: usize,
    end: usize,
    total_len: usize,
    parsed_json: Option<serde_json::Value>,
    is_json: bool,
    paged: bool,
    root_pills: Vec<String>,
    scalar_root_pairs: Vec<(String, String)>,
    html_folded: Option<String>,
    html_plain: Option<String>,
}

fn ensure_pretty_cache(
    cache_cell: &std::cell::RefCell<PrettyCache>,
    resp: &Arc<ResponseView>,
    offset: usize,
) {
    let mut cache = cache_cell.borrow_mut();
    let same_resp = cache
        .resp
        .as_ref()
        .is_some_and(|prev| Arc::ptr_eq(prev, resp));
    if same_resp && cache.offset == offset {
        return;
    }
    let (pretty, start, end, total_len, parsed_json) = pretty_body(&resp.body, offset);
    let paged = start > 0 || end < total_len;
    let is_json = parsed_json.is_some()
        || (!paged && should_highlight_json(&resp.body, &resp.headers));
    let root_pills = parsed_json
        .as_ref()
        .map(|v| crate::core::root_keys(v, 6))
        .unwrap_or_default();
    let scalar_root_pairs = match parsed_json.as_ref() {
        Some(serde_json::Value::Object(map)) => map
            .iter()
            .filter(|(_, v)| v.is_string() || v.is_number() || v.is_boolean())
            .take(5)
            .map(|(k, v)| (k.clone(), crate::core::scalar_or_compact_json(v)))
            .collect(),
        _ => Vec::new(),
    };
    cache.resp = Some(Arc::clone(resp));
    cache.offset = offset;
    cache.pretty = pretty;
    cache.start = start;
    cache.end = end;
    cache.total_len = total_len;
    cache.parsed_json = parsed_json;
    cache.is_json = is_json;
    cache.paged = paged;
    cache.root_pills = root_pills;
    cache.scalar_root_pairs = scalar_root_pairs;
    cache.html_folded = None;
    cache.html_plain = None;
}

fn cached_default_json_html(
    cache_cell: &std::cell::RefCell<PrettyCache>,
    enable_folding: bool,
) -> String {
    let mut cache = cache_cell.borrow_mut();
    if enable_folding {
        if let Some(ref html) = cache.html_folded {
            return html.clone();
        }
    } else if let Some(ref html) = cache.html_plain {
        return html.clone();
    }
    let html = if cache.paged {
        highlight_json_fragment(&cache.pretty)
    } else if let Some(ref val) = cache.parsed_json {
        render_json_value_html(val, enable_folding)
    } else {
        render_json_highlight_html_with_fold(&cache.pretty, enable_folding)
    };
    if enable_folding {
        cache.html_folded = Some(html.clone());
    } else {
        cache.html_plain = Some(html.clone());
    }
    html
}

#[component]
pub fn ResponseViewer(
    response: Option<Arc<ResponseView>>,
    #[props(default)] prev_response: Option<Arc<ResponseView>>,
    #[props(default)] examples: Vec<SavedExample>,
    #[props(default)] draft: Option<RequestDraft>,
    sending: bool,
    #[props(default)] default_tab: DefaultResponseTab,
    on_save_example: EventHandler<()>,
    #[props(default)] on_auto_assert: EventHandler<()>,
    #[props(default)] on_set_variable: EventHandler<(String, String)>,
    #[props(default)] on_capture_variable: EventHandler<(String, crate::core::CaptureSource, String)>,
    #[props(default)] on_apply_fix: EventHandler<DiagnosisFix>,
) -> Element {
    let (init_tab, init_body_mode) = resp_tab_from_default(default_tab);
    let mut tab = use_signal(|| init_tab);
    let mut body_mode = use_signal(|| init_body_mode);
    let mut search_query = use_signal(String::new);
    let mut debounced_search = use_signal(String::new);
    let mut search_gen = use_signal(|| 0u64);
    let mut current_match_idx = use_signal(|| 0usize);
    let mut search_open = use_signal(|| false);
    let mut copied_body = use_signal(|| false);
    let mut copied_extract = use_signal(|| false);
    let mut har_feedback = use_signal(|| None::<String>);
    let mut bound_feedback = use_signal(|| None::<String>);
    let mut show_diagnosis = use_signal(|| false);
    let mut applied_fix_msg = use_signal(|| None::<String>);
    let render_mode = use_signal(|| true);
    let mut diff_baseline = use_signal(|| DiffBaseline::PreviousRun);
    let mut json_filter = use_signal(String::new);
    let mut debounced_filter = use_signal(String::new);
    let mut filter_gen = use_signal(|| 0u64);
    let mut filter_open = use_signal(|| false);
    let mut more_menu_open = use_signal(|| false);
    let mut show_quick_bind = use_signal(|| false);
    let mut all_collapsed = use_signal(|| false);
    let mut enable_folding = use_signal(|| true);
    let paint_off = use_signal(|| (0usize, 0usize));
    let pretty_cache = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(PrettyCache::default())));

    rsx! {
        section { class: "response-pane",
            if sending {
                div { class: "response-sending",
                    super::icons::ActionIcon { name: "bolt", size: 28, class: "bolt-flight-pulse response-sending-bolt".to_string() }
                    p { class: "hint response-sending-label", "Sending request…" }
                    SkeletonBars { n: 4 }
                }
            } else if let Some(resp) = response.as_ref() {
                div { class: "response-meta",
                    if let Some(err) = &resp.error {
                        span { class: "status-chip status-err",
                            span { class: "status-tag", "Error" }
                            "{err}"
                        }
                    } else {
                        {
                            let (cls, tag) = match resp.status {
                                200..=299 => ("status-chip status-2xx", "OK"),
                                300..=399 => ("status-chip status-3xx", "REDIR"),
                                400..=499 => ("status-chip status-4xx", "CLIENT ERR"),
                                500..=599 => ("status-chip status-5xx", "SERVER ERR"),
                                _ => ("status-chip status-err", "ERR"),
                            };
                            rsx! {
                                span { class: "{cls}",
                                    span { class: "status-tag", "{tag}" }
                                    "{resp.status} {resp.status_text}"
                                }
                            }
                        }
                        span { class: "meta-pair",
                            span { class: "meta-label", "Time" }
                            span { class: "meta-value", "{resp.elapsed_ms} ms" }
                        }
                        span { class: "meta-pair",
                            span { class: "meta-label", "Size" }
                            span { class: "meta-value", "{resp.size_bytes()} B" }
                        }
                        div { class: "response-meta-actions",
                            button {
                                class: "btn btn-ghost",
                                title: "Copy response body to clipboard",
                                onclick: {
                                    let body = resp.body.clone();
                                    move |_| {
                                        crate::ui::copy_to_clipboard(&body);
                                        copied_body.set(true);
                                        spawn(async move {
                                            tokio::time::sleep(std::time::Duration::from_millis(2000)).await;
                                            copied_body.set(false);
                                        });
                                    }
                                },
                                if copied_body() {
                                    super::icons::ActionIcon { name: "check", size: 14 }
                                    span { "Copied" }
                                } else {
                                    super::icons::ActionIcon { name: "copy", size: 14 }
                                    span { "Copy" }
                                }
                            }
                            button {
                                class: if search_open() { "btn btn-ghost active" } else { "btn btn-ghost" },
                                title: "Find in response (⌘F)",
                                onclick: move |_| search_open.set(!search_open()),
                                super::icons::ActionIcon { name: "search", size: 14 }
                                span { "Find" }
                            }
                            if tab() == RespTab::Body && body_mode() == BodyMode::Pretty && resp.error.is_none() {
                                button {
                                    class: if filter_open() || !json_filter().is_empty() { "btn btn-ghost active" } else { "btn btn-ghost" },
                                    title: "Filter response using JSONPath (e.g. $.items[0])",
                                    onclick: move |_| filter_open.set(!filter_open()),
                                    super::icons::ActionIcon { name: "filter", size: 14 }
                                    span { "Filter" }
                                    if !json_filter().is_empty() {
                                        span { class: "meta-active-badge", "1" }
                                    }
                                }
                            }
                            if resp.error.is_some() || resp.status >= 400 {
                                button {
                                    class: if show_diagnosis() { "btn btn-ghost active response-diagnose-btn" } else { "btn btn-ghost response-diagnose-btn" },
                                    title: "Diagnose failure & suggest 1-click fixes",
                                    onclick: move |_| {
                                        applied_fix_msg.set(None);
                                        show_diagnosis.set(!show_diagnosis());
                                    },
                                    super::icons::ActionIcon { name: "bolt", size: 14 }
                                    span { "Diagnose" }
                                }
                            }
                            div { class: "response-more-wrap",
                                button {
                                    class: if more_menu_open() { "btn btn-ghost active response-more-btn" } else { "btn btn-ghost response-more-btn" },
                                    title: "More response actions",
                                    onclick: move |_| more_menu_open.set(!more_menu_open()),
                                    "⋯"
                                }
                                if more_menu_open() {
                                    super::DismissBackdrop {
                                        z_index: 900,
                                        on_dismiss: move |_| more_menu_open.set(false),
                                    }
                                    div { class: "response-more-menu",
                                        button {
                                            class: "response-more-item",
                                            r#type: "button",
                                            onclick: {
                                                let body = resp.body.clone();
                                                let status = resp.status;
                                                move |_| {
                                                    more_menu_open.set(false);
                                                    let filename = format!("response-{status}.json");
                                                    let script = format!(
                                                        r#"(() => {{
                                                            const blob = new Blob([{}], {{ type: 'application/json' }});
                                                            const url = URL.createObjectURL(blob);
                                                            const a = document.createElement('a');
                                                            a.href = url;
                                                            a.download = {};
                                                            document.body.appendChild(a);
                                                            a.click();
                                                            setTimeout(() => {{
                                                                document.body.removeChild(a);
                                                                URL.revokeObjectURL(url);
                                                            }}, 100);
                                                        }})()"#,
                                                        serde_json::to_string(&body).unwrap_or_else(|_| "\"\"".into()),
                                                        serde_json::to_string(&filename).unwrap_or_else(|_| "\"response.json\"".into())
                                                    );
                                                    spawn(async move {
                                                        let _ = document::eval(&script).await;
                                                    });
                                                }
                                            },
                                            super::icons::ActionIcon { name: "save", size: 14 }
                                            span { "Save Body to File…" }
                                        }
                                        button {
                                            class: "response-more-item",
                                            r#type: "button",
                                            onclick: move |_| {
                                                more_menu_open.set(false);
                                                show_quick_bind.set(!show_quick_bind());
                                            },
                                            super::icons::ActionIcon { name: "braces", size: 14 }
                                            span { if show_quick_bind() { "✓ Hide Quick Bind Bar" } else { "Quick → {{var}} Bar" } }
                                        }
                                        if tab() == RespTab::Body && body_mode() == BodyMode::Pretty && resp.error.is_none() {
                                            if enable_folding() {
                                                button {
                                                    class: "response-more-item",
                                                    r#type: "button",
                                                    onclick: move |_| {
                                                        more_menu_open.set(false);
                                                        let next = !all_collapsed();
                                                        all_collapsed.set(next);
                                                        spawn(async move {
                                                            let script = format!(
                                                                "document.querySelectorAll('.response-body-json details.json-fold').forEach(d => d.open = {});",
                                                                !next
                                                            );
                                                            let _ = document::eval(&script).await;
                                                        });
                                                    },
                                                    if all_collapsed() {
                                                        super::icons::ActionIcon { name: "expand", size: 14 }
                                                        span { "Expand All JSON" }
                                                    } else {
                                                        super::icons::ActionIcon { name: "fold", size: 14 }
                                                        span { "Collapse All JSON" }
                                                    }
                                                }
                                            }
                                            button {
                                                class: "response-more-item",
                                                r#type: "button",
                                                onclick: move |_| {
                                                    more_menu_open.set(false);
                                                    enable_folding.set(!enable_folding());
                                                },
                                                super::icons::ActionIcon { name: "format", size: 14 }
                                                span { if enable_folding() { "Tree Folding: On" } else { "Tree Folding: Off" } }
                                            }
                                        }
                                        button {
                                            class: "response-more-item",
                                            r#type: "button",
                                            title: "Generate Tests from this response",
                                            onclick: move |_| {
                                                more_menu_open.set(false);
                                                on_auto_assert.call(());
                                            },
                                            super::icons::ActionIcon { name: "check", size: 14 }
                                            span { "Auto-generate Tests" }
                                        }
                                        button {
                                            class: "response-more-item",
                                            r#type: "button",
                                            title: "Save response as mock route example",
                                            onclick: move |_| {
                                                more_menu_open.set(false);
                                                on_save_example.call(());
                                            },
                                            super::icons::ActionIcon { name: "bolt", size: 14 }
                                            span { "Save to Mock Server" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if show_diagnosis() {
                    if let Some(diag) = draft.as_ref().and_then(|d| diagnose_response(d, resp)) {
                        div { class: "response-diagnose-panel",
                            div { class: "response-diagnose-head",
                                span { class: "response-diagnose-title", "{diag.summary}" }
                                button {
                                    class: "btn btn-ghost btn-sm",
                                    title: "Dismiss diagnosis",
                                    onclick: move |_| show_diagnosis.set(false),
                                    super::icons::ActionIcon { name: "close", size: 13 }
                                }
                            }
                            ul { class: "response-diagnose-hints",
                                for h in &diag.hints {
                                    li { "{h}" }
                                }
                            }
                            if !diag.fixes.is_empty() {
                                div { class: "response-diagnose-fixes",
                                    for fix in diag.fixes {
                                        {
                                            let fix_c = fix.clone();
                                            let lbl = fix.label.clone();
                                            rsx! {
                                                button {
                                                    class: "btn btn-primary btn-sm",
                                                    onclick: move |_| {
                                                        on_apply_fix.call(fix_c.clone());
                                                        applied_fix_msg.set(Some(format!("Applied: {}", lbl)));
                                                    },
                                                    "{fix.label}"
                                                }
                                            }
                                        }
                                    }
                                    if let Some(msg) = applied_fix_msg() {
                                        span { class: "response-diagnose-applied", "{msg}" }
                                    }
                                }
                            }
                        }
                    }
                }

                if search_open() {
                    {
                        let active_q = debounced_search();
                        let count = count_matches(&resp.body, &active_q);
                        rsx! {
                            div { class: "response-search-bar",
                                input {
                                    class: "response-search-input",
                                    placeholder: "Search response body…",
                                    value: "{search_query()}",
                                    oninput: move |evt: Event<FormData>| {
                                        let val = evt.value();
                                        search_query.set(val.clone());
                                        current_match_idx.set(0);
                                        let next_gen = search_gen().wrapping_add(1);
                                        search_gen.set(next_gen);
                                        if val.is_empty() {
                                            debounced_search.set(String::new());
                                        } else {
                                            spawn(async move {
                                                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                                                if *search_gen.peek() == next_gen {
                                                    debounced_search.set(val);
                                                }
                                            });
                                        }
                                    },
                                    onkeydown: move |evt: KeyboardEvent| {
                                        if evt.key() == Key::Enter && count > 0 {
                                            if evt.modifiers().shift() {
                                                current_match_idx.set((current_match_idx() + count - 1) % count);
                                            } else {
                                                current_match_idx.set((current_match_idx() + 1) % count);
                                            }
                                        }
                                    },
                                }
                                if !active_q.is_empty() {
                                    if count == 0 {
                                        span { class: "hint", "No matches" }
                                    } else {
                                        span { class: "hint", "{current_match_idx() + 1} of {count}" }
                                        button {
                                            class: "btn btn-ghost",
                                            style: "padding: 0 4px;",
                                            title: "Previous match (Shift+Enter)",
                                            onclick: move |_| {
                                                current_match_idx.set((current_match_idx() + count - 1) % count);
                                            },
                                            super::icons::ActionIcon { name: "chevron-up", size: 14 }
                                        }
                                        button {
                                            class: "btn btn-ghost",
                                            style: "padding: 0 4px;",
                                            title: "Next match (Enter)",
                                            onclick: move |_| {
                                                current_match_idx.set((current_match_idx() + 1) % count);
                                            },
                                            super::icons::ActionIcon { name: "chevron-down", size: 14 }
                                        }
                                    }
                                }
                                button {
                                    class: "btn btn-ghost",
                                    style: "padding: 0 6px;",
                                    title: "Close search",
                                    onclick: move |_| {
                                        search_query.set(String::new());
                                        debounced_search.set(String::new());
                                        search_gen.set(search_gen().wrapping_add(1));
                                        current_match_idx.set(0);
                                        search_open.set(false);
                                    },
                                    super::icons::ActionIcon { name: "close", size: 14 }
                                }
                            }
                        }
                    }
                }

                {
                    let header_count = resp.headers.len();
                    let cookie_count = resp
                        .headers
                        .iter()
                        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
                        .count();
                    let test_count = resp.test_results.len();
                    let has_diff = prev_response.is_some() || !examples.is_empty();
                    let mut tab_items: Vec<(&'static str, RespTab, usize)> = vec![
                        ("Body", RespTab::Body, 0),
                        ("Headers", RespTab::Headers, header_count),
                        ("Cookies", RespTab::Cookies, cookie_count),
                        ("Tests", RespTab::Tests, test_count),
                    ];
                    if has_diff || tab() == RespTab::Diff {
                        tab_items.push(("Diff", RespTab::Diff, 0));
                    }
                    tab_items.push(("Visualize", RespTab::Visualize, 0));
                    tab_items.push(("Timeline", RespTab::Timeline, 0));

                    rsx! {
                        div { class: "response-tabs-row",
                            div { class: "builder-tabs response-tabs",
                                for (label, t, badge_count) in tab_items {
                                    button {
                                        class: if tab() == t { "builder-tab active" } else { "builder-tab" },
                                        onclick: move |_| tab.set(t),
                                        span { "{label}" }
                                        if badge_count > 0 {
                                            span { class: "response-tab-badge", "{badge_count}" }
                                        }
                                    }
                                }
                            }
                            if tab() == RespTab::Body {
                                div { class: "body-mode-pills",
                                    for (mlabel, mode) in [
                                        ("Pretty", BodyMode::Pretty),
                                        ("Raw", BodyMode::Raw),
                                        ("Preview", BodyMode::Preview),
                                    ] {
                                        button {
                                            class: if body_mode() == mode { "body-mode-pill active" } else { "body-mode-pill" },
                                            r#type: "button",
                                            onclick: move |_| body_mode.set(mode),
                                            "{mlabel}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                match tab() {
                    RespTab::Body => match body_mode() {
                        BodyMode::Pretty => {
                            let paint_key = resp.body.len();
                            let off = if paint_off().0 == paint_key { paint_off().1 } else { 0 };
                            ensure_pretty_cache(&pretty_cache, resp, off);
                            let (pretty, start, end, total_len, parsed_json, is_json, paged, root_pills, scalar_root_pairs) = {
                                let c = pretty_cache.borrow();
                                (
                                    c.pretty.clone(),
                                    c.start,
                                    c.end,
                                    c.total_len,
                                    c.parsed_json.clone(),
                                    c.is_json,
                                    c.paged,
                                    c.root_pills.clone(),
                                    c.scalar_root_pairs.clone(),
                                )
                            };

                            let filter_text = debounced_filter().trim().to_string();
                            let filter_result = if let (Some(root_val), false) = (&parsed_json, filter_text.is_empty()) {
                                Some(crate::core::query_json(root_val, &filter_text))
                            } else {
                                None
                            };

                            rsx! {
                                if let Some(msg) = bound_feedback() {
                                    div {
                                        class: "jsonpath-status status-ok jsonpath-status-row",
                                        span { "✓ Bound {{{{{msg}}}}} to variables" }
                                    }
                                }
                                if is_json && (filter_open() || !json_filter().is_empty()) {
                                    div { class: "response-jsonpath-bar",
                                        span { class: "jsonpath-label", "Path" }
                                        div { class: "jsonpath-input-wrap",
                                            input {
                                                class: "jsonpath-input",
                                                placeholder: "Dot-path / JSONPath (e.g. data.users.0.id, items.length, users.*.email)…",
                                                value: "{json_filter()}",
                                                oninput: move |evt: Event<FormData>| {
                                                    let val = evt.value();
                                                    json_filter.set(val.clone());
                                                    let next_gen = filter_gen().wrapping_add(1);
                                                    filter_gen.set(next_gen);
                                                    if val.trim().is_empty() {
                                                        debounced_filter.set(String::new());
                                                    } else {
                                                        spawn(async move {
                                                            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                                                            if *filter_gen.peek() == next_gen {
                                                                debounced_filter.set(val);
                                                            }
                                                        });
                                                    }
                                                },
                                            }
                                            if !json_filter().is_empty() {
                                                button {
                                                    class: "jsonpath-clear-btn",
                                                    title: "Clear filter",
                                                    onclick: move |_| {
                                                        json_filter.set(String::new());
                                                        debounced_filter.set(String::new());
                                                        filter_gen.set(filter_gen().wrapping_add(1));
                                                    },
                                                    super::icons::ActionIcon { name: "close", size: 13 }
                                                }
                                            }
                                        }
                                        if !root_pills.is_empty() && json_filter().is_empty() {
                                            div { class: "jsonpath-pills",
                                                for (pi, key) in root_pills.into_iter().enumerate() {
                                                    {
                                                        let k = key.clone();
                                                        rsx! {
                                                            button {
                                                                key: "{k}-{pi}",
                                                                class: "jsonpath-pill",
                                                                title: "Extract .{k}",
                                                                onclick: move |_| {
                                                                    json_filter.set(k.clone());
                                                                    debounced_filter.set(k.clone());
                                                                    filter_gen.set(filter_gen().wrapping_add(1));
                                                                },
                                                                ".{k}"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else if show_quick_bind() && is_json && !scalar_root_pairs.is_empty() {
                                    div {
                                        class: "response-jsonpath-bar response-jsonpath-bind-bar",
                                        span { class: "jsonpath-label", "Quick → {{var}}" }
                                        div { class: "jsonpath-pills",
                                            for (si, (k, v)) in scalar_root_pairs.into_iter().enumerate() {
                                                {
                                                    let key_for_bind = k.clone();
                                                    let val_for_bind = v.clone();
                                                    let preview_v: String = v.chars().take(24).collect();
                                                    rsx! {
                                                        button {
                                                            key: "bind-{key_for_bind}-{si}",
                                                            class: "jsonpath-pill",
                                                            title: "Bind {{{{{key_for_bind}}}}} = {val_for_bind}",
                                                            onclick: move |_| {
                                                                on_set_variable.call((key_for_bind.clone(), val_for_bind.clone()));
                                                                bound_feedback.set(Some(key_for_bind.clone()));
                                                                spawn(async move {
                                                                    tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
                                                                    bound_feedback.set(None);
                                                                });
                                                            },
                                                            "+ {{{{{k}}}}} ({preview_v})"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        button {
                                            class: "btn btn-ghost btn-sm",
                                            r#type: "button",
                                            title: "Hide Quick Bind Bar",
                                            onclick: move |_| show_quick_bind.set(false),
                                            super::icons::ActionIcon { name: "close", size: 12 }
                                        }
                                    }
                                }

                                if let Some(res) = &filter_result {
                                    match res {
                                        Ok(val) => {
                                            let item_count = match val {
                                                serde_json::Value::Array(a) => format!("{} items", a.len()),
                                                serde_json::Value::Object(m) => format!("{} keys", m.len()),
                                                _ => "1 value".to_string(),
                                            };
                                            let extracted_raw = crate::core::scalar_or_compact_json(val);
                                            let suggested_var: String = filter_text
                                                .rsplit(['.', '['])
                                                .map(|s| s.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_'))
                                                .find(|s| !s.is_empty() && s.chars().any(|c| c.is_ascii_alphabetic()))
                                                .unwrap_or("extracted")
                                                .to_string();
                                            let pretty_val = serde_json::to_string_pretty(val).unwrap_or_default();
                                            let html = render_json_highlight_html_with_fold(&pretty_val, enable_folding());
                                            let copy_val = extracted_raw.clone();
                                            let bind_val = extracted_raw;
                                            let bind_var = suggested_var.clone();
                                            let chain_var = suggested_var.clone();
                                            let chain_path = filter_text.clone();
                                            let chain_val = bind_val.clone();
                                            rsx! {
                                                div {
                                                    class: "jsonpath-status status-ok jsonpath-status-row",
                                                    span { "✓ Matched '{filter_text}' ({item_count})" }
                                                    div { class: "jsonpath-status-actions",
                                                        button {
                                                            class: "btn btn-sm btn-ghost",
                                                            r#type: "button",
                                                            title: "Copy extracted value to clipboard",
                                                            onclick: move |_| {
                                                                crate::ui::copy_to_clipboard(&copy_val);
                                                                copied_extract.set(true);
                                                                spawn(async move {
                                                                    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
                                                                    copied_extract.set(false);
                                                                });
                                                            },
                                                            if copied_extract() {
                                                                super::icons::ActionIcon { name: "check", size: 13 }
                                                                span { "Copied" }
                                                            } else {
                                                                super::icons::ActionIcon { name: "copy", size: 13 }
                                                                span { "Copy Value" }
                                                            }
                                                        }
                                                        button {
                                                            class: "btn btn-sm btn-ghost",
                                                            r#type: "button",
                                                            title: "Save extracted value to {{{{{suggested_var}}}}} in active Environment / Variables",
                                                            onclick: move |_| {
                                                                on_set_variable.call((bind_var.clone(), bind_val.clone()));
                                                                bound_feedback.set(Some(bind_var.clone()));
                                                                spawn(async move {
                                                                    tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
                                                                    bound_feedback.set(None);
                                                                });
                                                            },
                                                            "→ {{{{{suggested_var}}}}}"
                                                        }
                                                        button {
                                                            class: "btn btn-sm btn-ghost",
                                                            r#type: "button",
                                                            title: "Always auto-capture '{filter_text}' into {{{{{suggested_var}}}}} after this request runs (auto-chaining)",
                                                            onclick: move |_| {
                                                                on_set_variable.call((chain_var.clone(), chain_val.clone()));
                                                                on_capture_variable.call((
                                                                    chain_var.clone(),
                                                                    crate::core::CaptureSource::Body,
                                                                    chain_path.clone(),
                                                                ));
                                                                bound_feedback.set(Some(format!("chained {chain_var}")));
                                                                spawn(async move {
                                                                    tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
                                                                    bound_feedback.set(None);
                                                                });
                                                            },
                                                            "Auto-chain"
                                                        }
                                                    }
                                                }
                                                pre {
                                                    class: "response-body response-body-json",
                                                    dangerous_inner_html: "{html}",
                                                }
                                            }
                                        }
                                        Err(err) => {
                                            let html = cached_default_json_html(&pretty_cache, enable_folding());
                                            rsx! {
                                                div { class: "jsonpath-status status-err",
                                                    span { "⚠ {err}" }
                                                }
                                                pre {
                                                    class: "response-body response-body-json",
                                                    dangerous_inner_html: "{html}",
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    {
                                        let query = debounced_search();
                                        if !query.is_empty() {
                                            let highlighted = highlight_search_matches(&pretty, &query);
                                            rsx! {
                                                {paint_controls(resp.body.len(), total_len, start, end, paint_off)}
                                                pre {
                                                    class: "response-body",
                                                    dangerous_inner_html: "{highlighted}",
                                                }
                                            }
                                        } else if is_json {
                                            let html = cached_default_json_html(&pretty_cache, enable_folding());
                                            rsx! {
                                                if paged {
                                                    {paint_controls(resp.body.len(), total_len, start, end, paint_off)}
                                                }
                                                pre {
                                                    class: "response-body response-body-json",
                                                    dangerous_inner_html: "{html}",
                                                }
                                            }
                                        } else {
                                            rsx! {
                                                if paged {
                                                    {paint_controls(resp.body.len(), total_len, start, end, paint_off)}
                                                }
                                                pre { class: "response-body", "{pretty}" }
                                            }
                                        }
                                    }
                                }
                            }
                        },
                        BodyMode::Raw => {
                            let query = debounced_search();
                            let paint_key = resp.body.len();
                            let off = if paint_off().0 == paint_key { paint_off().1 } else { 0 };
                            let (start, end) = json_paint_range(&resp.body, off);
                            let slice = &resp.body[start..end];
                            let paged = start > 0 || end < paint_key;
                            if !query.is_empty() {
                                let highlighted = highlight_search_matches(slice, &query);
                                rsx! {
                                    if paged {
                                        {paint_controls(paint_key, paint_key, start, end, paint_off)}
                                    }
                                    pre {
                                        class: "response-body",
                                        dangerous_inner_html: "{highlighted}",
                                    }
                                }
                            } else {
                                rsx! {
                                    if paged {
                                        {paint_controls(paint_key, paint_key, start, end, paint_off)}
                                    }
                                    pre { class: "response-body",
                                        if resp.body.is_empty() && resp.error.is_none() {
                                            "(empty body)"
                                        } else {
                                            "{slice}"
                                        }
                                    }
                                }
                            }
                        },
                        BodyMode::Preview => rsx! {
                            if looks_like_html(&resp.body) {
                                div {
                                    p { class: "hint", "HTML preview (source):" }
                                    pre { class: "response-body", "{resp.body}" }
                                }
                            } else {
                                p { class: "hint", "Preview is for HTML responses. Showing Pretty instead." }
                                {
                                    let paint_key = resp.body.len();
                                    let off = if paint_off().0 == paint_key { paint_off().1 } else { 0 };
                                    ensure_pretty_cache(&pretty_cache, resp, off);
                                    let (pretty, start, end, total_len, is_json, paged) = {
                                        let c = pretty_cache.borrow();
                                        (c.pretty.clone(), c.start, c.end, c.total_len, c.is_json, c.paged)
                                    };
                                    if !paged && is_json {
                                        let html = cached_default_json_html(&pretty_cache, true);
                                        rsx! {
                                            pre {
                                                class: "response-body response-body-json",
                                                dangerous_inner_html: "{html}",
                                            }
                                        }
                                    } else {
                                        rsx! {
                                            {paint_controls(resp.body.len(), total_len, start, end, paint_off)}
                                            pre { class: "response-body", "{pretty}" }
                                        }
                                    }
                                }
                            }
                        },
                    },
                    RespTab::Headers => rsx! {
                        div { class: "response-body",
                            if let Some(msg) = bound_feedback() {
                                div {
                                    class: "jsonpath-status status-ok jsonpath-status-row",
                                    "✓ Bound {{{{{msg}}}}} to variables"
                                }
                            }
                            if resp.headers.is_empty() {
                                "(no headers)"
                            } else {
                                div { class: "resp-hdr-list",
                                    for (hi, (k, v)) in resp.headers.iter().enumerate() {
                                        {
                                            let hk = k.clone();
                                            let hv = v.clone();
                                            let var_key: String = k
                                                .chars()
                                                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
                                                .collect::<String>()
                                                .trim_matches('_')
                                                .to_string();
                                            let var_key = if var_key.is_empty() { "header_val".to_string() } else { var_key };
                                            let bind_k = var_key.clone();
                                            let bind_v = hv.clone();
                                            let copy_v = hv.clone();
                                            rsx! {
                                                div {
                                                    key: "resp-hdr-{hi}-{hk}",
                                                    class: "resp-hdr-row",
                                                    div { class: "resp-hdr-kv",
                                                        span { class: "resp-hdr-key", "{hk}: " }
                                                        span { class: "resp-hdr-val", "{hv}" }
                                                    }
                                                    div { class: "resp-hdr-actions",
                                                        button {
                                                            class: "btn btn-sm btn-ghost",
                                                            r#type: "button",
                                                            title: "Copy header value",
                                                            onclick: move |_| {
                                                                crate::ui::copy_to_clipboard(&copy_v);
                                                            },
                                                            "Copy"
                                                        }
                                                        button {
                                                            class: "btn btn-sm btn-ghost",
                                                            r#type: "button",
                                                            title: "Bind header value to {{{{{var_key}}}}}",
                                                            onclick: move |_| {
                                                                on_set_variable.call((bind_k.clone(), bind_v.clone()));
                                                                bound_feedback.set(Some(bind_k.clone()));
                                                                spawn(async move {
                                                                    tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
                                                                    bound_feedback.set(None);
                                                                });
                                                            },
                                                            "→ {{{{{var_key}}}}}"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    RespTab::Cookies => rsx! {
                        pre { class: "response-body",
                            {
                                let cookies: Vec<_> = resp
                                    .headers
                                    .iter()
                                    .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
                                    .map(|(_, v)| v.clone())
                                    .collect();
                                if cookies.is_empty() {
                                    rsx! { "(no Set-Cookie — use Cookies manager in toolbar)" }
                                } else {
                                    let text = cookies.join("\n");
                                    rsx! { "{text}" }
                                }
                            }
                        }
                    },
                    RespTab::Tests => rsx! {
                        div { class: "test-results",
                            if resp.test_results.is_empty() {
                                p { class: "hint",
                                    "No test results. Add blitz.test(\"name\", function() {{ … }}) in Scripts."
                                }
                            } else {
                                for (i, t) in resp.test_results.iter().enumerate() {
                                    div {
                                        key: "{t.name}-{i}",
                                        class: if t.passed { "test-pass" } else { "test-fail" },
                                        span { if t.passed { "PASS" } else { "FAIL" } }
                                        " {t.name} — {t.message}"
                                    }
                                }
                            }
                            if !resp.pipeline_log.is_empty() {
                                p { class: "hint", "Pipeline: {resp.pipeline_log.join(\" → \")}" }
                            }
                        }
                    },
                    RespTab::Diff => {
                        let cur_base = diff_baseline();
                        let select_val = match cur_base {
                            DiffBaseline::PreviousRun => "prev".to_string(),
                            DiffBaseline::Example(id) => format!("ex:{id}"),
                        };

                        let baseline_data: Option<(String, u16, String, Option<u128>, String)> = match cur_base {
                            DiffBaseline::PreviousRun => prev_response.as_ref().map(|p| {
                                (
                                    "Previous run".to_string(),
                                    p.status,
                                    p.status_text.clone(),
                                    Some(p.elapsed_ms),
                                    p.body.clone(),
                                )
                            }),
                            DiffBaseline::Example(id) => examples
                                .iter()
                                .find(|e| e.id == id)
                                .or_else(|| examples.first())
                                .map(|ex| {
                                    (
                                        format!("Example: {}", ex.name),
                                        ex.status,
                                        ex.status_text.clone(),
                                        None,
                                        ex.body.clone(),
                                    )
                                }),
                        };

                        let computed_diff = baseline_data.as_ref().map(|(_, _, _, _, old_body)| {
                            diff_bodies(old_body, &resp.body)
                        });

                        rsx! {
                            div { class: "response-diff-pane",
                                div { class: "response-diff-toolbar",
                                    span { class: "hint", "Compare against:" }
                                    SelectMenu {
                                        class: "response-diff-select".to_string(),
                                        value: select_val.to_string(),
                                        on_change: move |val: String| {
                                            if val == "prev" {
                                                diff_baseline.set(DiffBaseline::PreviousRun);
                                            } else if let Some(uuid_str) = val.strip_prefix("ex:") {
                                                if let Ok(id) = Uuid::parse_str(uuid_str) {
                                                    diff_baseline.set(DiffBaseline::Example(id));
                                                }
                                            }
                                        },
                                        options: std::iter::once(SelectOption::new(
                                                "prev",
                                                if prev_response.is_some() { "Previous run" } else { "Previous run (none yet)" },
                                            ))
                                            .chain(examples.iter().map(|ex| {
                                                SelectOption::new(format!("ex:{}", ex.id), format!("Saved Example: {} ({})", ex.name, ex.status))
                                            }))
                                            .collect::<Vec<_>>(),
                                    }
                                    if let (Some((_, old_status, _, old_ms, _)), Some((_, ref stats))) = (&baseline_data, &computed_diff) {
                                        {
                                            let status_delta = if *old_status == resp.status {
                                                format!("Status {}", resp.status)
                                            } else {
                                                format!("Status {} → {}", old_status, resp.status)
                                            };
                                            let time_delta = old_ms.map(|old_t| {
                                                let diff_ms = resp.elapsed_ms as i128 - old_t as i128;
                                                if diff_ms >= 0 {
                                                    format!("+{diff_ms} ms")
                                                } else {
                                                    format!("{diff_ms} ms")
                                                }
                                            });
                                            rsx! {
                                                div { class: "response-diff-summary",
                                                    span { class: "diff-badge diff-badge-neutral", "{status_delta}" }
                                                    if let Some(td) = time_delta {
                                                        span { class: "diff-badge diff-badge-neutral", "{td}" }
                                                    }
                                                    span { class: "diff-badge diff-badge-add", "+{stats.added}" }
                                                    span { class: "diff-badge diff-badge-del", "-{stats.removed}" }
                                                }
                                            }
                                        }
                                    }
                                }

                                if let (Some((label, _, _, _, _)), Some((lines, stats))) = (baseline_data, computed_diff) {
                                    {
                                        if stats.added == 0 && stats.removed == 0 {
                                            rsx! {
                                                p { class: "hint", "No differences between {label} and current response (JSON keys normalized)." }
                                            }
                                        } else {
                                            let total_lines = lines.len();
                                            let max_diff_lines = 2_000usize;
                                            rsx! {
                                                div { class: "response-diff-lines",
                                                    for (idx, line) in lines.into_iter().take(max_diff_lines).enumerate() {
                                                        match line {
                                                            DiffLine::Same(text) => rsx! {
                                                                div { key: "{idx}", class: "diff-line diff-line-same",
                                                                    span { class: "diff-sign", " " }
                                                                    span { class: "diff-text", "{text}" }
                                                                }
                                                            },
                                                            DiffLine::Add(text) => rsx! {
                                                                div { key: "{idx}", class: "diff-line diff-line-add",
                                                                    span { class: "diff-sign", "+" }
                                                                    span { class: "diff-text", "{text}" }
                                                                }
                                                            },
                                                            DiffLine::Del(text) => rsx! {
                                                                div { key: "{idx}", class: "diff-line diff-line-del",
                                                                    span { class: "diff-sign", "-" }
                                                                    span { class: "diff-text", "{text}" }
                                                                }
                                                            },
                                                        }
                                                    }
                                                    if total_lines > max_diff_lines {
                                                        div { class: "hint resp-diff-truncated", "… showing first {max_diff_lines} of {total_lines} diff lines" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    p { class: "hint",
                                        "Send this request a second time or click 'Save to Mock' to create a baseline for comparison."
                                    }
                                }
                            }
                        }
                    },
                    RespTab::Visualize => {
                        rsx! {
                            div { class: "visualizer-pane",
                                if resp.visualizer_html.is_empty() {
                                    p { class: "hint",
                                        "No visualizer output. In Tests: blitz.visualizer.set(\"<h1>{{{{title}}}}</h1>\", {{title:\"Hello\"}}) — or return HTML body."
                                    }
                                } else {
                                    div { class: "visualizer-toolbar",
                                        button {
                                            class: if render_mode() { "btn-ghost visualizer-mode-btn active" } else { "btn-ghost visualizer-mode-btn" },
                                            onclick: {
                                                let mut rm = render_mode;
                                                move |_| rm.set(true)
                                            },
                                            "Rendered View"
                                        }
                                        button {
                                            class: if !render_mode() { "btn-ghost visualizer-mode-btn active" } else { "btn-ghost visualizer-mode-btn" },
                                            onclick: {
                                                let mut rm = render_mode;
                                                move |_| rm.set(false)
                                            },
                                            "Source HTML"
                                        }
                                    }
                                    if render_mode() {
                                        iframe {
                                            class: "visualizer-rendered",
                                            "sandbox": "",
                                            srcdoc: "{resp.visualizer_html}",
                                        }
                                    } else {
                                        pre { class: "response-body", "{resp.visualizer_html}" }
                                    }
                                }
                            }
                        }
                    },
                    RespTab::Timeline => rsx! {
                        div { class: "timeline-pane",
                            div { style: "display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; margin-bottom: 8px;",
                                p { class: "hint", style: "margin: 0;", "Timing phases approximated from total / TTFB (reqwest blocking)." }
                                div { style: "display: flex; align-items: center; gap: 6px;",
                                    if let Some(msg) = har_feedback() {
                                        span { class: "hint", "{msg}" }
                                    }
                                    button {
                                        class: "btn btn-ghost btn-sm",
                                        title: "Copy sanitized HAR 1.2 JSON to clipboard",
                                        onclick: {
                                            let draft_clone = draft.clone();
                                            let resp_clone = resp.clone();
                                            move |_| {
                                                let har = crate::core::export_har_entry(
                                                    draft_clone.as_ref(),
                                                    &resp_clone,
                                                    true,
                                                );
                                                crate::ui::copy_to_clipboard(&har);
                                                har_feedback.set(Some("HAR copied (sanitized)".into()));
                                            }
                                        },
                                        "Copy HAR"
                                    }
                                    button {
                                        class: "btn btn-ghost btn-sm",
                                        title: "Save sanitized HAR 1.2 file",
                                        onclick: {
                                            let draft_clone = draft.clone();
                                            let resp_clone = resp.clone();
                                            move |_| {
                                                let har = crate::core::export_har_entry(
                                                    draft_clone.as_ref(),
                                                    &resp_clone,
                                                    true,
                                                );
                                                if let Some(path) = rfd::FileDialog::new()
                                                    .add_filter("HAR", &["har", "json"])
                                                    .set_file_name("blitz-timeline.har")
                                                    .save_file()
                                                {
                                                    match std::fs::write(&path, har) {
                                                        Ok(()) => har_feedback.set(Some(format!(
                                                            "Saved {}",
                                                            path.file_name()
                                                                .and_then(|n| n.to_str())
                                                                .unwrap_or("timeline.har")
                                                        ))),
                                                        Err(e) => har_feedback.set(Some(format!("Save error: {e}"))),
                                                    }
                                                }
                                            }
                                        },
                                        "Export HAR"
                                    }
                                }
                            }
                            {
                                let t = &resp.timing;
                                let total = t.total_ms.max(1);
                                rsx! {
                                    div { class: "timeline-bars",
                                        TimelineBar { label: "DNS", ms: t.dns_ms, total: total }
                                        TimelineBar { label: "Connect", ms: t.connect_ms, total: total }
                                        TimelineBar { label: "TLS", ms: t.tls_ms, total: total }
                                        TimelineBar { label: "TTFB", ms: t.ttfb_ms, total: total }
                                        TimelineBar { label: "Download", ms: t.download_ms, total: total }
                                        TimelineBar { label: "Total", ms: t.total_ms, total: total }
                                    }
                                }
                            }
                        }
                    },
                }
            } else {
                div { class: "response-empty-hero",
                    div { class: "response-empty-icon-wrap",
                        img {
                            src: crate::brand::LOGO_SRC.as_str(),
                            alt: "Blitz",
                            class: "response-empty-logo",
                        }
                    }
                    h4 { class: "response-empty-title", "Ready to Send" }
                    p { class: "response-empty-desc",
                        "Enter a URL above and click "
                        strong { "Send" }
                        " or press "
                        kbd { "⌘↵" }
                        " to inspect response headers, body, and test results."
                    }
                    div { class: "response-empty-shortcuts",
                        div { class: "empty-shortcut-chip",
                            kbd { "⌘↵" }
                            span { "Send Request" }
                        }
                        div { class: "empty-shortcut-chip",
                            kbd { "⌘S" }
                            span { "Save Draft" }
                        }
                        div { class: "empty-shortcut-chip",
                            kbd { "⌘K" }
                            span { "Command Palette" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn TimelineBar(label: &'static str, ms: u128, total: u128) -> Element {
    let pct = ((ms as f64 / total as f64) * 100.0).clamp(2.0, 100.0);
    rsx! {
        div { class: "timeline-row",
            span { class: "timeline-label", "{label}" }
            div { class: "timeline-track",
                div {
                    class: "timeline-fill",
                    style: "width: {pct}%",
                }
            }
            span { class: "timeline-ms", "{ms} ms" }
        }
    }
}

fn pretty_body(body: &str, offset: usize) -> (String, usize, usize, usize, Option<serde_json::Value>) {
    let trimmed = body.trim().trim_start_matches('\u{feff}').trim();
    if !trimmed.is_empty() && trimmed.len() <= 2 * 1024 * 1024 {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Ok(beautified) = serde_json::to_string_pretty(&v) {
                let total_len = beautified.len();
                let (start, end) = json_paint_range(&beautified, offset);
                return (
                    beautified[start..end].to_string(),
                    start,
                    end,
                    total_len,
                    Some(v),
                );
            }
        }
    }
    let total_len = body.len();
    let (start, end) = json_paint_range(body, offset);
    (body[start..end].to_string(), start, end, total_len, None)
}

fn paint_controls(
    paint_key: usize,
    len: usize,
    start: usize,
    end: usize,
    mut paint_off: Signal<(usize, usize)>,
) -> Element {
    if start == 0 && end == len {
        return rsx! {};
    }
    let earlier = start.saturating_sub(JSON_PAINT_CAP);
    let later = end;
    rsx! {
        div { class: "json-large-warning",
            button {
                class: "btn btn-ghost btn-sm",
                disabled: start == 0,
                onclick: move |_| paint_off.set((paint_key, earlier)),
                "Earlier"
            }
            " bytes {start}–{end} of {len}. Stored body is complete. "
            button {
                class: "btn btn-ghost btn-sm",
                disabled: end == len,
                onclick: move |_| paint_off.set((paint_key, later)),
                "Later"
            }
        }
    }
}

fn looks_like_html(body: &str) -> bool {
    let t = body.trim_start().to_ascii_lowercase();
    t.starts_with("<!doctype html") || t.starts_with("<html") || t.contains("<body")
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn count_matches(text: &str, query: &str) -> usize {
    if query.is_empty() {
        return 0;
    }
    match regex::RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
    {
        Ok(re) => re.find_iter(text).count(),
        Err(_) => 0,
    }
}

fn highlight_search_matches(text: &str, query: &str) -> String {
    if query.is_empty() {
        return html_escape(text);
    }
    let Ok(re) = regex::RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
    else {
        return html_escape(text);
    };
    let mut result = String::with_capacity(text.len() + 64);
    let mut last_idx = 0;

    for m in re.find_iter(text) {
        result.push_str(&html_escape(&text[last_idx..m.start()]));
        result.push_str("<mark class=\"search-match\">");
        result.push_str(&html_escape(m.as_str()));
        result.push_str("</mark>");
        last_idx = m.end();
    }
    result.push_str(&html_escape(&text[last_idx..]));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_search_matches_handles_unicode_case_folding() {
        // 'İ' (2 bytes) lowercases to 'i\u{307}' (3 bytes) in to_lowercase()
        let text = "İstanbul and API key";
        let out = highlight_search_matches(text, "api");
        assert!(out.contains("<mark class=\"search-match\">API</mark>"));
        assert_eq!(count_matches(text, "api"), 1);
    }

    #[test]
    fn pretty_body_beautifies_bom_and_large_minified_json() {
        let bom_json = "\u{feff}{\"user\":{\"name\":\"ada\",\"roles\":[\"admin\"]}}";
        let (pretty, start, end, total, parsed) = pretty_body(bom_json, 0);
        assert!(parsed.is_some());
        assert_eq!(start, 0);
        assert_eq!(end, total);
        assert!(pretty.contains('\n'));
        assert!(pretty.contains("  \"user\": {"));

        // Large minified JSON > JSON_PAINT_CAP still beautifies first before paging
        let mut items = Vec::new();
        for i in 0..12_000 {
            items.push(format!("{{\"id\":{i},\"name\":\"user_{i}\"}}"));
        }
        let huge = format!("[{}]", items.join(","));
        assert!(huge.len() > JSON_PAINT_CAP);
        let (pretty_huge, s2, e2, total2, parsed2) = pretty_body(&huge, 0);
        assert!(parsed2.is_some());
        assert_eq!(s2, 0);
        assert!(e2 < total2);
        assert!(pretty_huge.contains("{\n    \"id\": 0"));
    }
}
