//! Screenshots of runner steps, taken by Blitz itself.
//!
//! A headless run (MCP / CLI) has no window, so after the run finishes we hand the
//! steps to a short-lived `blitz __capture <job.json>` child. That child opens an
//! unfocused Blitz window, renders each step with the app's own styles, snapshots the
//! webview through the OS API (no screen-recording permission) and writes PNGs plus a
//! manifest. Requests are never re-sent: the child only renders recorded results.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::runtime::runner::{RunnerItemResult, RunnerReport};

/// Hidden subcommand the parent uses to start the capture window.
pub const CAPTURE_SUBCOMMAND: &str = "__capture";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotMode {
    #[default]
    None,
    Failed,
    All,
}

impl ScreenshotMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "off" | "false" | "no" => Some(Self::None),
            "failed" | "fail" | "failures" => Some(Self::Failed),
            "all" | "on" | "true" | "yes" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Failed => "failed",
            Self::All => "all",
        }
    }

    fn wants(self, r: &RunnerItemResult) -> bool {
        match self {
            Self::None => false,
            Self::Failed => !r.passed,
            Self::All => true,
        }
    }
}

/// Process-wide default, set by `blitz mcp --screenshots <mode>`.
static DEFAULT_MODE: AtomicU8 = AtomicU8::new(0);

pub fn set_default_mode(mode: ScreenshotMode) {
    DEFAULT_MODE.store(mode as u8, Ordering::Relaxed);
}

pub fn default_mode() -> ScreenshotMode {
    match DEFAULT_MODE.load(Ordering::Relaxed) {
        1 => ScreenshotMode::Failed,
        2 => ScreenshotMode::All,
        _ => ScreenshotMode::None,
    }
}

/// Per-call value if given, otherwise the server default.
pub fn resolve_mode(arg: Option<&str>) -> Result<ScreenshotMode, String> {
    match arg {
        Some(s) => ScreenshotMode::parse(s)
            .ok_or_else(|| format!("Invalid screenshots value '{s}'. Use none, failed or all.")),
        None => Ok(default_mode()),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureStep {
    /// Index into `CaptureJob::results` (= row in the Runner results list).
    pub index: usize,
    pub file: PathBuf,
}

/// How the run was configured, for the Runner's left column.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunSetup {
    /// `None` = no environment.
    pub environment: Option<crate::core::Environment>,
    /// Full folder path; `None` = all folders.
    pub folder: Option<String>,
    pub iterations: usize,
    pub delay_ms: u64,
}

/// What the capture window loads into the real Runner results screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureJob {
    pub collection_id: Option<uuid::Uuid>,
    /// Set when the collection is not in the app's data (CLI runs a file); shown
    /// in memory only.
    #[serde(default)]
    pub collection: Option<crate::core::Collection>,
    #[serde(default)]
    pub setup: RunSetup,
    pub results: Vec<RunnerItemResult>,
    /// `request_body` of each result, which `RunnerItemResult` leaves out of its JSON.
    #[serde(default)]
    pub request_bodies: Vec<String>,
    pub steps: Vec<CaptureStep>,
    /// Single-request shot: the request tab with this response, instead of the
    /// Runner results screen.
    #[serde(default)]
    pub request: Option<RequestShot>,
    pub manifest: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestShot {
    pub draft: crate::core::RequestDraft,
    pub response: crate::core::ResponseView,
    pub file: PathBuf,
}

impl CaptureJob {
    pub fn report(&self) -> RunnerReport {
        let mut results = self.results.clone();
        for (r, body) in results.iter_mut().zip(&self.request_bodies) {
            r.request_body = body.clone();
        }
        RunnerReport {
            results,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CaptureManifest {
    /// Step index → written PNG.
    pub shots: Vec<(usize, PathBuf)>,
    pub errors: Vec<String>,
}

/// Outcome handed back to MCP / CLI.
#[derive(Debug, Default)]
pub struct CaptureOutcome {
    pub dir: Option<PathBuf>,
    pub shots: Vec<(usize, PathBuf)>,
    pub error: Option<String>,
}

impl CaptureOutcome {
    pub fn path_for(&self, index: usize) -> Option<&Path> {
        self.shots
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, p)| p.as_path())
    }
}

/// Steps of `report` that `mode` asks for, with their target file names.
pub fn plan_steps(report: &RunnerReport, mode: ScreenshotMode, dir: &Path) -> Vec<CaptureStep> {
    report
        .results
        .iter()
        .enumerate()
        .filter(|(_, r)| mode.wants(r))
        .map(|(index, r)| CaptureStep {
            index,
            file: dir.join(format!("{:03}-{}.png", index + 1, slug(&r.name))),
        })
        .collect()
}

fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() {
        "step".into()
    } else {
        s.chars().take(48).collect()
    }
}

fn new_capture_dir(base: Option<&Path>) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    base.map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("blitz-captures"))
        .join(stamp.to_string())
}

/// Render and snapshot the selected steps in a separate Blitz window.
/// Never fails the run: problems come back in `CaptureOutcome::error`.
pub fn capture_report(
    report: &RunnerReport,
    collection_id: Option<uuid::Uuid>,
    collection: Option<&crate::core::Collection>,
    setup: RunSetup,
    mode: ScreenshotMode,
    base_dir: Option<&Path>,
) -> CaptureOutcome {
    if mode == ScreenshotMode::None {
        return CaptureOutcome::default();
    }
    let dir = new_capture_dir(base_dir);
    let steps = plan_steps(report, mode, &dir);
    if steps.is_empty() {
        return CaptureOutcome::default();
    }
    let job = CaptureJob {
        collection_id,
        collection: collection.cloned(),
        setup,
        results: report.results.clone(),
        request_bodies: report.results.iter().map(|r| r.request_body.clone()).collect(),
        steps,
        request: None,
        manifest: dir.join("manifest.json"),
    };
    match run_capture_child(job, &dir) {
        Ok(m) => CaptureOutcome {
            dir: Some(dir),
            shots: m.shots,
            error: (!m.errors.is_empty()).then(|| m.errors.join("; ")),
        },
        Err(e) => CaptureOutcome {
            dir: Some(dir),
            shots: Vec::new(),
            error: Some(e),
        },
    }
}

/// Snapshot the request tab showing `response` (blitz_send_request / execute_http).
/// `passed` is whether the send counts as a success, for `ScreenshotMode::Failed`.
pub fn capture_request(
    draft: &crate::core::RequestDraft,
    response: &crate::core::ResponseView,
    collection_id: Option<uuid::Uuid>,
    passed: bool,
    mode: ScreenshotMode,
    base_dir: Option<&Path>,
) -> CaptureOutcome {
    let wanted = match mode {
        ScreenshotMode::None => false,
        ScreenshotMode::Failed => !passed,
        ScreenshotMode::All => true,
    };
    if !wanted {
        return CaptureOutcome::default();
    }
    let dir = new_capture_dir(base_dir);
    let file = dir.join(format!("{}.png", slug(&draft.name)));
    let job = CaptureJob {
        collection_id,
        collection: None,
        setup: RunSetup::default(),
        results: Vec::new(),
        request_bodies: Vec::new(),
        steps: Vec::new(),
        request: Some(RequestShot {
            draft: draft.clone(),
            response: response.clone(),
            file,
        }),
        manifest: dir.join("manifest.json"),
    };
    match run_capture_child(job, &dir) {
        Ok(m) => CaptureOutcome {
            dir: Some(dir),
            shots: m.shots,
            error: (!m.errors.is_empty()).then(|| m.errors.join("; ")),
        },
        Err(e) => CaptureOutcome {
            dir: Some(dir),
            shots: Vec::new(),
            error: Some(e),
        },
    }
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn run_capture_child(job: CaptureJob, dir: &Path) -> Result<CaptureManifest, String> {
    // The job holds full requests and responses; only the PNGs should stay behind.
    let _cleanup = RemoveOnDrop(dir.join("job.json"));
    run_capture_job(job, dir)
}

fn run_capture_job(job: CaptureJob, dir: &Path) -> Result<CaptureManifest, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let job_path = dir.join("job.json");
    let manifest = job.manifest.clone();
    // The window boots the full workbench (splash included) before the first shot.
    let budget = Duration::from_secs(30 + 2 * job.steps.len() as u64);
    let body = serde_json::to_vec(&job).map_err(|e| e.to_string())?;
    std::fs::write(&job_path, body).map_err(|e| format!("cannot write capture job: {e}"))?;

    let exe = std::env::current_exe().map_err(|e| format!("cannot locate blitz binary: {e}"))?;
    // stdout must stay clean: in MCP mode it carries the JSON-RPC stream.
    let mut child = Command::new(exe)
        .arg(CAPTURE_SUBCOMMAND)
        .arg(&job_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start capture window: {e}"))?;

    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > budget => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "capture window did not finish within {}s (is a desktop session available?)",
                    budget.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("capture window failed: {e}")),
        }
    }
    let text = std::fs::read_to_string(&manifest)
        .map_err(|_| "capture window exited without writing screenshots (no display?)".to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("bad capture manifest: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn item(name: &str, passed: bool) -> RunnerItemResult {
        RunnerItemResult {
            request_id: Uuid::new_v4(),
            name: name.into(),
            folder_path: String::new(),
            method: "GET".into(),
            url: String::new(),
            status: Some(if passed { 200 } else { 500 }),
            elapsed_ms: None,
            passed,
            error: None,
            test_results: Vec::new(),
            response_headers: Vec::new(),
            request_body: String::new(),
            response_preview: String::new(),
            iteration: 1,
        }
    }

    #[test]
    fn mode_parsing_and_step_selection() {
        assert_eq!(ScreenshotMode::parse("Failed"), Some(ScreenshotMode::Failed));
        assert_eq!(ScreenshotMode::parse("off"), Some(ScreenshotMode::None));
        assert_eq!(ScreenshotMode::parse("sometimes"), None);
        assert!(resolve_mode(Some("bogus")).is_err());

        let report = RunnerReport {
            results: vec![item("List todos", true), item("Missing todo (404)", false)],
            ..Default::default()
        };
        let dir = Path::new("/tmp/x");
        let failed = plan_steps(&report, ScreenshotMode::Failed, dir);
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].index, 1);
        assert_eq!(failed[0].file, dir.join("002-missing-todo-404.png"));
        assert_eq!(plan_steps(&report, ScreenshotMode::All, dir).len(), 2);
        assert!(plan_steps(&report, ScreenshotMode::None, dir).is_empty());
        assert!(capture_report(&report, None, None, RunSetup::default(), ScreenshotMode::None, None).dir.is_none());
    }

    #[test]
    fn request_bodies_reach_the_window_but_not_exported_json() {
        let mut r = item("Login", true);
        r.request_body = r#"{"password":"x"}"#.into();
        assert!(!serde_json::to_string(&r).unwrap().contains("password"));
        let job = CaptureJob {
            collection_id: None,
            collection: None,
            setup: RunSetup::default(),
            request_bodies: vec![r.request_body.clone()],
            results: vec![r.clone()],
            steps: Vec::new(),
            request: None,
            manifest: PathBuf::new(),
        };
        let back: CaptureJob = serde_json::from_str(&serde_json::to_string(&job).unwrap()).unwrap();
        assert_eq!(back.report().results[0], r);
    }
}
