//! Past Collection Runner runs: one JSON file per run in `<data root>/runs/<collection id>/`.
//! Local only, never written to the Git sync clone.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::json_store::is_read_only;
use super::StorageError;
use crate::runtime::RunnerReport;

/// Runs kept per collection; the oldest are deleted first.
pub const MAX_RUNS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    pub at: DateTime<Utc>,
    /// Name at the time of the run; empty = no environment.
    pub environment: String,
    pub report: RunnerReport,
}

/// One line of the History tab.
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub path: PathBuf,
    pub at: DateTime<Utc>,
    pub environment: String,
    pub passed: usize,
    pub failed: usize,
    pub duration_ms: u128,
    pub stopped: bool,
}

fn runs_dir(root: &Path, collection: Uuid) -> PathBuf {
    root.join("runs").join(collection.to_string())
}

/// Run files, newest first (the name starts with the zero-padded start time).
fn run_files(root: &Path, collection: Uuid) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(runs_dir(root, collection))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files.reverse();
    files
}

pub fn save_run(root: &Path, collection: Uuid, run: &RunRecord) -> Result<(), StorageError> {
    if is_read_only() || root.as_os_str().is_empty() {
        return Ok(());
    }
    let dir = runs_dir(root, collection);
    fs::create_dir_all(&dir)?;
    let name = format!("{:014}-{}", run.at.timestamp_millis(), Uuid::new_v4().simple());
    let tmp = dir.join(format!("{name}.tmp"));
    fs::write(&tmp, serde_json::to_string(run)?)?;
    fs::rename(&tmp, dir.join(format!("{name}.json")))?;
    for old in run_files(root, collection).iter().skip(MAX_RUNS) {
        fs::remove_file(old)?;
    }
    Ok(())
}

pub fn load_run(path: &Path) -> Result<RunRecord, StorageError> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

/// Unreadable files are left out.
// ponytail: reads every full record (at most MAX_RUNS); store summaries apart if that gets slow.
pub fn list_runs(root: &Path, collection: Uuid) -> Vec<RunSummary> {
    run_files(root, collection)
        .into_iter()
        .filter_map(|path| {
            let run = load_run(&path).ok()?;
            Some(RunSummary {
                path,
                at: run.at,
                environment: run.environment,
                passed: run.report.passed_count(),
                failed: run.report.failed_count(),
                duration_ms: run.report.total_duration_ms(),
                stopped: run.report.stopped.is_some(),
            })
        })
        .collect()
}

pub fn clear_runs(root: &Path, collection: Uuid) -> Result<(), StorageError> {
    for file in run_files(root, collection) {
        fs::remove_file(file)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_runs_of_each_collection() {
        let root = std::env::temp_dir().join(format!("blitz-runs-{}", Uuid::new_v4()));
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let run = |i: i64| RunRecord {
            at: DateTime::from_timestamp(1_700_000_000 + i, 0).unwrap(),
            environment: format!("env {i}"),
            report: RunnerReport {
                stopped: (i % 2 == 0).then(|| "Cancelled".to_string()),
                ..Default::default()
            },
        };
        let last = MAX_RUNS as i64 + 2;
        for i in 0..=last {
            save_run(&root, a, &run(i)).unwrap();
        }
        save_run(&root, b, &run(1)).unwrap();
        fs::write(runs_dir(&root, b).join("broken.json"), "{").unwrap();

        let runs = list_runs(&root, a);
        assert_eq!(runs.len(), MAX_RUNS);
        assert_eq!(runs[0].environment, format!("env {last}"));
        assert_eq!(load_run(&runs[0].path).unwrap(), run(last));
        assert_eq!(list_runs(&root, b).len(), 1);

        clear_runs(&root, a).unwrap();
        assert!(list_runs(&root, a).is_empty());
        assert_eq!(list_runs(&root, b).len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }
}
