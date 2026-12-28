//! Domain models: requests, collections, variable scopes.
//! Inspired by postman-collection / product-docs scopes (reports/04).

#![allow(unused_imports)] // re-exports form public module surface

pub mod agent_init;
pub mod assertions;
pub mod assets;
pub mod auth_extra;
pub mod capture_proxy;
pub mod captures;
pub mod cli_runner;
pub mod cloud_sync;
pub mod codegen;
pub mod collection;
pub mod console;
pub mod cookies;
pub mod diagnose;
pub mod digest;
pub mod doc_gen;
pub mod dynamic_vars;
pub mod env_diff;
pub mod environment;
pub mod graphql_schema;
pub mod history;
pub mod impex;
pub mod import_formats;
pub mod collection_lint;
pub mod json_lint;
pub mod openapi_watch;
pub mod json_query;
pub mod mock_server;
pub mod mcp_policy;
pub mod mcp_server;
pub mod mcp_setup;
pub mod oauth;
pub mod perf_runner;
pub mod pkcs12_util;
pub mod protocols;
pub mod request;
pub mod response_diff;
pub mod run_capture;
pub mod sandbox;
pub mod scripts;
pub mod settings;
pub mod telemetry;
pub mod variables;
pub mod vault;
pub mod vscode_theme;
pub mod whats_new;
pub mod updater;

pub use auth_extra::base64_encode;
pub use assertions::{
    assertions_to_script, infer_json_schema, merge_assertions, suggest_from_response,
    suggest_schema_from_body, Assertion, AssertionKind,
};
pub use assets::{
    copy_file_to_assets, ensure_assets_dir, resolve_asset_path, DEFAULT_ASSETS_DIR,
};
pub use captures::{apply_captures, extract_capture, upsert_capture, Capture, CaptureSource};
pub use capture_proxy::{
    interceptor_limits_blurb, start_capture_proxy, CaptureProxyHandle, CapturedRequest,
};
pub use codegen::{generate_snippet, generate_snippet_resolved, snippet_languages};
pub use collection::{
    add_folder_under, add_request_under, ancestor_ids_for_request, ancestor_ids_for_tree_node,
    batch_duplicate_across,
    batch_move_items, collapsed_except_expanded, collapsible_tree_ids, collect_all_subtree_ids,
    delete_needs_confirmation, demo_collections, duplicate_across, filter_tree_rows,
    generate_crud_folder,
    find_request_across, flatten_collections, flatten_collections_filtered,
    flatten_collections_searchable, folder_child_count, is_internal_mcp_test_collection,
    folder_path_to_request, insert_item_under, is_draft_dirty, item_contains_id, move_item_to, paste_target_parent_id,
    remint_pasted_item, request_tab_display_name, resolve_ancestor_auth, snapshot_tree_item,
    purge_from_trash, remove_across, rename_across, reorder_before, restore_from_trash,
    save_request_to_collections, search_highlight_term, sort_collections, sort_collections_by,
    sort_items_by, sort_parent_node_by, trash_collection, valid_move_destinations,
    AncestorAuthOrigin, Collection, CollectionItem, CollectionSortMode, Folder, MoveDestination,
    ParsedTreeQuery, RunnerPreset, SearchKindFilter, TreeRow, TreeRowKind,
};
pub use console::{push_console, ConsoleLevel, ConsoleLine, CONSOLE_MAX};
pub use cookies::{Cookie, CookieJar};
pub use digest::{build_digest_authorization, digest_uri, DigestChallenge};
pub use doc_gen::{generate_static_doc_html, generate_swagger_ui_html};
pub use env_diff::{
    compare_environments, export_diff_markdown, sync_all_missing_to_target, sync_var_to_target,
    DiffStatus, EnvDiffReport, VarDiffRow,
};
pub use environment::{
    deduplicate_environments_by_id, demo_environments, ensure_default_environments,
    export_environment_json, find_environment, import_environment_json, import_environment_texts,
    reorder_environments, upsert_environments, EnvVar, Environment, DEFAULT_ENV_NAMES,
};
pub use collection_lint::{lint_collections, lint_error_count, LintIssue, LintSeverity};
pub use history::{push_history, HistoryEntry, HISTORY_MAX};
pub use openapi_watch::{collection_spec_drift, mark_collection_spec_synced, spec_mtime_secs};
pub use impex::{
    bundled_postman_collections, export_collection_v21, export_openapi3, export_request_item,
    export_har_entry, import_collection_v21, import_curl, import_har, import_openapi3,
    import_request_item,
    limitations_blurb, upsert_collection, ImpexError, UpsertCollectionResult,
};
pub use json_lint::{beautify_json_body, format_json_body, lint_json_body};
pub use json_query::{query_json, root_keys, scalar_or_compact_json};
pub use impex::reconcile_openapi3_collection;
pub use import_formats::{import_auto_bundle, import_bruno_dir, import_paths, ImportBundle};
pub use mock_server::{
    routes_from_collections, save_example_to_request, start_mock, start_mock_with_options,
    MockFaultConfig, MockHandle, MockRoute,
};
pub use oauth::{fetch_oauth2_token, OAuthError};
pub use perf_runner::{run_performance, run_performance_with_cancel, PerfReport};
pub use protocols::{
    graphql_ws_subscribe, graphql_ws_subscribe_with_headers, grpc_reflection_list,
    grpc_server_stream_stub, grpc_unary, grpc_unary_with_headers, mcp_call_tool, mcp_list_tools,
    mqtt_publish, mqtt_publish_opts, mqtt_subscribe_once, socketio_session, split_mcp_args, sse_listen,
    sse_stream_with_options, sse_stream_with_progress, ws_connect_session,
    ws_connect_session_with_headers, GrpcUnaryResult, McpToolInfo, MqttActionResult, SseEvent,
    SseStreamEvent, SseStreamProgress, SseStreamResult, WsDirection, WsFrameItem, WsSession,
    WsSessionEvent,
};
pub use request::{
    build_url_with_params, extract_path_param_keys, extract_url_query_params,
    substitute_path_params, sync_path_params, AuthConfig, AuthExtra, AuthType, BodyMode,
    FormDataField, HttpMethod, KeyValue, OAuth2Config, OAuth2Grant, RequestDraft, RequestProtocol,
    compact_response_for_disk, ResponseView, SavedExample, TestResult, TimingBreakdown,
    WsPreset, BLITZ_USER_AGENT,
};
pub use response_diff::{diff_bodies, normalize_body_for_diff, DiffLine, DiffStats};
pub use sandbox::{
    apply_request_header_removals, apply_request_header_upserts, body_mode_label, run_js_sandbox_ex,
    SandboxExecution, SandboxExtras, SandboxOutcome, SandboxResponse,
};
pub use scripts::{normalize_script_to_blitz, run_script_ex, ScriptRunOutcome};
pub use cloud_sync::{
    abort_git_rebase, branch_name_for_env, clone_or_ensure, default_branch, detect_git_conflicts,
    get_conflict_file_versions, get_team_activity, get_team_activity_ex,
    import_workspace_globals, import_workspace_tree, is_git_repo, is_merge_in_progress,
    is_noreply_user, is_rebase_in_progress, link_folder, load_synced_tree_with_secrets,
    merge_collection_secrets, merge_global_secrets, merge_secret_values,
    normalize_remote_for_compare, open_in_file_manager, pull_workspace, push_workspace,
    read_origin_url, refresh_status, remote_storage_dir_name, resolve_git_conflicts,
    status_summary, switch_env_branch, switch_git_workspace, sync_environment, sync_on_save,
    ChangedFile, CommitDiffLine, CommitDiffLineKind, CommitFileDiff, SyncResult, SyncedWorkspace,
    TeamActivity, TeamCommit, TeamMember,
};
pub use settings::{
    default_zoom_percent, AccentIntensity, AppSettings, ClientCertSettings, CloudSyncSettings,
    CornerRadius, DefaultResponseTab, MethodColors, MonoFontFamily, ProxyMode, ProxySettings,
    RecentGitRepo, RequestSettings, ThemeGroup, ThemeSelection, UiDensity, UiFontFamily,
    UiSettings, UiTheme, WorkbenchLayout,
};
pub use vscode_theme::{parse_vscode_theme_file, parse_vscode_theme_str, CustomTheme};
pub use variables::{
    apply_collection_map, apply_collection_var_edit, apply_env_var_edit, apply_environment_map,
    apply_var_insert, iter_var_spans, replace_var_token,
    render_var_highlight_html, snap_to_char_boundary,
    var_insert_context, VarHoverInfo, VarResolveScope, VarSpan, VariableContext, VariableScope,
    VariableSuggestion,
};
#[cfg(test)]
pub use variables::{find_var_at, utf16_offset_to_byte_offset};
pub use vault::{resolve_vault_key, VaultStore, VAULT_ACCOUNT_ID};
pub use updater::{
    check_for_updates, current_app_bundle, download_and_verify_update_with_progress,
    install_update_and_restart, is_newer_version, open_browser_url, platform_asset_name,
    random_update_check_delay, reveal_or_open_installer, verify_sha256_manifest, UpdateInfo,
    UpdateProgress, UpdateStage, CURRENT_VERSION,
};
pub use diagnose::{
    apply_diagnosis_fix, diagnose_response, DiagnosisFix, DiagnosisFixAction, DiagnosisReport,
};
pub use graphql_schema::{
    build_operation_snippet, fetch_introspection_schema, parse_introspection_json, GraphqlField,
    GraphqlSchema, GraphqlType,
};
pub use whats_new::{
    fetch_github_release_notes, release_notes, should_open_whats_new, ReleaseEntry,
    ReleaseSection, RemoteReleaseNote,
};

/// Create a `Command` that suppresses transient console windows on Windows GUI builds.
pub(crate) fn background_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}
