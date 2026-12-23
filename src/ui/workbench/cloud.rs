use std::path::{Path, PathBuf};
use uuid::Uuid;

use dioxus::prelude::*;

use crate::core::{
    detect_git_conflicts, find_environment, find_request_across,
    get_team_activity_ex, is_git_repo, is_rebase_in_progress, link_folder, open_in_file_manager,
    pull_workspace, push_workspace, refresh_status, switch_git_workspace, sync_environment,
    AppSettings, CloudSyncSettings,
};
use crate::core::cloud_sync::{LoadedWorkspaceTree, SyncedWorkspace};
use crate::storage::JsonStore;
use crate::ui::workbench::state::{sync_env_vars, WorkbenchState};
use crate::ui::{ConflictState, ToastLevel};

pub fn open_conflicts_if_any(
    mut st: WorkbenchState,
    clone_path: PathBuf,
    conflicts: Vec<String>,
    rebasing: bool,
) -> bool {
    if conflicts.is_empty() && !rebasing {
        return false;
    }
    let count = conflicts.len();
    st.conflict_state.set(Some(ConflictState {
        clone_path,
        files: conflicts,
        selected_idx: 0,
    }));
    st.active_request_id.set(None);
    st.editing_collection_id.set(None);
    st.show_settings.set(false);
    st.show_team.set(false);
    let msg = if count > 0 {
        format!("⚔️ Merge conflicts detected in {count} file(s)!")
    } else {
        "⚔️ Unfinished rebase in progress — resolve or abort rebase".into()
    };
    st.status_msg.set(msg.clone());
    st.log_warn(format!("☁ [Cloud] {msg}"));
    true
}

fn check_clone_conflicts(clone_path: &Path) -> (Vec<String>, bool) {
    let conflicts = detect_git_conflicts(clone_path).unwrap_or_default();
    let rebasing = is_rebase_in_progress(clone_path);
    (conflicts, rebasing)
}

pub fn switch_to_env(mut st: WorkbenchState, new_id: Option<Uuid>) {
    let envs = (st.environments)();
    st.active_env_id.set(new_id);
    st.editing_env_id.set(new_id);
    let mut v = (st.vars)();
    sync_env_vars(&envs, new_id, &mut v);
    st.vars.set(v);
    st.persist();
    st.env_switch_overlay.set(None);
}

pub fn sync_selected_env(mut st: WorkbenchState, id: Uuid) {
    if (st.cloud_busy)() {
        return;
    }
    let envs = (st.environments)();
    let Some(env) = envs.iter().find(|e| e.id == id) else {
        st.status_msg.set("sync: env not found".into());
        return;
    };
    let env_name = env.name.clone();
    if env_name.trim().eq_ignore_ascii_case("Local") {
        st.status_msg.set(
            "Local environment stays local-only — switch to a shared environment to Sync".into(),
        );
        st.log_warn("☁ [Cloud] Local environment is local-only; skipping remote sync");
        return;
    }
    if ask_if_sync_off(st, CloudAction::Sync(id)) || !has_remote(st) {
        return;
    }

    // Activate this env first (UI + var map).
    st.active_env_id.set(Some(id));
    st.editing_env_id.set(Some(id));
    let mut v = (st.vars)();
    sync_env_vars(&envs, Some(id), &mut v);
    st.vars.set(v);
    run_sync(st, env_name);
}

/// A Git action the user asked for while sync is off. It runs once they agree to turn sync on.
#[derive(Clone, Copy, PartialEq)]
pub enum CloudAction {
    Sync(Uuid),
    Pull,
    Push,
    /// Upload the moves in `unpushed`.
    Moves,
}

/// True when sync is off: `action` then waits for the "Turn sync on?" dialog.
pub fn ask_if_sync_off(mut st: WorkbenchState, action: CloudAction) -> bool {
    let cs = (st.app_settings)().cloud_sync;
    // Without a repository the action itself reports what is missing.
    if cs.enabled || cs.remote_url.trim().is_empty() {
        return false;
    }
    st.pending_sync_on.set(Some(action));
    true
}

pub fn turn_sync_on(mut st: WorkbenchState, action: CloudAction) {
    st.app_settings.with_mut(|s| s.cloud_sync.enabled = true);
    st.persist_local();
    match action {
        CloudAction::Sync(id) => sync_selected_env(st, id),
        CloudAction::Pull => cloud_pull(st),
        CloudAction::Push => cloud_push(st),
        CloudAction::Moves => {}
    }
    // Moves made while sync was off.
    if !(st.app_settings)().cloud_sync.unpushed.is_empty() {
        sync_unpushed(st);
    }
}

/// Sync right away after items moved between Synced and Local only. Waits for a running Git
/// operation. A move that fails to reach the repository stays in `unpushed`.
pub fn sync_unpushed(st: WorkbenchState) {
    if ask_if_sync_off(st, CloudAction::Moves) || !has_remote(st) {
        return;
    }
    spawn(async move {
        while (st.cloud_busy)() {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        // The operation it waited for may have uploaded the move already.
        if !(st.app_settings)().cloud_sync.unpushed.is_empty() {
            // The name only has to be a shareable one: the active environment does not matter here.
            run_sync(st, "workspace".into());
        }
    });
}

fn has_remote(mut st: WorkbenchState) -> bool {
    if !(st.app_settings)().cloud_sync.remote_url.trim().is_empty() {
        return true;
    }
    let msg = "Configure Remote Git Repository URL in Cloud Settings first".to_string();
    st.status_msg.set(msg.clone());
    st.notify(msg, ToastLevel::Warn);
    false
}

/// Put what the user changed while Git was running (`sent` → `now`) back on top of `synced`.
fn keep_edits<T: Clone + PartialEq>(synced: &mut Vec<T>, sent: &[T], now: &[T], id: fn(&T) -> Uuid) {
    synced.retain(|x| !sent.iter().any(|s| id(s) == id(x)) || now.iter().any(|n| id(n) == id(x)));
    for item in now {
        if sent.contains(item) {
            continue;
        }
        match synced.iter_mut().find(|x| id(x) == id(item)) {
            Some(slot) => *slot = item.clone(),
            None => synced.push(item.clone()),
        }
    }
}

fn keep_workspace_edits(st: &WorkbenchState, sent: &LoadedWorkspaceTree, synced: &mut SyncedWorkspace) {
    keep_edits(&mut synced.collections, &sent.0, &(st.collections)(), |c| c.id);
    keep_edits(&mut synced.environments, &sent.1, &(st.environments)(), |e| e.id);
    for (key, value) in (st.vars)().global {
        if sent.2.get(&key) != Some(&value) {
            synced.globals.insert(key, value);
        }
    }
}

fn run_sync(mut st: WorkbenchState, env_name: String) {
    let mut settings = (st.app_settings)();
    let unpushed = settings.cloud_sync.unpushed.clone();
    let v = (st.vars)();

    let Ok(store) = JsonStore::open_default() else {
        st.status_msg.set("sync: cannot open store".into());
        return;
    };
    st.status_msg.set(format!("syncing {env_name}…"));
    st.log_cloud(format!("☁ [Cloud] Syncing '{env_name}' with remote…"));

    let root = store.root().to_path_buf();
    let sent: LoadedWorkspaceTree = ((st.collections)(), (st.environments)(), v.global.clone());
    let (cols, envs) = (sent.0.clone(), sent.1.clone());
    st.cloud_busy.set(true);

    spawn(async move {
        let env_name_bg = env_name.clone();
        let clone_path = settings.cloud_sync.resolved_clone_path(&root);
        let res = tokio::task::spawn_blocking(move || {
            let r = sync_environment(&root, &mut settings, &cols, &envs, &env_name_bg, &v);
            let need_conflict_check =
                r.is_err() || matches!(&r, Ok(sw) if !sw.result.ok);
            let (conflicts, rebasing) = if need_conflict_check {
                check_clone_conflicts(&clone_path)
            } else {
                (Vec::new(), false)
            };
            (r, settings, clone_path, conflicts, rebasing)
        })
        .await;

        st.cloud_busy.set(false);
        if !unpushed.is_empty() && !matches!(&res, Ok((Ok(sw), ..)) if sw.result.ok) {
            st.notify("Sync failed: the move is not in the repository yet", ToastLevel::Error);
        }
        match res {
            Ok((Ok(mut synced), updated_settings, clone_path, conflicts, rebasing)) => {
                if !synced.result.ok {
                    st.patch_cloud_meta(
                        &updated_settings.cloud_sync.last_status,
                        &updated_settings.cloud_sync.last_branch,
                        None,
                        None,
                        None,
                    );
                    if !open_conflicts_if_any(st, clone_path, conflicts, rebasing) {
                        st.status_msg.set(synced.result.message.clone());
                        st.log_error(format!("☁ [Cloud] Sync failed: {}", synced.result.message));
                    }
                    return;
                }
                keep_workspace_edits(&st, &sent, &mut synced);
                st.clear_unpushed(&unpushed);
                st.apply_synced_workspace(
                    synced.collections,
                    synced.environments,
                    synced.globals,
                    Some(&env_name),
                    &synced.result.message,
                    &synced.result.branch,
                );
                st.patch_cloud_meta(
                    &synced.result.message,
                    &synced.result.branch,
                    None,
                    None,
                    None,
                );
                st.status_msg.set(synced.result.message.clone());
                st.log_cloud(format!("☁ [Cloud] Sync complete: {}", synced.result.message));
            }
            Ok((Err(e), updated_settings, clone_path, conflicts, rebasing)) => {
                st.patch_cloud_meta(
                    &updated_settings.cloud_sync.last_status,
                    &updated_settings.cloud_sync.last_branch,
                    None,
                    None,
                    None,
                );
                if !open_conflicts_if_any(st, clone_path, conflicts, rebasing) {
                    st.status_msg.set(format!("sync: {e}"));
                    st.log_error(format!("☁ [Cloud] Sync failed: {e}"));
                }
            }
            Err(e) => {
                st.status_msg.set(format!("sync join: {e}"));
                st.log_error(format!("☁ [Cloud] Sync join error: {e}"));
            }
        }
    });
}

/// Guarded Git repository switch: warns if an active run, dirty open tabs or uncommitted clone changes exist
/// before wiping state and switching to `next_settings`.
pub fn request_git_switch(mut st: WorkbenchState, next_settings: AppSettings) {
    let cols = (st.collections)();
    let dirty_tabs: Vec<String> = (st.open_tabs)()
        .iter()
        .filter(|tab| {
            find_request_across(&cols, tab.id).is_some_and(|(_, saved)| saved != *tab)
        })
        .map(|tab| tab.name.clone())
        .collect();

    let mut reasons = Vec::new();
    if let Some(run) = st.active_run_label() {
        reasons.push(format!("an active {run} that will be stopped"));
    }
    if !dirty_tabs.is_empty() {
        reasons.push(format!("{} unsaved tab(s)", dirty_tabs.len()));
    }

    let cur_settings = (st.app_settings)();
    if let Ok(store) = JsonStore::open_default() {
        let cur_clone = cur_settings.cloud_sync.resolved_clone_path(store.root());
        if is_git_repo(&cur_clone) {
            if let Ok(detail) = crate::core::cloud_sync::status_detail(&cur_clone) {
                if detail.dirty > 0 {
                    reasons.push(format!("{} uncommitted file(s) in current Git clone", detail.dirty));
                } else if detail.ahead > 0 {
                    reasons.push(format!("{} unpushed commit(s) in current Git clone", detail.ahead));
                }
            }
        }
    }

    if !reasons.is_empty() {
        st.pending_git_switch
            .set(Some((next_settings, reasons.join(" and "))));
        return;
    }

    st.app_settings.set(next_settings);
    st.persist_local();
    cloud_switch_repo(st, cur_settings.cloud_sync);
}

/// What a switch away from `prev` keeps: the local-only items, or the whole workspace when
/// `prev` has no repository on disk. The flag tells whether it is the whole workspace.
fn workspace_to_keep(
    st: &WorkbenchState,
    prev: &CloudSyncSettings,
    root: &Path,
) -> (LoadedWorkspaceTree, bool) {
    let (mut cols, mut envs) = ((st.collections)(), (st.environments)());
    if prev.repo_name().is_none() || !is_git_repo(&prev.resolved_clone_path(root)) {
        return ((cols, envs, (st.vars)().global), true);
    }
    cols.retain(|c| c.local_only);
    envs.retain(|e| e.local_only || e.name.trim().eq_ignore_ascii_case("Local"));
    ((cols, envs, Default::default()), false)
}

/// Show the switched repository. When the whole workspace was kept, so are its open tabs,
/// variables and active environment.
fn apply_switch(mut st: WorkbenchState, synced: &SyncedWorkspace, keep_all: bool) {
    let (cols, envs, globals) =
        (synced.collections.clone(), synced.environments.clone(), synced.globals.clone());
    let (message, branch) = (&synced.result.message, &synced.result.branch);
    st.detach_trash();
    st.app_settings.with_mut(|s| s.cloud_sync.unpushed.clear());
    if keep_all {
        st.apply_synced_workspace(cols, envs, globals, None, message, branch);
    } else {
        st.reset_for_git_switch();
        st.apply_switched_git_workspace(cols, envs, globals, message, branch);
    }
}

/// Go back to the `prev` repository after a failed switch, so a later save cannot export
/// this workspace into the other one. The new repository stays in the recent list.
fn restore_cloud_settings(mut st: WorkbenchState, prev: CloudSyncSettings) {
    let mut settings = (st.app_settings)();
    let recent_repos = std::mem::take(&mut settings.cloud_sync.recent_repos);
    settings.cloud_sync = CloudSyncSettings { recent_repos, ..prev };
    st.app_settings.set(settings);
    st.persist_local();
}

/// Switch from `prev` to the currently configured Git repository. The current workspace is
/// backed up and stays until the new one has loaded. Local-only items are kept next to the
/// repository's files; items shared through `prev` are replaced.
pub fn cloud_switch_repo(mut st: WorkbenchState, prev: CloudSyncSettings) {
    if (st.cloud_busy)() {
        return;
    }
    let Ok(store) = JsonStore::open_default() else {
        st.status_msg.set("cloud: cannot open store".into());
        return;
    };
    let mut settings = (st.app_settings)();
    let has_remote = !settings.cloud_sync.remote_url.trim().is_empty();
    let has_clone = !settings.cloud_sync.clone_path.trim().is_empty();

    if !has_remote && !has_clone {
        st.status_msg.set("Git repository unlinked, workspace kept".into());
        st.persist_local();
        return;
    }
    if let Err(e) = st.backup_before_git_switch() {
        restore_cloud_settings(st, prev);
        st.notify(format!("Git switch stopped, backup failed: {e}"), ToastLevel::Error);
        return;
    }

    let root = store.root().to_path_buf();
    let clone_path = settings.cloud_sync.resolved_clone_path(&root);
    let (local, keep_all) = workspace_to_keep(&st, &prev, &root);
    let kept = local.clone();
    st.cloud_busy.set(true);
    st.is_loading.set(true);
    st.status_msg.set("switching git repository…".into());
    st.log_cloud(format!(
        "☁ [Cloud] Switching Git repository ({})…",
        if has_remote {
            crate::core::cloud_sync::mask_remote_url(&settings.cloud_sync.remote_url)
        } else {
            settings.cloud_sync.clone_path.clone()
        }
    ));
    spawn(async move {
        let clone_for_check = clone_path.clone();
        let res = tokio::task::spawn_blocking(move || {
            let r = switch_git_workspace(&root, &mut settings, Some(&local));
            let need_conflict_check =
                r.is_err() || matches!(&r, Ok(sw) if !sw.result.ok);
            let (conflicts, rebasing) = if need_conflict_check {
                check_clone_conflicts(&clone_for_check)
            } else {
                (Vec::new(), false)
            };
            (r, settings, conflicts, rebasing)
        })
        .await;
        st.cloud_busy.set(false);
        st.is_loading.set(false);
        match res {
            Ok((Ok(synced), updated_settings, conflicts, rebasing)) => {
                if !synced.result.ok {
                    let conflicted = !conflicts.is_empty() || rebasing;
                    if conflicted && !keep_all {
                        st.detach_trash();
                        st.reset_for_git_switch();
                        st.collections.set(kept.0);
                        st.environments.set(kept.1);
                    }
                    st.patch_cloud_meta(
                        &updated_settings.cloud_sync.last_status,
                        &updated_settings.cloud_sync.last_branch,
                        Some(updated_settings.cloud_sync.enabled),
                        Some(&updated_settings.cloud_sync.remote_url),
                        Some(&updated_settings.cloud_sync.clone_path),
                    );
                    if !open_conflicts_if_any(st, clone_path, conflicts, rebasing) {
                        restore_cloud_settings(st, prev);
                        st.notify(
                            format!("Git switch failed, your workspace is unchanged: {}", synced.result.message),
                            ToastLevel::Error,
                        );
                        st.status_msg.set(synced.result.message.clone());
                        st.log_error(format!(
                            "☁ [Cloud] Switch git failed: {}",
                            synced.result.message
                        ));
                    }
                    return;
                }
                apply_switch(st, &synced, keep_all);
                st.patch_cloud_meta(
                    &updated_settings.cloud_sync.last_status,
                    &updated_settings.cloud_sync.last_branch,
                    Some(true),
                    Some(&updated_settings.cloud_sync.remote_url),
                    Some(&updated_settings.cloud_sync.clone_path),
                );
                st.status_msg.set(synced.result.message.clone());
                st.log_cloud(format!("☁ [Cloud] {}", synced.result.message));
                st.persist_local();
            }
            Ok((Err(e), updated_settings, conflicts, rebasing)) => {
                st.patch_cloud_meta(
                    &updated_settings.cloud_sync.last_status,
                    &updated_settings.cloud_sync.last_branch,
                    None,
                    None,
                    None,
                );
                if !open_conflicts_if_any(st, clone_path, conflicts, rebasing) {
                    restore_cloud_settings(st, prev);
                    st.notify(
                        format!("Git switch failed, your workspace is unchanged: {e}"),
                        ToastLevel::Error,
                    );
                    st.status_msg.set(format!("git switch: {e}"));
                    st.log_error(format!("☁ [Cloud] Switch git failed: {e}"));
                }
            }
            Err(e) => {
                restore_cloud_settings(st, prev);
                st.status_msg.set(format!("git switch join: {e}"));
                st.log_error(format!("☁ [Cloud] Switch git join error: {e}"));
            }
        }
    });
}

pub fn cloud_clone_or_link(mut st: WorkbenchState) {
    if (st.cloud_busy)() {
        return;
    }
    let settings = (st.app_settings)();
    if settings.cloud_sync.remote_url.trim().is_empty() {
        let msg = "Configure Remote Git Repository URL in Cloud Settings first".to_string();
        st.status_msg.set(msg.clone());
        st.notify(msg, ToastLevel::Warn);
        return;
    }
    cloud_switch_repo(st, settings.cloud_sync);
}

pub fn cloud_link_folder(mut st: WorkbenchState) {
    if (st.cloud_busy)() {
        return;
    }
    st.is_loading.set(true);
    spawn(async move {
        let picked = rfd::FileDialog::new()
            .set_title("Link existing git workspace folder")
            .pick_folder();
        let Some(folder) = picked else {
            st.is_loading.set(false);
            st.status_msg.set("link cancelled".into());
            return;
        };
        let Ok(store) = JsonStore::open_default() else {
            st.is_loading.set(false);
            st.status_msg.set("cloud: cannot open store".into());
            return;
        };
        let root = store.root().to_path_buf();
        let mut settings = (st.app_settings)();
        if let Err(e) = st.backup_before_git_switch() {
            st.is_loading.set(false);
            st.notify(format!("Link stopped, backup failed: {e}"), ToastLevel::Error);
            return;
        }
        let (local, keep_all) = workspace_to_keep(&st, &settings.cloud_sync, &root);
        st.cloud_busy.set(true);
        st.log_cloud(format!("☁ [Cloud] Linking local folder '{}'", folder.display()));
        let res = tokio::task::spawn_blocking(move || {
            let r = link_folder(&root, &mut settings, &folder, Some(&local));
            (r, settings)
        })
        .await;
        st.cloud_busy.set(false);
        st.is_loading.set(false);
        match res {
            Ok((Ok(synced), updated_settings)) => {
                apply_switch(st, &synced, keep_all);
                let r = synced.result;
                st.patch_cloud_meta(
                    &updated_settings.cloud_sync.last_status,
                    &updated_settings.cloud_sync.last_branch,
                    Some(true),
                    Some(&updated_settings.cloud_sync.remote_url),
                    Some(&updated_settings.cloud_sync.clone_path),
                );
                st.status_msg.set(r.message.clone());
                st.log_cloud(format!("☁ [Cloud] Linked folder success: {}", r.message));
                st.persist_local();
            }
            Ok((Err(e), _)) => {
                st.status_msg.set(format!("link: {e}"));
                st.log_error(format!("☁ [Cloud] Link folder failed: {e}"));
            }
            Err(e) => {
                st.status_msg.set(format!("link join: {e}"));
                st.log_error(format!("☁ [Cloud] Link folder join error: {e}"));
            }
        }
    });
}

pub fn cloud_sync_status(mut st: WorkbenchState) {
    if (st.cloud_busy)() {
        return;
    }
    let Ok(store) = JsonStore::open_default() else {
        st.status_msg.set("cloud: cannot open store".into());
        return;
    };
    let root = store.root().to_path_buf();
    let mut settings = (st.app_settings)();
    st.cloud_busy.set(true);
    spawn(async move {
        let res = tokio::task::spawn_blocking(move || {
            let r = refresh_status(&root, &mut settings);
            (r, settings)
        })
        .await;
        st.cloud_busy.set(false);
        if let Ok((r, updated_settings)) = res {
            st.patch_cloud_meta(
                &updated_settings.cloud_sync.last_status,
                &updated_settings.cloud_sync.last_branch,
                None,
                None,
                None,
            );
            st.status_msg.set(r.message.clone());
            st.log_cloud(format!("☁ [Cloud] Status: {}", r.message));
            st.persist_local();
        }
    });
}

pub fn cloud_pull(mut st: WorkbenchState) {
    if (st.cloud_busy)() || ask_if_sync_off(st, CloudAction::Pull) {
        return;
    }
    let Ok(store) = JsonStore::open_default() else {
        st.status_msg.set("cloud: cannot open store".into());
        return;
    };
    let mut settings = (st.app_settings)();
    if settings.cloud_sync.remote_url.trim().is_empty() {
        let msg = "Configure Remote Git Repository URL in Cloud Settings first".to_string();
        st.status_msg.set(msg.clone());
        st.notify(msg, ToastLevel::Warn);
        return;
    }
    let root = store.root().to_path_buf();
    let clone_path = settings.cloud_sync.resolved_clone_path(&root);
    let envs = (st.environments)();
    let cols = (st.collections)();
    let globals = (st.vars)().global;
    let sent: LoadedWorkspaceTree = (cols.clone(), envs.clone(), globals.clone());
    st.is_loading.set(true);
    st.cloud_busy.set(true);
    st.log_cloud("☁ [Cloud] Pulling latest changes from remote…");
    spawn(async move {
        let clone_for_check = clone_path.clone();
        let res = tokio::task::spawn_blocking(move || {
            let r = pull_workspace(&root, &mut settings, &cols, &envs, &globals);
            let need_conflict_check =
                r.is_err() || matches!(&r, Ok(sw) if !sw.result.ok);
            let (conflicts, rebasing) = if need_conflict_check {
                check_clone_conflicts(&clone_for_check)
            } else {
                (Vec::new(), false)
            };
            (r, settings, conflicts, rebasing)
        })
        .await;
        st.cloud_busy.set(false);
        st.is_loading.set(false);
        match res {
            Ok((Ok(mut synced), updated_settings, conflicts, rebasing)) => {
                if !synced.result.ok {
                    st.patch_cloud_meta(
                        &updated_settings.cloud_sync.last_status,
                        &updated_settings.cloud_sync.last_branch,
                        None,
                        None,
                        None,
                    );
                    if !open_conflicts_if_any(st, clone_path, conflicts, rebasing) {
                        st.status_msg.set(format!("pull: {}", synced.result.message));
                        st.log_error(format!("☁ [Cloud] Pull failed: {}", synced.result.message));
                    }
                    return;
                }
                keep_workspace_edits(&st, &sent, &mut synced);
                st.apply_synced_workspace(
                    synced.collections,
                    synced.environments,
                    synced.globals,
                    None,
                    &synced.result.message,
                    &synced.result.branch,
                );
                st.patch_cloud_meta(
                    &synced.result.message,
                    &synced.result.branch,
                    None,
                    None,
                    None,
                );
                st.status_msg.set(synced.result.message.clone());
                st.log_cloud(format!("☁ [Cloud] Pull complete: {}", synced.result.message));
            }
            Ok((Err(e), _, conflicts, rebasing)) => {
                if !open_conflicts_if_any(st, clone_path, conflicts, rebasing) {
                    st.status_msg.set(format!("pull: {e}"));
                    st.log_error(format!("☁ [Cloud] Pull failed: {e}"));
                }
            }
            Err(e) => {
                st.status_msg.set(format!("pull join: {e}"));
                st.log_error(format!("☁ [Cloud] Pull join error: {e}"));
            }
        }
    });
}

pub fn cloud_push(mut st: WorkbenchState) {
    if (st.cloud_busy)() || ask_if_sync_off(st, CloudAction::Push) {
        return;
    }
    let Ok(store) = JsonStore::open_default() else {
        st.status_msg.set("cloud: cannot open store".into());
        return;
    };
    let mut settings = (st.app_settings)();
    if settings.cloud_sync.remote_url.trim().is_empty() {
        let msg = "Configure Remote Git Repository URL in Cloud Settings first".to_string();
        st.status_msg.set(msg.clone());
        st.notify(msg, ToastLevel::Warn);
        return;
    }
    let root = store.root().to_path_buf();
    let clone_path = settings.cloud_sync.resolved_clone_path(&root);
    let envs = (st.environments)();
    let cols = (st.collections)();
    let vars = (st.vars)();
    let active_environment = find_environment(&envs, (st.active_env_id)())
        .map(|e| e.name.clone())
        .unwrap_or_else(|| "No Environment".into());
    let commit = settings.cloud_sync.commit_message.clone();
    let unpushed = settings.cloud_sync.unpushed.clone();
    st.is_loading.set(true);
    st.cloud_busy.set(true);
    st.log_cloud(format!("☁ [Cloud] Pushing workspace (commit: \"{commit}\")…"));
    spawn(async move {
        let clone_for_check = clone_path.clone();
        let res = tokio::task::spawn_blocking(move || {
            let r = push_workspace(
                &root,
                &mut settings,
                &cols,
                &envs,
                &active_environment,
                Some(commit.as_str()),
                &vars,
            );
            let (conflicts, rebasing) = if !r.ok {
                check_clone_conflicts(&clone_for_check)
            } else {
                (Vec::new(), false)
            };
            (r, settings, conflicts, rebasing)
        })
        .await;
        st.cloud_busy.set(false);
        st.is_loading.set(false);
        match res {
            Ok((r, updated_settings, conflicts, rebasing)) => {
                st.patch_cloud_meta(
                    &updated_settings.cloud_sync.last_status,
                    &updated_settings.cloud_sync.last_branch,
                    None,
                    None,
                    None,
                );
                if r.ok {
                    st.clear_unpushed(&unpushed);
                    st.status_msg.set(r.message.clone());
                    st.log_cloud(format!("☁ [Cloud] Push complete: {}", r.message));
                    st.persist_local();
                } else if !open_conflicts_if_any(st, clone_path, conflicts, rebasing) {
                    st.status_msg.set(r.message.clone());
                    st.log_warn(format!("☁ [Cloud] Push: {}", r.message));
                }
            }
            Err(e) => {
                st.status_msg.set(format!("push join: {e}"));
                st.log_error(format!("☁ [Cloud] Push join error: {e}"));
            }
        }
    });
}

pub fn cloud_open_folder(mut st: WorkbenchState) {
    let Ok(store) = JsonStore::open_default() else {
        st.status_msg.set("cloud: cannot open store".into());
        return;
    };
    let settings = (st.app_settings)();
    let path = settings.cloud_sync.resolved_clone_path(store.root());
    match open_in_file_manager(&path) {
        Ok(()) => st.status_msg.set(format!("opened {}", path.display())),
        Err(e) => st.status_msg.set(format!("open folder: {e}")),
    }
}

pub fn open_team_activity(mut st: WorkbenchState, toggle: bool) {
    if toggle && (st.show_team)() {
        st.show_team.set(false);
        return;
    }
    if (st.cloud_busy)() {
        return;
    }
    let Ok(store) = JsonStore::open_default() else {
        st.status_msg.set("team: cannot open store".into());
        return;
    };
    let root = store.root().to_path_buf();
    let settings = (st.app_settings)();
    let clone_path = settings.cloud_sync.resolved_clone_path(&root);
    let has_repo = is_git_repo(&clone_path);

    if !has_repo && (!settings.cloud_sync.enabled || settings.cloud_sync.remote_url.trim().is_empty()) {
        st.hide_stage_pages();
        st.team_tab_open.set(true);
        st.show_team.set(true);
        st.status_msg.set(
            "Configure Remote Git URL and enable Cloud Sync in Settings to view team activity".into(),
        );
        return;
    }

    st.hide_stage_pages();
    st.team_tab_open.set(true);
    st.show_team.set(true);
    st.team_syncing.set(true);
    st.cloud_busy.set(true);
    spawn(async move {
        let res = tokio::task::spawn_blocking(move || {
            if !is_git_repo(&clone_path) && !settings.cloud_sync.remote_url.trim().is_empty() {
                return Err("use Sync first to load this repository".to_string());
            }
            get_team_activity_ex(&clone_path, 30, true).map_err(|e| e.to_string())
        })
        .await;
        st.team_syncing.set(false);
        st.cloud_busy.set(false);
        match res {
            Ok(Ok(act)) => st.team_activity.set(act),
            Ok(Err(e)) => {
                st.status_msg.set(format!("team activity: {e}"));
                st.log_warn(format!("☁ [Cloud] Team activity: {e}"));
            }
            Err(e) => st.status_msg.set(format!("team join: {e}")),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_made_during_a_sync_survive_it() {
        let item = |n: u128, text: &'static str| (Uuid::from_u128(n), text);
        let sent = [item(1, "a"), item(2, "b"), item(3, "c")];
        // Meanwhile: 1 edited, 2 untouched, 3 deleted, 4 created.
        let now = [item(1, "edited"), item(2, "b"), item(4, "new")];
        // The sync brought a teammate's version of 2, and 5.
        let mut synced = vec![item(1, "a"), item(2, "team"), item(3, "c"), item(5, "team")];
        keep_edits(&mut synced, &sent, &now, |x| x.0);
        assert_eq!(synced, [item(1, "edited"), item(2, "team"), item(5, "team"), item(4, "new")]);
        // 2 was removed by a teammate and not touched here: it stays removed.
        let mut synced = vec![item(1, "a")];
        keep_edits(&mut synced, &sent[..2], &sent[..2], |x| x.0);
        assert_eq!(synced, [item(1, "a")]);
    }
}
