//! Collection Runner — sequential requests, iterations, delay, data files.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use crate::core::{
    folder_path_to_request, grpc_unary_with_headers, resolve_ancestor_auth, sse_listen,
    AppSettings, AuthConfig, AuthType, Collection, CollectionItem, ConsoleLine, CookieJar, RequestDraft,
    RequestProtocol, ResponseView, TestResult, VariableContext,
};
use crate::secrets::SecretsStore;

use super::pipeline::{send_request_with_options, ExecutionHints, SendError, SendOptions, SentRequest};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RunnerItemResult {
    pub request_id: Uuid,
    pub name: String,
    pub folder_path: String,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub elapsed_ms: Option<u128>,
    pub passed: bool,
    pub error: Option<String>,
    pub test_results: Vec<TestResult>,
    pub response_headers: Vec<(String, String)>,
    pub response_preview: String,
    /// Body as sent, shown in the results list. Never serialized: exported reports
    /// must not start carrying credentials from login bodies.
    #[serde(skip)]
    pub request_body: String,
    pub iteration: usize,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RunnerReport {
    pub results: Vec<RunnerItemResult>,
    pub console: Vec<ConsoleLine>,
    /// Why the run ended before covering its planned sequence; `None` = ran to completion.
    pub stopped: Option<String>,
}

impl RunnerReport {
    /// Console messages joined by newline, for the results view and exports.
    pub fn console_text(&self) -> String {
        let lines: Vec<&str> = self.console.iter().map(|l| l.message.as_str()).collect();
        lines.join("\n")
    }

    pub fn passed_count(&self) -> usize {
        self.results.iter().filter(|r| r.passed).count()
    }

    pub fn failed_count(&self) -> usize {
        self.results.iter().filter(|r| !r.passed).count()
    }

    pub fn total_duration_ms(&self) -> u128 {
        self.results.iter().filter_map(|r| r.elapsed_ms).sum()
    }

    pub fn total_assertions(&self) -> usize {
        self.results.iter().map(|r| r.test_results.len()).sum()
    }

    pub fn passed_assertions(&self) -> usize {
        self.results
            .iter()
            .flat_map(|r| r.test_results.iter())
            .filter(|t| t.passed)
            .count()
    }

    #[allow(dead_code)]
    pub fn failed_assertions(&self) -> usize {
        self.results
            .iter()
            .flat_map(|r| r.test_results.iter())
            .filter(|t| !t.passed)
            .count()
    }

    pub fn avg_duration_ms(&self) -> u128 {
        let times: Vec<u128> = self.results.iter().filter_map(|r| r.elapsed_ms).collect();
        if times.is_empty() {
            0
        } else {
            times.iter().sum::<u128>() / times.len() as u128
        }
    }

    pub fn p95_duration_ms(&self) -> u128 {
        let mut times: Vec<u128> = self.results.iter().filter_map(|r| r.elapsed_ms).collect();
        if times.is_empty() {
            return 0;
        }
        times.sort_unstable();
        let idx = ((times.len() as f64) * 0.95).ceil() as usize;
        times[idx.saturating_sub(1).min(times.len() - 1)]
    }

    pub fn max_duration_ms(&self) -> Option<(u128, &str)> {
        self.results
            .iter()
            .filter_map(|r| r.elapsed_ms.map(|ms| (ms, r.name.as_str())))
            .max_by_key(|(ms, _)| *ms)
    }
}

/// Stops runaway setNextRequest loops. Fixed rather than scaled by request count:
/// a single request may legitimately loop hundreds of times over a data list.
const MAX_STEPS_PER_ITERATION: usize = 10_000;

/// Latest results kept for the live view; the full list arrives with the final report.
const LIVE_RESULTS_CAP: usize = 100;

/// One row of the live view (no headers/body, so polling snapshots stays cheap).
#[derive(Debug, Clone, PartialEq)]
pub struct RunnerLiveItem {
    /// 1-based position in the run; unique even when setNextRequest repeats a request.
    pub seq: usize,
    pub iteration: usize,
    pub method: String,
    pub folder_path: String,
    pub name: String,
    pub passed: bool,
    pub status: Option<u16>,
    pub elapsed_ms: Option<u128>,
    pub tests_passed: usize,
    pub tests_total: usize,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct RunnerProgress {
    /// Requests actually run; exceeds `total` when setNextRequest loops.
    pub completed: AtomicUsize,
    /// 1-based step now running within the planned sequence (moves back on a loop).
    pub position: AtomicUsize,
    /// Planned steps: requests × iterations.
    pub total: AtomicUsize,
    pub passed: AtomicUsize,
    pub failed: AtomicUsize,
    pub current_label: Mutex<String>,
    /// Newest first, at most `LIVE_RESULTS_CAP`.
    pub recent: Mutex<VecDeque<RunnerLiveItem>>,
    /// Console lines not yet taken by the UI, so the log fills while the run goes on.
    pub console: Mutex<Vec<ConsoleLine>>,
}

impl RunnerProgress {
    /// Take the console lines published since the last call.
    pub fn take_console(&self) -> Vec<ConsoleLine> {
        self.console.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or_default()
    }
}

/// Publish report lines added since `sent` to the live console.
fn publish_console(progress: Option<&Arc<RunnerProgress>>, report: &RunnerReport, sent: &mut usize) {
    if let Some(Ok(mut out)) = progress.map(|p| p.console.lock()) {
        out.extend_from_slice(&report.console[*sent..]);
    }
    *sent = report.console.len();
}

/// Sleep `ms`, waking early when the run is cancelled.
fn delay_unless_cancelled(ms: u64, cancel: Option<&Arc<AtomicBool>>) {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    loop {
        let left = end.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() || cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            return;
        }
        thread::sleep(left.min(Duration::from_millis(50)));
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunnerProgressSnapshot {
    pub completed: usize,
    pub position: usize,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub current_label: String,
    pub recent: Vec<RunnerLiveItem>,
}

impl RunnerProgress {
    pub fn snapshot(&self) -> RunnerProgressSnapshot {
        RunnerProgressSnapshot {
            completed: self.completed.load(Ordering::Relaxed),
            position: self.position.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
            passed: self.passed.load(Ordering::Relaxed),
            failed: self.failed.load(Ordering::Relaxed),
            current_label: self
                .current_label
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default(),
            recent: self
                .recent
                .lock()
                .map(|r| r.iter().cloned().collect())
                .unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunnerConfig {
    pub iterations: usize,
    pub delay_ms: u64,
    /// Timeout for every HTTP request in this run (0 = none). `None` keeps each request's own.
    pub timeout_ms: Option<u64>,
    /// Path to CSV (header row) or JSON array of objects.
    pub data_file: String,
    /// Optional folder name or breadcrumb path to restrict execution scope.
    pub folder_filter: Option<String>,
    /// Optional explicit subset of request IDs (in exact execution order; empty = all in tree order).
    pub selected_request_ids: Vec<Uuid>,
    /// Stop collection run immediately on the first failed request/assertion.
    pub stop_on_error: bool,
    /// Optional cancellation flag checked between requests and passed to HTTP sends.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Optional live progress tracker polled by the UI during execution.
    pub progress: Option<Arc<RunnerProgress>>,
    /// Data folder that relative body files (`assets/payloads/…`) are read from.
    pub workspace_root: Option<std::path::PathBuf>,
}

/// Level for a line of `ResponseView::console_messages`: the pipeline marks traffic
/// with arrows, everything else in there comes from scripts.
fn response_console_line(msg: &str, status: u16) -> ConsoleLine {
    if msg.starts_with("→ ") {
        ConsoleLine::network(msg)
    } else if msg.starts_with("← ") {
        if status >= 400 {
            ConsoleLine::error(msg)
        } else {
            ConsoleLine::network(msg)
        }
    } else {
        ConsoleLine::script(msg)
    }
}

fn item_passed(view: &ResponseView) -> bool {
    if view.error.is_some() || view.script_error.is_some() {
        return false;
    }
    if view.status_text == "SKIPPED" {
        return true;
    }
    if view.status == 0 || view.status >= 400 {
        return false;
    }
    if view.test_results.is_empty() {
        return true;
    }
    view.test_results.iter().all(|t| t.passed)
}

/// Collect `(folder_breadcrumb, RequestDraft)` pairs from a collection in tree order (DFS).
pub fn ordered_requests_with_folders(col: &Collection) -> Vec<(String, RequestDraft)> {
    fn walk(items: &[CollectionItem], prefix: &str, out: &mut Vec<(String, RequestDraft)>) {
        for item in items {
            match item {
                CollectionItem::Request(r) => out.push((prefix.to_string(), r.clone())),
                CollectionItem::Folder(f) => {
                    let next = if prefix.is_empty() {
                        f.name.clone()
                    } else {
                        format!("{prefix}/{}", f.name)
                    };
                    walk(&f.items, &next, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&col.items, "", &mut out);
    out
}

/// Collect requests from a collection in tree order (folders DFS).
pub fn ordered_requests(col: &Collection) -> Vec<RequestDraft> {
    ordered_requests_with_folders(col)
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}

/// Body of a request that got no response, so there is no `sent_body` to show.
pub(crate) fn unsent_body(req: &RequestDraft, ctx: &VariableContext) -> String {
    match req.body_mode {
        crate::core::request::BodyMode::Raw => preview_snippet(&ctx.resolve_string(&req.body), 2000),
        _ => String::new(),
    }
}

pub(crate) fn preview_snippet(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn resolve_protocol_headers(req: &RequestDraft, ctx: &VariableContext) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = req
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.trim().is_empty())
        .map(|h| (ctx.resolve_string(&h.key), ctx.resolve_string(&h.value)))
        .collect();
    match &req.auth.auth_type {
        AuthType::Bearer => {
            let tok = ctx.resolve_string(&req.auth.token);
            if !tok.is_empty() {
                headers.push(("Authorization".into(), format!("Bearer {tok}")));
            }
        }
        AuthType::ApiKey => {
            let k = ctx.resolve_string(&req.auth.api_key_header);
            let v = ctx.resolve_string(&req.auth.token);
            if !k.trim().is_empty() && !v.is_empty() {
                headers.push((k, v));
            }
        }
        _ => {}
    }
    headers
}

/// Load iteration rows from CSV or JSON file. Empty path → one empty row.
pub fn load_data_rows(path: &str) -> Result<Vec<HashMap<String, String>>, String> {
    let path = path.trim();
    if path.is_empty() {
        return Ok(vec![HashMap::new()]);
    }
    parse_data_rows(&fs::read_to_string(path).map_err(|e| e.to_string())?)
}

/// Split CSV text into records, honoring `"quoted, values"`, `""` escapes and line
/// breaks inside quotes. Blank lines are skipped.
fn csv_records(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let finish_cell = |cell: &mut String, was_quoted: &mut bool| {
        let raw = std::mem::take(cell);
        let out = if *was_quoted {
            raw
        } else {
            raw.trim().to_string()
        };
        *was_quoted = false;
        out
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => {
                quoted = !quoted;
                was_quoted = true;
            }
            ',' if !quoted => record.push(finish_cell(&mut cell, &mut was_quoted)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                record.push(finish_cell(&mut cell, &mut was_quoted));
                let row = std::mem::take(&mut record);
                if row.iter().any(|c| !c.is_empty()) {
                    records.push(row);
                }
            }
            _ => cell.push(c),
        }
    }
    record.push(finish_cell(&mut cell, &mut was_quoted));
    if record.iter().any(|c| !c.is_empty()) {
        records.push(record);
    }
    records
}

/// Parse iteration rows from CSV (header row) or a JSON array of objects.
pub fn parse_data_rows(text: &str) -> Result<Vec<HashMap<String, String>>, String> {
    let trimmed = text.trim();
    if trimmed.starts_with('[') {
        let arr: Vec<serde_json::Value> =
            serde_json::from_str(trimmed).map_err(|e| e.to_string())?;
        let mut rows = Vec::new();
        for v in arr {
            let mut map = HashMap::new();
            if let Some(obj) = v.as_object() {
                for (k, val) in obj {
                    map.insert(
                        k.clone(),
                        match val {
                            serde_json::Value::String(s) => s.clone(),
                            other => other.to_string(),
                        },
                    );
                }
            }
            rows.push(map);
        }
        if rows.is_empty() {
            rows.push(HashMap::new());
        }
        return Ok(rows);
    }
    // CSV
    let mut records = csv_records(trimmed).into_iter();
    let header = records.next().ok_or_else(|| "CSV empty".to_string())?;
    let mut rows = Vec::new();
    for cols in records {
        let mut map = HashMap::new();
        for (i, h) in header.iter().enumerate() {
            map.insert(h.clone(), cols.get(i).cloned().unwrap_or_default());
        }
        rows.push(map);
    }
    if rows.is_empty() {
        rows.push(HashMap::new());
    }
    Ok(rows)
}

pub fn run_collection_with_config(
    col: &Collection,
    ctx: &mut VariableContext,
    cookie_jar: &mut CookieJar,
    app_settings: Option<&AppSettings>,
    secrets_store: Option<&dyn SecretsStore>,
    config: &RunnerConfig,
) -> RunnerReport {
    let mut report = RunnerReport::default();
    let data_rows = match load_data_rows(&config.data_file) {
        Ok(r) => r,
        Err(e) => {
            report.console.push(ConsoleLine::error(format!("runner: data file error: {e}")));
            vec![HashMap::new()]
        }
    };
    let iterations = config.iterations.max(1);
    let mut scoped_requests = ordered_requests_with_folders(col);
    if let Some(ms) = config.timeout_ms {
        for (_, req) in &mut scoped_requests {
            req.settings.timeout_ms = ms;
        }
    }
    if let Some(filter) = config
        .folder_filter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let filter_lower = filter.to_ascii_lowercase();
        let prefix_lower = format!("{filter_lower}/");
        scoped_requests.retain(|(folder, _)| {
            let f_low = folder.to_ascii_lowercase();
            f_low == filter_lower
                || f_low.starts_with(&prefix_lower)
                || folder
                    .rsplit('/')
                    .next()
                    .is_some_and(|leaf| leaf.eq_ignore_ascii_case(filter))
        });
    }
    if !config.selected_request_ids.is_empty() {
        let mut by_id: HashMap<Uuid, (String, RequestDraft)> = scoped_requests
            .into_iter()
            .map(|(fp, r)| (r.id, (fp, r)))
            .collect();
        scoped_requests = config
            .selected_request_ids
            .iter()
            .filter_map(|id| by_id.remove(id))
            .collect();
    }

    report.console.push(ConsoleLine::info(format!(
        "runner: {} request(s) × {iterations} iter in «{}»",
        scoped_requests.len(),
        col.name
    )));

    if let Some(p) = &config.progress {
        p.total
            .store(scoped_requests.len().saturating_mul(iterations), Ordering::Relaxed);
        p.completed.store(0, Ordering::Relaxed);
        p.position.store(0, Ordering::Relaxed);
        p.passed.store(0, Ordering::Relaxed);
        p.failed.store(0, Ordering::Relaxed);
    }

    // Seed collection variables into the shared context (Postman: collection scope).
    ctx.collection = col.variables_map();

    let col_auth: AuthConfig = col.auth.clone();
    let mut aborted = false;

    let mut console_sent = 0;
    let is_cancelled = || {
        config
            .cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst))
    };

    for iter in 0..iterations {
        if aborted {
            break;
        }
        if is_cancelled() {
            report.console.push(ConsoleLine::warn("runner: cancelled by user"));
            report.stopped = Some("Cancelled by user".into());
            break;
        }
        let row = data_rows
            .get(iter % data_rows.len())
            .cloned()
            .unwrap_or_default();
        // Keep env/collection/globals across requests; only refresh iteration locals.
        ctx.local.clear();
        for (k, v) in &row {
            ctx.local.insert(k.clone(), v.clone());
        }
        let iter_json = serde_json::to_string(&row).unwrap_or_else(|_| "{}".into());
        report.console.push(ConsoleLine::info(format!("runner: iteration {}/{}", iter + 1, iterations)));

        let mut i = 0usize;
        let mut next_override: Option<String> = None;
        let mut steps = 0usize;
        while i < scoped_requests.len() {
            if is_cancelled() {
                report.console.push(ConsoleLine::warn("runner: cancelled by user"));
                report.stopped = Some("Cancelled by user".into());
                aborted = true;
                break;
            }
            if steps >= MAX_STEPS_PER_ITERATION {
                report.console.push(ConsoleLine::warn(format!(
                    "runner: max step limit ({MAX_STEPS_PER_ITERATION}) reached in iteration — aborting cycle"
                )));
                report.stopped = Some(format!(
                    "Limit of {MAX_STEPS_PER_ITERATION} requests per iteration reached"
                ));
                break;
            }
            steps += 1;
            if let Some(name) = next_override.take() {
                if name.is_empty() {
                    report.console.push(ConsoleLine::info("runner: setNextRequest(null) — stop"));
                    break;
                }
                if let Some(idx) = scoped_requests.iter().position(|(_, r)| {
                    r.name == name
                        || r.name.eq_ignore_ascii_case(&name)
                        || r.id.to_string().eq_ignore_ascii_case(&name)
                }) {
                    i = idx;
                } else {
                    report.console.push(ConsoleLine::error(format!("runner: setNextRequest «{name}» not found")));
                    report.stopped = Some(format!("setNextRequest target «{name}» not found"));
                    break;
                }
            }

            if let Some(p) = &config.progress {
                p.position
                    .store(iter * scoped_requests.len() + i + 1, Ordering::Relaxed);
            }

            let (folder_path, req) = &scoped_requests[i];
            let folders = folder_path_to_request(col, req.id);
            let mut inherited_pre: Vec<&str> = Vec::new();
            if !col.pre_request_script.is_empty() {
                inherited_pre.push(&col.pre_request_script);
            }
            for f in &folders {
                if !f.pre_request_script.is_empty() {
                    inherited_pre.push(&f.pre_request_script);
                }
            }
            let mut inherited_post: Vec<&str> = Vec::new();
            for f in folders.iter().rev() {
                if !f.test_script.is_empty() {
                    inherited_post.push(&f.test_script);
                }
            }
            if !col.test_script.is_empty() {
                inherited_post.push(&col.test_script);
            }

            let mut hints = ExecutionHints::default();
            let req_badge = if req.protocol == RequestProtocol::Http {
                req.method.as_str()
            } else {
                req.protocol.badge_label()
            };
            if let Some(p) = &config.progress {
                if let Ok(mut guard) = p.current_label.lock() {
                    *guard = format!(
                        "[Iter {}/{}] {} {}",
                        iter + 1,
                        iterations,
                        req_badge,
                        req.name
                    );
                }
            }
            report.console.push(ConsoleLine::info(format!(
                "runner: → {} {}{}",
                req_badge,
                if folder_path.is_empty() {
                    String::new()
                } else {
                    format!("{folder_path}/")
                },
                req.name
            )));

            let ancestor = resolve_ancestor_auth(std::slice::from_ref(col), req.id);
            let ancestor_label = ancestor.as_ref().map(|(_, origin)| {
                if origin.is_collection {
                    format!("collection '{}'", origin.name)
                } else {
                    format!("folder '{}'", origin.name)
                }
            });
            let ancestor_auth = match (ancestor.as_ref(), ancestor_label.as_deref()) {
                (Some((auth, _)), Some(label)) => Some((auth, label)),
                _ => None,
            };

            let item_passed_flag: bool;
            if req.protocol == RequestProtocol::Grpc {
                let endpoint = ctx.resolve_string(&req.url);
                let grpc_method = ctx.resolve_string(&req.grpc_method);
                let body = ctx.resolve_string(&req.body);
                let hdrs = resolve_protocol_headers(req, ctx);
                let res = grpc_unary_with_headers(&endpoint, &grpc_method, &body, &hdrs);
                item_passed_flag = res.grpc_status == 0 && res.error.is_none();
                report.console.extend(res.log.iter().cloned().map(ConsoleLine::network));
                report.results.push(RunnerItemResult {
                    request_id: req.id,
                    name: req.name.clone(),
                    folder_path: folder_path.clone(),
                    method: "gRPC".into(),
                    url: format!("{endpoint}/{grpc_method}"),
                    status: if res.grpc_status >= 0 {
                        Some(if res.grpc_status == 0 { 200 } else { 500 })
                    } else {
                        None
                    },
                    elapsed_ms: Some(res.elapsed_ms),
                    passed: item_passed_flag,
                    error: res.error,
                    test_results: vec![],
                    response_headers: vec![],
                    request_body: preview_snippet(&body, 2000),
                    response_preview: preview_snippet(&res.body_json, 2000),
                    iteration: iter + 1,
                });
            } else if req.protocol == RequestProtocol::Sse {
                let url = ctx.resolve_string(&req.url);
                let hdrs = resolve_protocol_headers(req, ctx);
                let started = std::time::Instant::now();
                match sse_listen(&url, &hdrs, 5, 3000) {
                    Ok((log, events)) => {
                        item_passed_flag = true;
                        report.console.extend(log.into_iter().map(ConsoleLine::network));
                        let summary = events
                            .iter()
                            .map(|e| format!("{}: {}", e.event, e.data))
                            .collect::<Vec<_>>()
                            .join("\n");
                        report.results.push(RunnerItemResult {
                            request_id: req.id,
                            name: req.name.clone(),
                            folder_path: folder_path.clone(),
                            method: "SSE".into(),
                            url,
                            status: Some(200),
                            elapsed_ms: Some(started.elapsed().as_millis()),
                            passed: true,
                            error: None,
                            test_results: vec![],
                            response_headers: vec![],
                            request_body: String::new(),
                            response_preview: preview_snippet(&summary, 2000),
                            iteration: iter + 1,
                        });
                    }
                    Err(e) => {
                        item_passed_flag = false;
                        report.console.push(ConsoleLine::error(format!("runner: sse error {e}")));
                        report.results.push(RunnerItemResult {
                            request_id: req.id,
                            name: req.name.clone(),
                            folder_path: folder_path.clone(),
                            method: "SSE".into(),
                            url,
                            status: None,
                            elapsed_ms: Some(started.elapsed().as_millis()),
                            passed: false,
                            error: Some(e),
                            test_results: vec![],
                            response_headers: vec![],
                            request_body: String::new(),
                            response_preview: String::new(),
                            iteration: iter + 1,
                        });
                    }
                }
            } else if req.protocol != RequestProtocol::Http {
                let label = format!("{:?}", req.protocol);
                report.console.push(ConsoleLine::warn(format!(
                    "runner: skipped interactive protocol {label} for «{}»",
                    req.name
                )));
                item_passed_flag = true;
                report.results.push(RunnerItemResult {
                    request_id: req.id,
                    name: req.name.clone(),
                    folder_path: folder_path.clone(),
                    method: label.to_uppercase(),
                    url: req.url.clone(),
                    status: None,
                    elapsed_ms: Some(0),
                    passed: true,
                    error: None,
                    test_results: vec![],
                    response_headers: vec![],
                    request_body: String::new(),
                    response_preview: format!("Skipped interactive/session protocol ({label}) in batch runner."),
                    iteration: iter + 1,
                });
            } else {
                let sent_at = Utc::now();
                let mut sent = SentRequest::default();
                let result = send_request_with_options(
                    req,
                    ctx,
                    SendOptions {
                        secrets_store,
                        collection_auth: Some(&col_auth),
                        cookie_jar: Some(cookie_jar),
                        app_settings,
                        inherited_pre: inherited_pre.clone(),
                        inherited_post: inherited_post.clone(),
                        iteration_data_json: Some(&iter_json),
                        iteration: iter,
                        execution: Some(&mut hints),
                        cancel: config.cancel.clone(),
                        ancestor_auth,
                        workspace_root: config.workspace_root.as_deref(),
                        sent: Some(&mut sent),
                    },
                );

                match result {
                    Ok(view) => {
                        let passed = item_passed(&view);
                        item_passed_flag = passed;
                        // Messages arrive in one batch with the response: stamp those up to
                        // the response line with the start time, the rest with now.
                        let mut responded = false;
                        for m in &view.console_messages {
                            responded |= m.starts_with("← ");
                            let mut line = response_console_line(m, view.status);
                            if !responded {
                                line.at = sent_at;
                            }
                            report.console.push(line);
                        }
                        report.results.push(RunnerItemResult {
                            request_id: req.id,
                            name: req.name.clone(),
                            folder_path: folder_path.clone(),
                            method: req.method.as_str().into(),
                            url: view.resolved_url.clone(),
                            status: Some(view.status),
                            elapsed_ms: Some(view.elapsed_ms),
                            passed,
                            error: view.error.clone().or_else(|| view.script_error.clone()),
                            test_results: view.test_results.clone(),
                            response_headers: view.headers.clone(),
                            request_body: preview_snippet(view.sent_body.as_deref().unwrap_or(""), 2000),
                            response_preview: preview_snippet(&view.body, 2000),
                            iteration: iter + 1,
                        });
                    }
                    // Stopped by the user mid-request: neither a pass nor a failure.
                    Err(SendError::Cancelled) => {
                        report.console.push(ConsoleLine::warn(format!("runner: cancelled by user during «{}»", req.name)));
                        report.stopped = Some(format!("Cancelled by user during «{}»", req.name));
                        aborted = true;
                        break;
                    }
                    Err(e) => {
                        item_passed_flag = false;
                        report.console.push(ConsoleLine::error(format!("runner: error {e}")));
                        report.results.push(RunnerItemResult {
                            request_id: req.id,
                            name: req.name.clone(),
                            folder_path: folder_path.clone(),
                            method: req.method.as_str().into(),
                            url: if sent.url.is_empty() { req.url.clone() } else { sent.url },
                            status: None,
                            elapsed_ms: None,
                            passed: false,
                            error: Some(e.to_string()),
                            test_results: vec![],
                            response_headers: vec![],
                            request_body: unsent_body(req, ctx),
                            response_preview: String::new(),
                            iteration: iter + 1,
                        });
                    }
                }
            }

            publish_console(config.progress.as_ref(), &report, &mut console_sent);
            if let Some(p) = &config.progress {
                let seq = p.completed.fetch_add(1, Ordering::Relaxed) + 1;
                if let (Some(r), Ok(mut recent)) = (report.results.last(), p.recent.lock()) {
                    recent.push_front(RunnerLiveItem {
                        seq,
                        iteration: r.iteration,
                        method: r.method.clone(),
                        folder_path: r.folder_path.clone(),
                        name: r.name.clone(),
                        passed: r.passed,
                        status: r.status,
                        elapsed_ms: r.elapsed_ms,
                        tests_passed: r.test_results.iter().filter(|t| t.passed).count(),
                        tests_total: r.test_results.len(),
                        error: r.error.clone(),
                    });
                    recent.truncate(LIVE_RESULTS_CAP);
                }
                if item_passed_flag {
                    p.passed.fetch_add(1, Ordering::Relaxed);
                } else {
                    p.failed.fetch_add(1, Ordering::Relaxed);
                }
            }

            if config.stop_on_error && !item_passed_flag {
                report.console.push(ConsoleLine::warn("runner: stop_on_error triggered — aborting run"));
                report.stopped = Some(format!("Stopped on first failure («{}»)", req.name));
                aborted = true;
                break;
            }

            if hints.skip_request {
                report.console.push(ConsoleLine::info("runner: skipRequest noted"));
            }
            if let Some(nr) = hints.next_request {
                next_override = Some(nr);
                delay_unless_cancelled(config.delay_ms, config.cancel.as_ref());
                continue;
            }

            i += 1;
            if i < scoped_requests.len() {
                delay_unless_cancelled(config.delay_ms, config.cancel.as_ref());
            }
        }
        if !aborted && iter + 1 < iterations {
            delay_unless_cancelled(config.delay_ms, config.cancel.as_ref());
        }
    }

    report.console.push(ConsoleLine::info(format!(
        "runner: {} — {} passed, {} failed",
        report.stopped.as_deref().unwrap_or("done"),
        report.passed_count(),
        report.failed_count()
    )));
    publish_console(config.progress.as_ref(), &report, &mut console_sent);
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::collection::{CollectionItem, Folder};
    use crate::core::request::HttpMethod;

    #[test]
    fn ordered_requests_with_folders_preserves_hierarchy() {
        let mut col = Collection::new("Hierarchy");
        col.add_request(RequestDraft {
            name: "RootReq".into(),
            ..Default::default()
        });
        let mut sub = Folder::new("V1");
        sub.add_request(RequestDraft {
            name: "Nested".into(),
            ..Default::default()
        });
        let mut parent = Folder::new("Users");
        parent.items.push(CollectionItem::Folder(sub));
        col.items.push(CollectionItem::Folder(parent));

        let rows = ordered_requests_with_folders(&col);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "");
        assert_eq!(rows[0].1.name, "RootReq");
        assert_eq!(rows[1].0, "Users/V1");
        assert_eq!(rows[1].1.name, "Nested");
    }

    #[test]
    fn runner_report_assertion_and_duration_metrics() {
        let rep = RunnerReport {
            results: vec![
                RunnerItemResult {
                    request_id: Uuid::new_v4(),
                    name: "A".into(),
                    folder_path: "Auth".into(),
                    method: "GET".into(),
                    url: "http://localhost".into(),
                    status: Some(200),
                    elapsed_ms: Some(15),
                    passed: true,
                    error: None,
                    test_results: vec![
                        TestResult { name: "t1".into(), passed: true, message: "ok".into() },
                        TestResult { name: "t2".into(), passed: true, message: "ok".into() },
                    ],
                    response_headers: vec![],
                    request_body: String::new(),
                    response_preview: "{}".into(),
                    iteration: 1,
                },
                RunnerItemResult {
                    request_id: Uuid::new_v4(),
                    name: "B".into(),
                    folder_path: String::new(),
                    method: "POST".into(),
                    url: "http://localhost".into(),
                    status: Some(500),
                    elapsed_ms: Some(25),
                    passed: false,
                    error: None,
                    test_results: vec![
                        TestResult { name: "t3".into(), passed: false, message: "500".into() },
                    ],
                    response_headers: vec![],
                    request_body: String::new(),
                    response_preview: "err".into(),
                    iteration: 1,
                },
            ],
            console: vec![],
            stopped: None,
        };
        assert_eq!(rep.total_duration_ms(), 40);
        assert_eq!(rep.avg_duration_ms(), 20);
        assert_eq!(rep.p95_duration_ms(), 25);
        assert_eq!(rep.max_duration_ms(), Some((25, "B")));
        assert_eq!(rep.total_assertions(), 3);
        assert_eq!(rep.passed_assertions(), 2);
        assert_eq!(rep.failed_assertions(), 1);
    }

    #[test]
    fn throwing_test_script_is_an_error_on_a_200_response() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = sock.read(&mut [0u8; 4096]);
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .unwrap();
        });
        let mut col = Collection::new("Broken script");
        col.add_request(RequestDraft {
            name: "Broken".into(),
            url,
            test_script: "pm.test('ok', () => {}); notDefinedHelper();".into(),
            ..Default::default()
        });
        let rep = run_collection_with_config(
            &col,
            &mut VariableContext::default(),
            &mut CookieJar::default(),
            None,
            None,
            &RunnerConfig::default(),
        );
        server.join().unwrap();
        let r = &rep.results[0];
        assert_eq!(r.status, Some(200));
        assert!(!r.passed);
        assert!(r.error.as_deref().unwrap_or("").contains("notDefinedHelper"), "{:?}", r.error);
    }

    #[test]
    fn custom_order_and_cancellation_work() {
        let mut col = Collection::new("CustomOrder");
        let r_a = RequestDraft {
            name: "First".into(),
            protocol: RequestProtocol::WebSocket,
            url: "ws://127.0.0.1:1".into(),
            ..Default::default()
        };
        let r_b = RequestDraft {
            name: "Second".into(),
            protocol: RequestProtocol::WebSocket,
            url: "ws://127.0.0.1:2".into(),
            ..Default::default()
        };
        let r_c = RequestDraft {
            name: "Third".into(),
            protocol: RequestProtocol::WebSocket,
            url: "ws://127.0.0.1:3".into(),
            ..Default::default()
        };
        let id_a = r_a.id;
        let id_c = r_c.id;
        col.add_request(r_a);
        col.add_request(r_b);
        col.add_request(r_c);

        let mut ctx = VariableContext::default();
        let mut jar = CookieJar::default();
        // Run C then A (skipping B)
        let rep = run_collection_with_config(
            &col,
            &mut ctx,
            &mut jar,
            None,
            None,
            &RunnerConfig {
                selected_request_ids: vec![id_c, id_a],
                ..Default::default()
            },
        );
        assert_eq!(rep.results.len(), 2);
        assert_eq!(rep.results[0].name, "Third");
        assert_eq!(rep.results[1].name, "First");

        // Pre-set cancel stops immediately
        let cancel_flag = Arc::new(AtomicBool::new(true));
        let rep_c = run_collection_with_config(
            &col,
            &mut ctx,
            &mut jar,
            None,
            None,
            &RunnerConfig {
                cancel: Some(cancel_flag),
                ..Default::default()
            },
        );
        assert!(rep_c.results.is_empty());
        assert!(rep_c.console.iter().any(|l| l.message.contains("cancelled")));
    }

    #[test]
    fn response_console_lines_get_levels() {
        use crate::core::ConsoleLevel::{Error, Network, Script};
        let level = |m, status| response_console_line(m, status).level;
        assert_eq!(level("→ POST http://x", 500), Network);
        assert_eq!(level("← 201 Created (1 ms, 5 bytes)", 201), Network);
        assert_eq!(level("← 500 Internal Server Error", 500), Error);
        assert_eq!(level("tests/console: → done", 200), Script);
    }

    #[test]
    fn small_selection_may_loop_past_one_hundred() {
        let mut col = Collection::new("LongLoop");
        col.add_request(RequestDraft {
            name: "Self".into(),
            url: "http://127.0.0.1:1/nope".into(),
            pre_request_script: r#"const n = Number(pm.environment.get("n") || 0) + 1;
                pm.environment.set("n", String(n));
                if (n < 120) pm.execution.setNextRequest("Self");"#
                .into(),
            ..Default::default()
        });
        let rep = run_collection_with_config(
            &col,
            &mut VariableContext::default(),
            &mut CookieJar::default(),
            None,
            None,
            &RunnerConfig::default(),
        );
        assert_eq!(rep.results.len(), 120);
        assert_eq!(rep.stopped, None);
    }

    #[test]
    fn csv_rows_support_quoted_commas_and_quotes() {
        let rows = parse_data_rows("name, city\n\"Doe, Jane\",Hue\nBob,\"the \"\"big\"\" one\"\nAn\n").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["name"], "Doe, Jane");
        assert_eq!(rows[0]["city"], "Hue");
        assert_eq!(rows[1]["city"], "the \"big\" one");
        assert_eq!(rows[2]["city"], "");

        let rows = parse_data_rows("note,id\r\n\"line one\r\nline two\",1\r\n\r\nplain,2\r\n\" pad \",3\r\n").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["note"], "line one\r\nline two");
        assert_eq!(rows[0]["id"], "1");
        assert_eq!(rows[1]["note"], "plain");
        assert_eq!(rows[2]["note"], " pad ");
    }

    #[test]
    fn run_timeout_overrides_the_request_timeout() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        // Answers each request after 400 ms.
        std::thread::spawn(move || {
            for sock in listener.incoming() {
                let mut sock = sock.unwrap();
                std::thread::spawn(move || {
                    let _ = sock.read(&mut [0u8; 4096]);
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
                });
            }
        });
        let passes = |own: u64, run: Option<u64>| {
            let mut req = RequestDraft { name: "Slow".into(), url: url.clone(), ..Default::default() };
            req.settings.timeout_ms = own;
            let mut col = Collection::new("Slow");
            col.add_request(req);
            let cfg = RunnerConfig { timeout_ms: run, ..Default::default() };
            let rep = run_collection_with_config(
                &col,
                &mut VariableContext::default(),
                &mut CookieJar::default(),
                None,
                None,
                &cfg,
            );
            rep.results[0].passed
        };
        assert!(!passes(100, None), "the request's own timeout applies");
        assert!(passes(100, Some(0)), "0 waits without a limit");
        assert!(!passes(30_000, Some(100)), "a shorter run timeout wins");
    }

    #[test]
    fn stop_cuts_delay_short_and_console_streams_live() {
        let mut col = Collection::new("Delay");
        for n in ["A", "B"] {
            col.add_request(RequestDraft {
                name: n.into(),
                url: "http://127.0.0.1:1/nope".into(),
                ..Default::default()
            });
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(RunnerProgress::default());
        let (flag, live) = (cancel.clone(), progress.clone());
        let watcher = thread::spawn(move || {
            // The first result is published before the 10 s delay starts.
            while live.completed.load(Ordering::Relaxed) == 0 {
                thread::sleep(Duration::from_millis(5));
            }
            let early = live.take_console();
            flag.store(true, Ordering::SeqCst);
            early
        });
        let started = std::time::Instant::now();
        let rep = run_collection_with_config(
            &col,
            &mut VariableContext::default(),
            &mut CookieJar::default(),
            None,
            None,
            &RunnerConfig {
                delay_ms: 10_000,
                cancel: Some(cancel),
                progress: Some(progress.clone()),
                ..Default::default()
            },
        );
        let early = watcher.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        assert_eq!(rep.results.len(), 1);
        assert_eq!(rep.stopped.as_deref(), Some("Cancelled by user"));
        assert!(early.iter().any(|l| l.message.contains("→ GET A")), "{early:?}");
        let mut streamed = early;
        streamed.extend(progress.take_console());
        let all: Vec<_> = rep.console.iter().map(|l| &l.message).collect();
        assert_eq!(streamed.iter().map(|l| &l.message).collect::<Vec<_>>(), all);
    }

    #[test]
    fn cancel_mid_request_is_not_a_failure() {
        // Accepts the connection (backlog) but never answers.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut col = Collection::new("Cancel");
        col.add_request(RequestDraft {
            name: "Hangs".into(),
            url: format!("http://{}/", server.local_addr().unwrap()),
            ..Default::default()
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(RunnerProgress::default());
        let flag = cancel.clone();
        let stopper = thread::spawn(move || {
            // Cancel only once the request is really in flight.
            let conn = server.accept().unwrap();
            flag.store(true, Ordering::SeqCst);
            (server, conn)
        });
        let rep = run_collection_with_config(
            &col,
            &mut VariableContext::default(),
            &mut CookieJar::default(),
            None,
            None,
            &RunnerConfig {
                iterations: 2,
                cancel: Some(cancel),
                progress: Some(progress.clone()),
                ..Default::default()
            },
        );
        let _keep_open = stopper.join().unwrap();
        assert!(rep.results.is_empty());
        assert_eq!(progress.snapshot().failed, 0);
        assert!(rep.console.iter().any(|l| l.message.contains("during «Hangs»")));
        assert_eq!(rep.stopped.as_deref(), Some("Cancelled by user during «Hangs»"));
    }

    #[test]
    fn runner_preset_playlist_with_declarative_auto_chaining() {
        use std::io::{Read, Write};
        use crate::core::{Capture, CaptureSource, HttpMethod, KeyValue, RunnerPreset};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let (status, headers, body) = if first_line.starts_with("POST /users ") {
                    ("201 Created", "", r#"{"data":{"id":42}}"#)
                } else if first_line.starts_with("POST /login?userId=42 ") {
                    ("200 OK", "X-Auth-Token: tok-99\r\n", r#"{"ok":true}"#)
                } else if first_line.starts_with("POST /posts ")
                    && req.to_ascii_lowercase().contains("authorization: bearer tok-99")
                {
                    ("201 Created", "", r#"{"postId":7}"#)
                } else {
                    ("400 Bad Request", "", r#"{"error":"unexpected request"}"#)
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let mut col = Collection::new("Social");
        let create_user = RequestDraft {
            name: "Create User".into(),
            method: HttpMethod::Post,
            url: format!("http://{addr}/users"),
            captures: vec![Capture::new("userId", CaptureSource::Body, "$.data.id")],
            ..Default::default()
        };
        let login = RequestDraft {
            name: "Login".into(),
            method: HttpMethod::Post,
            url: format!("http://{addr}/login?userId={{{{userId}}}}"),
            captures: vec![Capture::new("token", CaptureSource::Header, "X-Auth-Token")],
            ..Default::default()
        };
        let create_post = RequestDraft {
            name: "Create Post".into(),
            method: HttpMethod::Post,
            url: format!("http://{addr}/posts"),
            headers: vec![KeyValue::new("Authorization", "Bearer {{token}}")],
            captures: vec![Capture::new("postId", CaptureSource::Body, "postId")],
            ..Default::default()
        };
        let unrelated = RequestDraft {
            name: "Unrelated".into(),
            method: HttpMethod::Get,
            url: format!("http://{addr}/unrelated"),
            ..Default::default()
        };

        let playlist_ids = vec![create_user.id, login.id, create_post.id];
        col.add_request(unrelated);
        col.add_request(create_user);
        col.add_request(login);
        col.add_request(create_post);
        col.runner_presets.push(RunnerPreset {
            id: Uuid::new_v4(),
            name: "Auth + Post Flow".into(),
            request_ids: playlist_ids.clone(),
            iterations: 1,
            delay_ms: 0,
            data_file: String::new(),
            stop_on_error: true,
            persist_vars: true,
        });

        // Prove persistence via JSON round-trip.
        let json = serde_json::to_string(&col).unwrap();
        let col_rt: Collection = serde_json::from_str(&json).unwrap();
        assert_eq!(col_rt.runner_presets.len(), 1);
        let preset = &col_rt.runner_presets[0];
        assert_eq!(preset.name, "Auth + Post Flow");
        assert_eq!(preset.request_ids, playlist_ids);

        let mut ctx = VariableContext::default();
        let mut jar = CookieJar::default();
        let rep = run_collection_with_config(
            &col_rt,
            &mut ctx,
            &mut jar,
            None,
            None,
            &RunnerConfig {
                iterations: preset.iterations,
                delay_ms: preset.delay_ms,
                data_file: preset.data_file.clone(),
                selected_request_ids: preset.request_ids.clone(),
                stop_on_error: preset.stop_on_error,
                ..Default::default()
            },
        );
        server.join().unwrap();

        assert_eq!(rep.results.len(), 3);
        assert_eq!(rep.results[0].name, "Create User");
        assert_eq!(rep.results[1].name, "Login");
        assert_eq!(rep.results[2].name, "Create Post");
        assert_eq!(rep.passed_count(), 3);
        assert_eq!(rep.failed_count(), 0);
        assert_eq!(ctx.environment.get("userId").map(String::as_str), Some("42"));
        assert_eq!(ctx.environment.get("token").map(String::as_str), Some("tok-99"));
        assert_eq!(ctx.environment.get("postId").map(String::as_str), Some("7"));
    }

    #[test]
    fn progress_tracks_position_and_runs_with_set_next_request() {
        let run = |second_script: &str| {
            let mut col = Collection::new("Loop");
            for (name, script) in [("A", ""), ("B", second_script), ("C", "")] {
                col.add_request(RequestDraft {
                    name: name.into(),
                    url: "http://127.0.0.1:1/nope".into(),
                    pre_request_script: script.into(),
                    ..Default::default()
                });
            }
            let progress = Arc::new(RunnerProgress::default());
            let rep = run_collection_with_config(
                &col,
                &mut VariableContext::default(),
                &mut CookieJar::default(),
                None,
                None,
                &RunnerConfig {
                    progress: Some(progress.clone()),
                    ..Default::default()
                },
            );
            let snap = progress.snapshot();
            assert_eq!(rep.stopped, None);
            // Live view mirrors the report, newest first, including repeated requests.
            let live: Vec<_> = snap.recent.iter().rev().map(|r| (r.seq, &r.name)).collect();
            let full: Vec<_> = rep.results.iter().enumerate().map(|(i, r)| (i + 1, &r.name)).collect();
            assert_eq!(live, full);
            (rep.results.len(), snap.completed, snap.position, snap.total)
        };
        // B jumps back to A once: A B A B C
        let back = r#"if (!pm.environment.get("looped")) {
            pm.environment.set("looped", "1");
            pm.execution.setNextRequest("A");
        }"#;
        assert_eq!(run(back), (5, 5, 3, 3));
        assert_eq!(run(""), (3, 3, 3, 3));
    }

    #[test]
    fn stop_on_error_and_folder_filter_short_circuit() {
        let mut col = Collection::new("FilterStop");
        let r_skip = RequestDraft {
            name: "SkipOther".into(),
            protocol: RequestProtocol::WebSocket,
            url: "ws://127.0.0.1:1".into(),
            ..Default::default()
        };
        let mut f_target = Folder::new("API");
        let r_fail = RequestDraft {
            name: "FirstFail".into(),
            method: HttpMethod::Get,
            url: "http://127.0.0.1:1/nope".into(),
            ..Default::default()
        };
        let r_after = RequestDraft {
            name: "ShouldNotRun".into(),
            protocol: RequestProtocol::WebSocket,
            url: "ws://127.0.0.1:1".into(),
            ..Default::default()
        };
        f_target.add_request(r_fail.clone());
        f_target.add_request(r_after);
        col.add_request(r_skip);
        col.items.push(CollectionItem::Folder(f_target));

        let mut ctx = VariableContext::default();
        let mut jar = CookieJar::default();
        let rep = run_collection_with_config(
            &col,
            &mut ctx,
            &mut jar,
            None,
            None,
            &RunnerConfig {
                iterations: 2,
                folder_filter: Some("API".into()),
                stop_on_error: true,
                ..Default::default()
            },
        );
        // Folder filter drops SkipOther, stop_on_error stops after FirstFail in iteration 1!
        assert_eq!(rep.results.len(), 1);
        assert_eq!(rep.results[0].name, "FirstFail");
        assert_eq!(rep.results[0].folder_path, "API");
        assert!(!rep.results[0].passed);
        assert!(rep.stopped.is_some_and(|s| s.contains("first failure")));
    }

    #[test]
    fn uploaded_files_are_read_from_the_data_folder() {
        use std::io::{Read, Write};
        let root = std::env::temp_dir().join(format!("blitz_runner_files_{}", Uuid::new_v4()));
        std::fs::create_dir_all(root.join("assets/payloads")).unwrap();
        std::fs::write(root.join("assets/payloads/a.txt"), "uploaded-content").unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut got = String::new();
            let mut buf = [0u8; 4096];
            while !got.contains("uploaded-content") {
                match sock.read(&mut buf) {
                    Ok(n) if n > 0 => got.push_str(&String::from_utf8_lossy(&buf[..n])),
                    _ => break,
                }
            }
            let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            got
        });
        let mut col = Collection::new("Files");
        col.add_request(RequestDraft {
            method: crate::core::HttpMethod::Post,
            url,
            body_mode: crate::core::BodyMode::FormData,
            body_formdata: vec![crate::core::FormDataField {
                key: "f".into(),
                value: "assets/payloads/a.txt".into(),
                enabled: true,
                is_file: true,
                content_type: None,
            }],
            ..Default::default()
        });
        let cfg = RunnerConfig { workspace_root: Some(root.clone()), ..Default::default() };
        let rep = run_collection_with_config(
            &col,
            &mut VariableContext::default(),
            &mut CookieJar::default(),
            None,
            None,
            &cfg,
        );
        let _ = std::fs::remove_dir_all(&root);
        assert!(rep.results[0].passed, "{:?}", rep.results[0].error);
        assert!(server.join().unwrap().contains("uploaded-content"));
    }
}
