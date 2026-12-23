use dioxus::prelude::*;
use super::{SelectMenu, SelectOption};
use uuid::Uuid;

use crate::core::{
    generate_crud_folder, mark_collection_spec_synced, reconcile_openapi3_collection, AuthConfig,
    Collection, Environment, KeyValue, VariableContext,
};
use crate::runtime::{run_collection_with_config, RunnerConfig, RunnerReport};
use crate::ui::request_builder::{AuthEditor, ScriptsEditor};
use crate::ui::var_hover::VarHoverInput;
use crate::ui::CommentableTextarea;
use crate::ui::loading::{SkeletonBars, Spinner};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CollectionEditorTab {
    Overview,
    Authorization,
    Scripts,
    Variables,
    Runs,
}

#[component]
pub fn CollectionEditor(
    collection: Collection,
    environments: Vec<Environment>,
    vars: VariableContext,
    active_env_id: Option<Uuid>,
    data_root: String,
    on_change: EventHandler<Collection>,
    on_close: EventHandler<()>,
) -> Element {
    let mut tab = use_signal(|| CollectionEditorTab::Overview);
    let mut exporting_docs = use_signal(|| false);
    let mut exporting_swagger = use_signal(|| false);
    let mut copied_docs = use_signal(|| false);
    let mut copied_swagger = use_signal(|| false);

    // Runs tab runner state
    let mut runner_iterations = use_signal(|| 1usize);
    let mut runner_delay = use_signal(|| 0u64);
    let mut runner_data_file = use_signal(String::new);
    let mut runner_stop_on_error = use_signal(|| false);
    let mut runner_running = use_signal(|| false);
    let mut runner_report = use_signal(|| None::<RunnerReport>);
    let mut status_toast = use_signal(String::new);
    let mut crud_base_url = use_signal(|| "{{baseUrl}}".to_string());
    let mut crud_resource = use_signal(String::new);
    let mut crud_id_param = use_signal(|| "id".to_string());
    let mut crud_status = use_signal(String::new);
    let mut live_col = use_signal(|| collection.clone());
    if *live_col.peek() != collection {
        live_col.set(collection.clone());
    }

    let col_id = collection.id;
    let col_name = collection.name.clone();

    rsx! {
        div { class: "collection-editor-pane",
            // Header Bar
            div { class: "col-editor-header",
                div { class: "col-editor-title-wrap",
                    super::icons::CollectionIconPicker {
                        icon: collection.icon.clone(),
                        color: collection.color.clone(),
                        on_select: move |(new_icon, new_color): (Option<String>, Option<String>)| {
                            let mut c = live_col.peek().clone();
                            c.icon = new_icon;
                            c.color = new_color;
                            live_col.set(c.clone());
                            on_change.call(c);
                        },
                    }
                    input {
                        class: "col-editor-name-input",
                        value: "{col_name}",
                        placeholder: "Collection name",
                        oninput: move |evt: Event<FormData>| {
                            let mut c = live_col.peek().clone();
                            c.name = evt.value();
                            live_col.set(c.clone());
                            on_change.call(c);
                        }
                    }
                }
                button {
                    class: "btn btn-ghost btn-sm",
                    title: "Close collection editor",
                    onclick: move |_| on_close.call(()),
                    "Done"
                }
            }

            // Tab Bar: Overview, Authorization, Scripts, Variables, Runs
            div { class: "col-editor-tabs",
                button {
                    class: if tab() == CollectionEditorTab::Overview { "col-editor-tab active" } else { "col-editor-tab" },
                    onclick: move |_| tab.set(CollectionEditorTab::Overview),
                    "Overview"
                }
                button {
                    class: if tab() == CollectionEditorTab::Authorization { "col-editor-tab active" } else { "col-editor-tab" },
                    onclick: move |_| tab.set(CollectionEditorTab::Authorization),
                    "Authorization"
                }
                button {
                    class: if tab() == CollectionEditorTab::Scripts { "col-editor-tab active" } else { "col-editor-tab" },
                    onclick: move |_| tab.set(CollectionEditorTab::Scripts),
                    "Scripts"
                }
                button {
                    class: if tab() == CollectionEditorTab::Variables { "col-editor-tab active" } else { "col-editor-tab" },
                    onclick: move |_| tab.set(CollectionEditorTab::Variables),
                    "Variables ({collection.variables.len()})"
                }
                button {
                    class: if tab() == CollectionEditorTab::Runs { "col-editor-tab active" } else { "col-editor-tab" },
                    onclick: move |_| tab.set(CollectionEditorTab::Runs),
                    "Runs"
                }
            }

            // Tab Content Body
            div { class: "col-editor-body",
                match tab() {
                    CollectionEditorTab::Overview => rsx! {
                        div { class: "col-editor-section",
                            label { class: "col-field-label", "Description & Documentation" }
                            p { class: "hint",
                                "Document what this collection does, API base URLs, or onboarding instructions for team members. Supports Markdown."
                            }
                            CommentableTextarea {
                                class: "body-editor col-doc-editor".to_string(),
                                value: collection.description.clone(),
                                rows: Some("12"),
                                placeholder: "Describe the API endpoints in this collection...".to_string(),
                                on_change: move |desc: String| {
                                    let mut c = live_col.peek().clone();
                                    c.description = desc;
                                    live_col.set(c.clone());
                                    on_change.call(c);
                                }
                            }
                            label { class: "col-field-label", "Pinned environment" }
                            p { class: "hint",
                                "When this collection is selected, switch to the pinned environment automatically."
                            }
                            SelectMenu {
                                class: "input-select".to_string(),
                                value: collection.pinned_environment_id.map(|id| id.to_string()).unwrap_or_default(),
                                on_change: move |val: String| {
                                    let mut c = live_col.peek().clone();
                                    c.pinned_environment_id = if val.is_empty() {
                                        None
                                    } else if let Ok(id) = Uuid::parse_str(&val) {
                                        Some(id)
                                    } else {
                                        c.pinned_environment_id
                                    };
                                    live_col.set(c.clone());
                                    on_change.call(c);
                                },
                                options: std::iter::once(SelectOption::new("", "None (use global env)"))
                                    .chain(environments.iter().map(|e| SelectOption::new(e.id.to_string(), e.name.clone())))
                                    .collect::<Vec<_>>(),
                            }

                            label { class: "col-field-label", "OpenAPI spec (local)" }
                            p { class: "hint",
                                "Watch `openapi.yaml` on disk. Sidebar shows • spec when the file changed since last sync."
                            }
                            input {
                                class: "input-text",
                                value: "{collection.openapi_spec_path}",
                                placeholder: "/path/to/openapi.yaml",
                                oninput: move |evt| {
                                    let mut c = live_col.peek().clone();
                                    c.openapi_spec_path = evt.value();
                                    live_col.set(c.clone());
                                    on_change.call(c);
                                }
                            }
                            button {
                                class: "btn btn-secondary btn-sm",
                                style: "margin-top: 8px;",
                                disabled: collection.openapi_spec_path.trim().is_empty(),
                                onclick: move |_| {
                                    let mut c = live_col.peek().clone();
                                    let path = c.openapi_spec_path.trim().to_string();
                                    if path.is_empty() {
                                        return;
                                    }
                                    match std::fs::read_to_string(&path) {
                                        Ok(text) => {
                                            match reconcile_openapi3_collection(&mut c, &text) {
                                                Ok((added, _preserved)) => {
                                                    mark_collection_spec_synced(&mut c);
                                                    live_col.set(c.clone());
                                                    on_change.call(c);
                                                    if added > 0 {
                                                        status_toast.set(format!("synced spec — {added} request(s) added"));
                                                    } else {
                                                        status_toast.set("spec in sync".into());
                                                    }
                                                }
                                                Err(e) => status_toast.set(format!("openapi sync: {e:?}")),
                                            }
                                        }
                                        Err(e) => status_toast.set(format!("read spec: {e}")),
                                    }
                                },
                                "Sync from OpenAPI"
                            }
                            if !status_toast().is_empty() {
                                p { class: "hint", "{status_toast()}" }
                            }

                            div { class: "col-meta-box",
                                div { class: "col-meta-row",
                                    span { class: "col-meta-key", "Collection ID:" }
                                    code { "{collection.id}" }
                                }
                                div { class: "col-meta-row",
                                    span { class: "col-meta-key", "Total Items:" }
                                    span { "{collection.items.len()} root items" }
                                }
                                div { class: "col-meta-row",
                                    span { class: "col-meta-key", "Variables:" }
                                    span { "{collection.variables.len()} defined" }
                                }
                            }

                            div { class: "col-doc-export-card", style: "margin-top: 16px; padding: 14px 16px; background: var(--bg-surface-elevated); border: var(--glass-border); border-radius: var(--radius-md); display: flex; justify-content: space-between; align-items: center;",
                                div {
                                    h4 { class: "col-doc-export-title",
                                        super::icons::ActionIcon { name: "globe", size: 15 }
                                        span { "Zero-Cloud Interactive Documentation" }
                                    }
                                    p { class: "hint", style: "margin: 0;", "Export standalone, single-file HTML documentation with interactive cURL, Python, TS, and Rust code samples. Zero Postman cloud required." }
                                }
                                div { class: "col-doc-export-actions",
                                    button {
                                        class: "btn btn-primary",
                                        style: "white-space: nowrap;",
                                        disabled: exporting_docs(),
                                        onclick: move |_| {
                                            if exporting_docs() {
                                                return;
                                            }
                                            exporting_docs.set(true);
                                            let collection = live_col.peek().clone();
                                            spawn(async move {
                                                let html = crate::core::generate_static_doc_html(&collection);
                                                let safe_name: String = collection
                                                    .name
                                                    .chars()
                                                    .map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch.to_ascii_lowercase() } else { '-' })
                                                    .collect();
                                                let filename = format!("{safe_name}-docs.html");
                                                let script = format!(
                                                    r#"
                                                    const blob = new Blob([{}], {{ type: 'text/html' }});
                                                    const url = URL.createObjectURL(blob);
                                                    const a = document.createElement('a');
                                                    a.href = url;
                                                    a.download = {};
                                                    document.body.appendChild(a);
                                                    a.click();
                                                    document.body.removeChild(a);
                                                    URL.revokeObjectURL(url);
                                                    "#,
                                                    serde_json::to_string(&html).unwrap_or_else(|_| "\"\"".into()),
                                                    serde_json::to_string(&filename).unwrap_or_else(|_| "\"docs.html\"".into())
                                                );
                                                let _ = document::eval(&script).await;
                                                exporting_docs.set(false);
                                            });
                                        },
                                        if exporting_docs() {
                                            Spinner { class: "spinner-sm".to_string() }
                                            span { style: "margin-left: 6px;", "Exporting…" }
                                        } else {
                                            "Export HTML Docs"
                                        }
                                    }
                                    button {
                                        class: if copied_docs() { "btn btn-ghost btn-copy-curl copied" } else { "btn btn-ghost" },
                                        r#type: "button",
                                        title: "Copy static HTML documentation to clipboard",
                                        onclick: move |_| {
                                            let collection = live_col.peek().clone();
                                            let html = crate::core::generate_static_doc_html(&collection);
                                            crate::ui::copy_to_clipboard(&html);
                                            copied_docs.set(true);
                                            spawn(async move {
                                                tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
                                                copied_docs.set(false);
                                            });
                                        },
                                        if copied_docs() {
                                            super::icons::ActionIcon { name: "check", size: 14 }
                                            span { "Copied" }
                                        } else {
                                            super::icons::ActionIcon { name: "copy", size: 14 }
                                            span { "Copy HTML" }
                                        }
                                    }
                                    button {
                                        class: "btn btn-secondary",
                                        style: "white-space: nowrap;",
                                        disabled: exporting_swagger(),
                                        onclick: move |_| {
                                            if exporting_swagger() {
                                                return;
                                            }
                                            exporting_swagger.set(true);
                                            let collection = live_col.peek().clone();
                                            spawn(async move {
                                                if let Ok(html) = crate::core::generate_swagger_ui_html(&collection) {
                                                    let safe_name: String = collection
                                                        .name
                                                        .chars()
                                                        .map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch.to_ascii_lowercase() } else { '-' })
                                                        .collect();
                                                    let filename = format!("{safe_name}-swagger.html");
                                                    let script = format!(
                                                        r#"
                                                        const blob = new Blob([{}], {{ type: 'text/html' }});
                                                        const url = URL.createObjectURL(blob);
                                                        const a = document.createElement('a');
                                                        a.href = url;
                                                        a.download = {};
                                                        document.body.appendChild(a);
                                                        a.click();
                                                        document.body.removeChild(a);
                                                        URL.revokeObjectURL(url);
                                                        "#,
                                                        serde_json::to_string(&html).unwrap_or_else(|_| "\"\"".into()),
                                                        serde_json::to_string(&filename).unwrap_or_else(|_| "\"swagger.html\"".into())
                                                    );
                                                    let _ = document::eval(&script).await;
                                                }
                                                exporting_swagger.set(false);
                                            });
                                        },
                                        if exporting_swagger() {
                                            Spinner { class: "spinner-sm".to_string() }
                                            span { style: "margin-left: 6px;", "Exporting…" }
                                        } else {
                                            "Export Swagger UI"
                                        }
                                    }
                                    button {
                                        class: if copied_swagger() { "btn btn-ghost btn-copy-curl copied" } else { "btn btn-ghost" },
                                        r#type: "button",
                                        title: "Copy Swagger UI HTML to clipboard",
                                        onclick: move |_| {
                                            let collection = live_col.peek().clone();
                                            if let Ok(html) = crate::core::generate_swagger_ui_html(&collection) {
                                                crate::ui::copy_to_clipboard(&html);
                                                copied_swagger.set(true);
                                                spawn(async move {
                                                    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
                                                    copied_swagger.set(false);
                                                });
                                                copied_swagger.set(true);
                                            }
                                        },
                                        if copied_swagger() {
                                            super::icons::ActionIcon { name: "check", size: 14 }
                                            span { "Copied" }
                                        } else {
                                            super::icons::ActionIcon { name: "copy", size: 14 }
                                            span { "Copy Swagger" }
                                        }
                                    }
                                }
                            }

                            div {
                                class: "col-doc-export-card",
                                style: "margin-top: 16px; padding: 14px 16px; background: var(--bg-surface-elevated); border: var(--glass-border); border-radius: var(--radius-md); display: flex; flex-direction: column; gap: 10px;",
                                div {
                                    h4 { class: "col-doc-export-title",
                                        super::icons::ActionIcon { name: "plus", size: 15 }
                                        span { "Generate REST CRUD Requests" }
                                    }
                                    p { class: "hint", style: "margin: 0;",
                                        "Create a folder with GET, GET /:id, POST, PUT /:id, PATCH /:id, and DELETE /:id from a resource pattern."
                                    }
                                }
                                div { style: "display: grid; grid-template-columns: 2fr 1.5fr 1fr; gap: 8px;",
                                    div {
                                        label { class: "col-field-label", style: "margin-top: 0;", "Base URL" }
                                        input {
                                            class: "input-text",
                                            placeholder: "{{baseUrl}}",
                                            value: "{crud_base_url()}",
                                            oninput: move |evt| crud_base_url.set(evt.value()),
                                        }
                                    }
                                    div {
                                        label { class: "col-field-label", style: "margin-top: 0;", "Resource path" }
                                        input {
                                            class: "input-text",
                                            placeholder: "users or v1/users",
                                            value: "{crud_resource()}",
                                            oninput: move |evt| crud_resource.set(evt.value()),
                                        }
                                    }
                                    div {
                                        label { class: "col-field-label", style: "margin-top: 0;", "ID param" }
                                        input {
                                            class: "input-text",
                                            placeholder: "id",
                                            value: "{crud_id_param()}",
                                            oninput: move |evt| crud_id_param.set(evt.value()),
                                        }
                                    }
                                }
                                div { style: "display: flex; align-items: center; justify-content: space-between; gap: 10px;",
                                    span { class: "hint", style: "margin: 0; font-family: var(--font-mono);",
                                        {
                                            let b = crud_base_url().trim().trim_end_matches('/').to_string();
                                            let b = if b.is_empty() { "{{baseUrl}}".to_string() } else { b };
                                            let r = crud_resource().trim().trim_matches('/').to_string();
                                            let r = if r.is_empty() { "items".to_string() } else { r };
                                            let p = crud_id_param().trim().trim_matches(|c| matches!(c, ':' | '{' | '}' | '/')).to_string();
                                            let p = if p.is_empty() { "id".to_string() } else { p };
                                            format!("{b}/{r}  ·  {b}/{r}/:{p}")
                                        }
                                    }
                                    button {
                                        class: "btn btn-primary btn-sm",
                                        r#type: "button",
                                        onclick: move |_| {
                                            let folder = generate_crud_folder(
                                                &crud_base_url(),
                                                &crud_resource(),
                                                &crud_id_param(),
                                            );
                                            let name = folder.name.clone();
                                            let count = folder.items.len();
                                            let mut c = live_col.peek().clone();
                                            c.add_folder(folder);
                                            live_col.set(c.clone());
                                            on_change.call(c);
                                            crud_status.set(format!("Added folder «{name}» with {count} CRUD requests"));
                                        },
                                        "Generate CRUD Folder"
                                    }
                                }
                                if !crud_status().is_empty() {
                                    p { class: "hint", style: "margin: 0;", "{crud_status()}" }
                                }
                            }
                        }
                    },
                    CollectionEditorTab::Authorization => rsx! {
                        div { class: "col-editor-section",
                            label { class: "col-field-label", "Collection Authorization" }
                            p { class: "hint",
                                "Requests in this collection with auth set to 'Inherit from parent' automatically inherit these credentials. Tip: use {{{{vault:key}}}} to protect tokens from being committed to Git."
                            }
                            div { class: "col-auth-wrapper",
                                AuthEditor {
                                    auth: collection.auth.clone(),
                                    ancestor_origin: None,
                                    vars: Some(vars.clone()),
                                    on_edit_parent_auth: move |_| {},
                                    on_change: move |new_auth: AuthConfig| {
                                        let mut c = live_col.peek().clone();
                                        c.auth = new_auth;
                                        live_col.set(c.clone());
                                        on_change.call(c);
                                    }
                                }
                            }
                        }
                    },
                    CollectionEditorTab::Scripts => rsx! {
                        div { class: "col-editor-section",
                            label { class: "col-field-label", "Collection Scripts" }
                            p { class: "hint",
                                "Collection scripts execute uniformly: Pre-request script runs before each child request; Test script runs after each child response."
                            }
                            ScriptsEditor {
                                pre: collection.pre_request_script.clone(),
                                test: collection.test_script.clone(),
                                vars: vars.clone(),
                                on_change: move |(pre, test): (String, String)| {
                                    let mut c = live_col.peek().clone();
                                    c.pre_request_script = pre;
                                    c.test_script = test;
                                    live_col.set(c.clone());
                                    on_change.call(c);
                                }
                            }
                        }
                    },
                    CollectionEditorTab::Variables => rsx! {
                        div { class: "col-editor-section",
                            label { class: "col-field-label", "Collection Variables" }
                            p { class: "hint",
                                "Variables scoped to this collection. Resolves in all child requests via {{{{variable_name}}}}. Synced with Git for team sharing. For private tokens or passwords, use Vault instead."
                            }
                            table { class: "kv-table",
                                thead {
                                    tr {
                                        th { "Variable" }
                                        th { "Initial Value" }
                                        th { "Current Value" }
                                        th { style: "width: 40px;", "" }
                                    }
                                }
                                tbody {
                                    for (i, row) in collection.variables.iter().enumerate() {
                                        {
                                            let k = row.key.clone();
                                            let v = row.value.clone();
                                            rsx! {
                                                tr { key: "{col_id}-var-{i}",
                                                    td {
                                                        input {
                                                            value: "{k}",
                                                            placeholder: "Key",
                                                            oninput: move |evt: Event<FormData>| {
                                                                let mut c = live_col.peek().clone();
                                                                if let Some(r) = c.variables.get_mut(i) {
                                                                    r.key = evt.value();
                                                                }
                                                                live_col.set(c.clone());
                                                                on_change.call(c);
                                                            }
                                                        }
                                                    }
                                                    td {
                                                        VarHoverInput {
                                                            class: "kv-var-input".to_string(),
                                                            value: v.clone(),
                                                            placeholder: "Initial value (synced)".to_string(),
                                                            input_id: format!("col-var-{col_id}-{i}"),
                                                            vars: vars.clone(),
                                                            on_input: move |val: String| {
                                                                let mut c = live_col.peek().clone();
                                                                if let Some(r) = c.variables.get_mut(i) {
                                                                    r.value = val;
                                                                }
                                                                live_col.set(c.clone());
                                                                on_change.call(c);
                                                            },
                                                            on_var_edit: move |_| {},
                                                        }
                                                    }
                                                    td {
                                                        input {
                                                            value: "{vars.collection.get(&k).cloned().unwrap_or_else(|| v.clone())}",
                                                            placeholder: "Current value (active)",
                                                            disabled: true,
                                                            title: "Current value resolved from active runtime"
                                                        }
                                                    }
                                                    td {
                                                        button {
                                                            class: "btn btn-ghost",
                                                            title: "Remove variable",
                                                            onclick: move |_| {
                                                                let mut c = live_col.peek().clone();
                                                                if i < c.variables.len() {
                                                                    c.variables.remove(i);
                                                                }
                                                                live_col.set(c.clone());
                                                                on_change.call(c);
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
                            div { class: "kv-actions", style: "margin-top: 10px;",
                                button {
                                    class: "btn btn-ghost",
                                    onclick: move |_| {
                                        let mut c = live_col.peek().clone();
                                        c.variables.push(KeyValue {
                                            key: String::new(),
                                            value: String::new(),
                                            enabled: true,
                                        });
                                        live_col.set(c.clone());
                                        on_change.call(c);
                                    },
                                    super::icons::ActionIcon { name: "add", size: 14 }
                                    span { "Add variable" }
                                }
                            }
                        }
                    },
                    CollectionEditorTab::Runs => rsx! {
                        div { class: "col-editor-section",
                            label { class: "col-field-label", "Collection Runner" }
                            p { class: "hint",
                                "Execute requests sequentially in tree order with full pre-request scripts, tests, cookies, and dynamic assertions."
                            }

                            div { class: "runner-config-row",
                                div { class: "runner-config-item",
                                    label { class: "hint", "Iterations" }
                                    input {
                                        r#type: "number",
                                        min: "1",
                                        class: "runner-input-number",
                                        value: "{runner_iterations()}",
                                        oninput: move |evt: Event<FormData>| {
                                            if let Ok(n) = evt.value().parse::<usize>() {
                                                runner_iterations.set(n.max(1));
                                            }
                                        }
                                    }
                                }
                                div { class: "runner-config-item",
                                    label { class: "hint", "Delay (ms)" }
                                    input {
                                        r#type: "number",
                                        min: "0",
                                        step: "50",
                                        class: "runner-input-number",
                                        value: "{runner_delay()}",
                                        oninput: move |evt: Event<FormData>| {
                                            if let Ok(d) = evt.value().parse::<u64>() {
                                                runner_delay.set(d);
                                            }
                                        }
                                    }
                                }
                                div { class: "runner-config-item flex-1",
                                    label { class: "hint", "Data File (CSV or JSON optional)" }
                                    div { class: "runner-datafile-row",
                                        input {
                                            r#type: "text",
                                            placeholder: "/path/to/data.json",
                                            value: "{runner_data_file()}",
                                            oninput: move |evt: Event<FormData>| {
                                                runner_data_file.set(evt.value());
                                            }
                                        }
                                        button {
                                            class: "btn btn-sm btn-ghost",
                                            r#type: "button",
                                            onclick: move |_| {
                                                spawn(async move {
                                                    if let Some(path) = rfd::FileDialog::new()
                                                        .set_title("Select Iteration Data File")
                                                        .add_filter("Data Files", &["csv", "json"])
                                                        .pick_file()
                                                    {
                                                        runner_data_file.set(path.to_string_lossy().into_owned());
                                                    }
                                                });
                                            },
                                            "Browse…"
                                        }
                                    }
                                }
                                label { class: "runner-check-row", style: "align-self: flex-end; margin-bottom: 6px;",
                                    input {
                                        r#type: "checkbox",
                                        checked: runner_stop_on_error(),
                                        onchange: move |evt| runner_stop_on_error.set(evt.checked()),
                                    }
                                    span { "Stop on error" }
                                }
                                button {
                                    class: if runner_running() { "btn btn-send disabled" } else { "btn btn-send" },
                                    style: "align-self: flex-end; margin-bottom: 2px;",
                                    disabled: runner_running(),
                                    onclick: {
                                        let col = collection.clone();
                                        let vars = vars.clone();
                                        let envs = environments.clone();
                                        move |_| {
                                            if runner_running() {
                                                return;
                                            }
                                            runner_running.set(true);
                                            runner_report.set(None);
                                            let col = col.clone();
                                            let mut ctx = vars.clone();
                                            ctx.collection = col.variables_map();
                                            if let Some(eid) = active_env_id {
                                                if let Some(env) = envs.iter().find(|e| e.id == eid) {
                                                    ctx.environment = env.to_map();
                                                }
                                            }
                                            let cfg = RunnerConfig {
                                                iterations: runner_iterations(),
                                                delay_ms: runner_delay(),
                                                data_file: runner_data_file(),
                                                workspace_root: Some(data_root.clone().into()).filter(|p: &std::path::PathBuf| !p.as_os_str().is_empty()),
                                                stop_on_error: runner_stop_on_error(),
                                                ..Default::default()
                                            };
                                            spawn(async move {
                                                let rep = tokio::task::spawn_blocking(move || {
                                                    let mut jar = crate::core::CookieJar::default();
                                                    run_collection_with_config(
                                                        &col,
                                                        &mut ctx,
                                                        &mut jar,
                                                        None,
                                                        None,
                                                        &cfg,
                                                    )
                                                })
                                                .await
                                                .unwrap_or_else(|_| RunnerReport::default());
                                                runner_report.set(Some(rep));
                                                runner_running.set(false);
                                            });
                                        }
                                    },
                                    if runner_running() {
                                        Spinner { class: "spinner-sm".to_string() }
                                        span { style: "margin-left: 6px;", "Running…" }
                                    } else {
                                        "▶ Run Collection"
                                    }
                                }
                            }

                            if runner_running() && runner_report().is_none() {
                                div { class: "loading-row", style: "margin: 20px 0;",
                                    Spinner {}
                                    span { class: "loading-text", "Executing requests and scripts across collection…" }
                                }
                                SkeletonBars { n: 4 }
                            }

                            if let Some(rep) = runner_report() {
                                div { class: "runner-results-card",
                                    super::runner_panel::RunnerResultsView {
                                        collection_name: collection.name.clone(),
                                        report: rep,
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
