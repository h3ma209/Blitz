//! App update checking and SHA-256 verified installer download against GitHub Releases API.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_REPO: &str = "h3ma209/Blitz";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
    pub release_name: String,
    pub has_update: bool,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    name: Option<String>,
    draft: Option<bool>,
    prerelease: Option<bool>,
}

/// Check if a newer version is available on GitHub Releases.
/// Runs in background thread; returns `Some(UpdateInfo)` if check succeeds.
/// Falls back to the `releases/latest` HTML redirect when the GitHub API is
/// rate-limited (HTTP 403/429) or unreachable.
pub fn check_for_updates() -> Option<UpdateInfo> {
    let api_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("Blitz/{CURRENT_VERSION}"))
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;

    if let Ok(resp) = client.get(&api_url).send() {
        if resp.status().is_success() {
            if let Ok(release) = resp.json::<GitHubRelease>() {
                if release.draft.unwrap_or(false) || release.prerelease.unwrap_or(false) {
                    return None;
                }
                let latest_tag = release.tag_name.trim();
                let latest_version = latest_tag.strip_prefix('v').unwrap_or(latest_tag).to_string();
                let current_version = CURRENT_VERSION.to_string();
                let has_update = is_newer_version(&current_version, &latest_version);
                return Some(UpdateInfo {
                    current_version,
                    latest_version,
                    release_url: release.html_url,
                    release_name: release.name.unwrap_or_else(|| latest_tag.to_string()),
                    has_update,
                });
            }
        }
    }

    // Fallback: follow-disabled redirect on github.com avoids the 60 req/hr unauthenticated API limit.
    check_for_updates_via_redirect()
}

fn check_for_updates_via_redirect() -> Option<UpdateInfo> {
    let redirect_client = reqwest::blocking::Client::builder()
        .user_agent(format!("Blitz/{CURRENT_VERSION}"))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let url = format!("https://github.com/{GITHUB_REPO}/releases/latest");
    let resp = redirect_client.head(&url).send().ok()?;
    let location = resp.headers().get(reqwest::header::LOCATION)?.to_str().ok()?;
    let latest_tag = parse_latest_tag_from_location(location)?;
    let latest_version = latest_tag.strip_prefix('v').unwrap_or(latest_tag).to_string();
    let current_version = CURRENT_VERSION.to_string();
    let has_update = is_newer_version(&current_version, &latest_version);
    Some(UpdateInfo {
        current_version,
        latest_version,
        release_url: format!("https://github.com/{GITHUB_REPO}/releases/tag/{latest_tag}"),
        release_name: format!("Blitz {latest_tag}"),
        has_update,
    })
}

fn parse_latest_tag_from_location(location: &str) -> Option<&str> {
    let tag = location.rsplit("/releases/tag/").next()?;
    let tag = tag.split(['?', '#']).next()?.trim();
    if tag.is_empty() || tag == location {
        None
    } else {
        Some(tag)
    }
}

/// Compare semver components (e.g. "0.1.0" vs "0.2.0" or "0.1.1").
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let parse = |v: &str| -> Vec<u32> {
        v.split('.')
            .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
            .filter_map(|s| s.parse::<u32>().ok())
            .collect()
    };

    let c = parse(current);
    let l = parse(latest);

    for (cur, lat) in c.iter().zip(l.iter()) {
        if lat > cur {
            return true;
        }
        if lat < cur {
            return false;
        }
    }
    l.len() > c.len()
}

/// Return the canonical release asset filename for the current OS/architecture.
pub fn platform_asset_name() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "Blitz-macos-arm64.dmg"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "Blitz-macos-x86_64.dmg"
    }
    #[cfg(all(
        target_os = "macos",
        not(any(target_arch = "aarch64", target_arch = "x86_64"))
    ))]
    {
        "Blitz-macos-arm64.dmg"
    }
    #[cfg(target_os = "windows")]
    {
        "blitz-windows-x86_64.zip"
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        "blitz-linux-x86_64.tar.gz"
    }
}

/// Probe whether `dir` is writable by creating and immediately removing a hidden temp file.
#[allow(dead_code)]
fn ensure_dir_writable(dir: &Path) -> Result<(), String> {
    let probe = dir.join(format!(".blitz-write-test-{}", std::process::id()));
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe)
        .map_err(|e| format!("target directory '{}' is not writable: {e}", dir.display()))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// Verify `bytes` against the expected SHA-256 entry for `asset_name` inside a `SHA256SUMS` manifest.
pub fn verify_sha256_manifest(
    sums_text: &str,
    asset_name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let expected_hex = sums_text
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let mut parts = trimmed.split_whitespace();
            let hash = parts.next()?;
            let file = parts.next()?.trim_start_matches('*').trim_start_matches("./");
            let file_base = Path::new(file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(file);
            if file_base == asset_name {
                Some(hash.to_ascii_lowercase())
            } else {
                None
            }
        })
        .next()
        .ok_or_else(|| format!("asset '{asset_name}' not found in SHA256SUMS"))?;

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual_hex = hex::encode(hasher.finalize());

    if actual_hex.eq_ignore_ascii_case(&expected_hex) {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 mismatch for {asset_name}: expected {expected_hex}, got {actual_hex}"
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStage {
    Downloading,
    Verifying,
    Installing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateProgress {
    pub stage: UpdateStage,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub message: String,
}

impl UpdateProgress {
    pub fn percent(&self) -> Option<u8> {
        let total = self.total_bytes?;
        if total == 0 {
            return None;
        }
        Some(((self.downloaded_bytes.saturating_mul(100)) / total).min(100) as u8)
    }
}

/// Streaming download of the platform installer for `info.latest_version` into the system temp
/// directory, reporting byte-level progress and verifying SHA-256 against `SHA256SUMS` if present.
pub fn download_and_verify_update_with_progress<F: FnMut(UpdateProgress)>(
    info: &UpdateInfo,
    mut on_progress: F,
) -> Result<PathBuf, String> {
    use std::io::Read;
    use std::time::Instant;

    let asset = platform_asset_name();
    let tag = if info.latest_version.starts_with('v') {
        info.latest_version.clone()
    } else {
        format!("v{}", info.latest_version)
    };
    let base_url = format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}");
    let asset_url = format!("{base_url}/{asset}");
    let sums_url = format!("{base_url}/SHA256SUMS");

    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("Blitz/{CURRENT_VERSION}"))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("http client: {e}"))?;

    on_progress(UpdateProgress {
        stage: UpdateStage::Downloading,
        downloaded_bytes: 0,
        total_bytes: None,
        message: format!("Connecting to download {asset}…"),
    });

    let mut resp = client
        .get(&asset_url)
        .send()
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("asset HTTP {}", resp.status()));
    }

    let total_bytes = resp.content_length();
    let mut bytes = Vec::with_capacity(total_bytes.unwrap_or(0).min(64 * 1024 * 1024) as usize);
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded_bytes = 0u64;
    let mut last_emit = Instant::now();

    on_progress(UpdateProgress {
        stage: UpdateStage::Downloading,
        downloaded_bytes,
        total_bytes,
        message: format!("Downloading {asset}…"),
    });

    loop {
        let n = resp
            .read(&mut buf)
            .map_err(|e| format!("read asset bytes: {e}"))?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
        downloaded_bytes += n as u64;
        if last_emit.elapsed() >= Duration::from_millis(90) {
            on_progress(UpdateProgress {
                stage: UpdateStage::Downloading,
                downloaded_bytes,
                total_bytes,
                message: format!("Downloading {asset}…"),
            });
            last_emit = Instant::now();
        }
    }

    on_progress(UpdateProgress {
        stage: UpdateStage::Verifying,
        downloaded_bytes,
        total_bytes: total_bytes.or(Some(downloaded_bytes)),
        message: "Verifying SHA-256 checksum…".into(),
    });

    // Check SHA256SUMS if published on this release
    if let Ok(sums_resp) = client.get(&sums_url).send() {
        if sums_resp.status().is_success() {
            if let Ok(sums_text) = sums_resp.text() {
                verify_sha256_manifest(&sums_text, asset, &bytes)?;
            }
        }
    }

    let safe_tag: String = tag
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let safe_tag = if safe_tag.is_empty() {
        "latest"
    } else {
        &safe_tag
    };
    let out_dir = std::env::temp_dir().join(format!("blitz-update-{safe_tag}"));
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("temp dir: {e}"))?;
    let out_path = out_dir.join(asset);
    std::fs::write(&out_path, &bytes).map_err(|e| format!("write installer: {e}"))?;
    Ok(out_path)
}

/// Open or reveal the downloaded installer package using the OS default handler.
pub fn reveal_or_open_installer(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
}

/// Open arbitrary URL in default browser.
pub fn open_browser_url(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = crate::core::background_command("cmd")
            .args(["/C", "start", url])
            .spawn();
    }
}

/// Find the running `.app` bundle directory if running on macOS as a bundle.
#[allow(dead_code)]
pub fn current_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    for ancestor in exe.ancestors() {
        if ancestor.extension().and_then(|s| s.to_str()) == Some("app") {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

/// Silently install the downloaded update and relaunch the updated application,
/// without requiring the user to manually drag into Applications or open a disk image.
pub fn install_update_and_restart(installer_path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        install_and_restart_macos(installer_path)
    }
    #[cfg(target_os = "linux")]
    {
        install_and_restart_linux(installer_path)
    }
    #[cfg(target_os = "windows")]
    {
        install_and_restart_windows(installer_path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        reveal_or_open_installer(installer_path);
        Ok(())
    }
}

fn path_str(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("non-UTF8 path: {}", path.display()))
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn shell_single_quote(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let escaped = raw.replace('\'', "'\\''");
    format!("'{escaped}'")
}

#[cfg(target_os = "windows")]
fn ps_single_quote(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\'', "''");
    format!("'{raw}'")
}

#[cfg(target_os = "windows")]
fn bat_safe_path(path: &Path) -> Result<String, String> {
    let s = path_str(path)?;
    if s.contains(['\r', '\n', '"', '%', '&', '|', '<', '>', '^']) {
        return Err(format!("unsafe characters in updater path: {s}"));
    }
    Ok(s.to_string())
}

#[cfg(target_os = "macos")]
fn install_and_restart_macos(installer_path: &Path) -> Result<(), String> {
    let pid = std::process::id();
    let is_dmg = installer_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("dmg"))
        .unwrap_or(false);

    let stage_dir = std::env::temp_dir().join(format!("blitz-stage-{pid}"));
    let _ = std::fs::remove_dir_all(&stage_dir);
    std::fs::create_dir_all(&stage_dir).map_err(|e| format!("create stage dir: {e}"))?;

    let staged_app = stage_dir.join("Blitz.app");

    if is_dmg {
        let mount_dir = std::env::temp_dir().join(format!("blitz-mnt-{pid}"));
        let _ = std::fs::remove_dir_all(&mount_dir);
        std::fs::create_dir_all(&mount_dir).map_err(|e| format!("create mount dir: {e}"))?;

        // Attach DMG silently without opening any Finder window
        let attach_status = std::process::Command::new("hdiutil")
            .args([
                "attach",
                installer_path.to_str().ok_or("invalid installer path")?,
                "-nobrowse",
                "-noautoopen",
                "-readonly",
                "-mountpoint",
                mount_dir.to_str().ok_or("invalid mount dir")?,
            ])
            .status()
            .map_err(|e| format!("hdiutil attach failed: {e}"))?;

        if !attach_status.success() {
            let _ = std::fs::remove_dir_all(&mount_dir);
            return Err(format!("hdiutil attach exited with {attach_status}"));
        }

        let app_source = mount_dir.join("Blitz.app");
        if !app_source.exists() {
            if let Ok(m) = path_str(&mount_dir) {
                let _ = std::process::Command::new("hdiutil")
                    .args(["detach", m, "-force"])
                    .status();
            }
            let _ = std::fs::remove_dir_all(&mount_dir);
            return Err("Blitz.app not found inside DMG".into());
        }

        // Copy Blitz.app out of DMG into local staging directory
        let cp_res = std::process::Command::new("cp")
            .args(["-R", path_str(&app_source)?, path_str(&staged_app)?])
            .status();

        // Detach DMG immediately
        if let Ok(m) = path_str(&mount_dir) {
            let _ = std::process::Command::new("hdiutil")
                .args(["detach", m, "-force"])
                .status();
        }
        let _ = std::fs::remove_dir_all(&mount_dir);

        let cp_status = cp_res.map_err(|e| format!("cp Blitz.app failed: {e}"))?;
        if !cp_status.success() {
            return Err(format!("cp Blitz.app exited with {cp_status}"));
        }
    } else {
        let status = std::process::Command::new("tar")
            .args(["-xzf", path_str(installer_path)?, "-C", path_str(&stage_dir)?])
            .status()
            .map_err(|e| format!("tar extract failed: {e}"))?;
        if !status.success() {
            return Err(format!("tar exited with {status}"));
        }
    }

    // Strip quarantine flag on staged app
    if let Ok(s) = path_str(&staged_app) {
        let _ = std::process::Command::new("xattr")
            .args(["-cr", s])
            .status();
    }

    // Determine target location: existing running bundle or /Applications/Blitz.app
    let target_app = current_app_bundle().unwrap_or_else(|| {
        let sys = PathBuf::from("/Applications/Blitz.app");
        let user = dirs::home_dir()
            .map(|h| h.join("Applications/Blitz.app"))
            .unwrap_or_else(|| sys.clone());
        if user.exists() {
            user
        } else {
            sys
        }
    });

    // Verify parent directory is writable before exiting so we never silently relaunch the old app.
    if let Some(parent) = target_app.parent() {
        ensure_dir_writable(parent)?;
    }

    // Write supervisor restart script that waits for old process to exit, swaps app bundle, and launches new one
    let script_path = std::env::temp_dir().join(format!("blitz-updater-{pid}.sh"));
    let log_path = std::env::temp_dir().join("blitz-updater.log");
    let backup_path = PathBuf::from(format!("{}.old", target_app.display()));
    let script_content = format!(
        r#"#!/bin/bash
PID={pid}
STAGED={staged}
TARGET={target}
BACKUP={backup}.$$
LOG={log}

exec >>"$LOG" 2>&1
echo "[$(date -u +%Y-%m-%dT%H:%M:%SZ)] macOS update start pid=$PID target=$TARGET"

for i in $(seq 1 100); do
    if ! kill -0 "$PID" 2>/dev/null; then
        break
    fi
    sleep 0.1
done

HAD_BACKUP=0
if [ -d "$TARGET" ]; then
    if mv "$TARGET" "$BACKUP"; then
        HAD_BACKUP=1
    else
        echo "ERROR: failed to move existing bundle to backup"
        rm -rf "$STAGED"
        open -a "$TARGET" || open "$TARGET"
        rm -f "$0"
        exit 1
    fi
fi

if cp -R "$STAGED" "$TARGET" || rsync -a "$STAGED/" "$TARGET/"; then
    xattr -cr "$TARGET" || true
    rm -rf "$BACKUP"
    echo "SUCCESS: installed $TARGET"
else
    echo "ERROR: copy failed; restoring backup"
    rm -rf "$TARGET"
    if [ "$HAD_BACKUP" -eq 1 ]; then
        mv "$BACKUP" "$TARGET" || true
    fi
fi

rm -rf "$STAGED"
rm -f "$0"

open -a "$TARGET" || open "$TARGET"
"#,
        pid = pid,
        staged = shell_single_quote(&staged_app),
        target = shell_single_quote(&target_app),
        backup = shell_single_quote(&backup_path),
        log = shell_single_quote(&log_path)
    );

    std::fs::write(&script_path, script_content).map_err(|e| format!("write updater script: {e}"))?;

    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755));

    // Spawn script in background detached
    std::process::Command::new("/bin/bash")
        .arg(&script_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn updater script: {e}"))?;

    // Exit old process cleanly so supervisor script proceeds
    std::process::exit(0);
}

#[cfg(target_os = "linux")]
fn install_and_restart_linux(installer_path: &Path) -> Result<(), String> {
    let pid = std::process::id();
    let stage_dir = std::env::temp_dir().join(format!("blitz-stage-{pid}"));
    let _ = std::fs::remove_dir_all(&stage_dir);
    std::fs::create_dir_all(&stage_dir).map_err(|e| format!("create stage dir: {e}"))?;

    let status = std::process::Command::new("tar")
        .args(["-xzf", path_str(installer_path)?, "-C", path_str(&stage_dir)?])
        .status()
        .map_err(|e| format!("tar extract failed: {e}"))?;
    if !status.success() {
        return Err(format!("tar exited with {status}"));
    }

    let staged_bin = stage_dir.join("blitz");
    let target_bin = std::env::current_exe().unwrap_or_else(|_| {
        dirs::home_dir().map(|h| h.join(".local/bin/blitz")).unwrap_or_else(|| PathBuf::from("/usr/local/bin/blitz"))
    });

    if let Some(parent) = target_bin.parent() {
        ensure_dir_writable(parent)?;
    }

    let script_path = std::env::temp_dir().join(format!("blitz-updater-{pid}.sh"));
    let log_path = std::env::temp_dir().join("blitz-updater.log");
    let script_content = format!(
        r#"#!/bin/bash
PID={pid}
STAGED={staged}
TARGET={target}
STAGEDIR={stage_dir}
LOG={log}

exec >>"$LOG" 2>&1
echo "[$(date -u +%Y-%m-%dT%H:%M:%SZ)] linux update start pid=$PID target=$TARGET"

for i in $(seq 1 100); do
    if ! kill -0 "$PID" 2>/dev/null; then
        break
    fi
    sleep 0.1
done

TMP_TARGET="${{TARGET}}.new.$$"
if cp "$STAGED" "$TMP_TARGET" && chmod +x "$TMP_TARGET" && mv -f "$TMP_TARGET" "$TARGET"; then
    echo "SUCCESS: installed $TARGET"
else
    echo "ERROR: failed to replace $TARGET"
    rm -f "$TMP_TARGET"
fi
rm -rf "$STAGEDIR"
rm -f "$0"

nohup "$TARGET" >/dev/null 2>&1 &
"#,
        pid = pid,
        staged = shell_single_quote(&staged_bin),
        target = shell_single_quote(&target_bin),
        stage_dir = shell_single_quote(&stage_dir),
        log = shell_single_quote(&log_path)
    );

    std::fs::write(&script_path, script_content).map_err(|e| format!("write updater script: {e}"))?;

    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755));

    std::process::Command::new("/bin/bash")
        .arg(&script_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn updater script: {e}"))?;

    std::process::exit(0);
}

#[cfg(target_os = "windows")]
fn install_and_restart_windows(installer_path: &Path) -> Result<(), String> {
    let pid = std::process::id();
    let stage_dir = std::env::temp_dir().join(format!("blitz-stage-{pid}"));
    let _ = std::fs::remove_dir_all(&stage_dir);
    std::fs::create_dir_all(&stage_dir).map_err(|e| format!("create stage dir: {e}"))?;

    let ps_cmd = format!(
        "Expand-Archive -Path {} -DestinationPath {} -Force",
        ps_single_quote(installer_path),
        ps_single_quote(&stage_dir)
    );
    let status = crate::core::background_command("powershell.exe")
        .args(["-NoProfile", "-Command", &ps_cmd])
        .status()
        .map_err(|e| format!("unzip failed: {e}"))?;
    if !status.success() {
        return Err(format!("Expand-Archive exited with {status}"));
    }

    let staged_exe = stage_dir.join("blitz.exe");
    let target_exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    if let Some(parent) = target_exe.parent() {
        ensure_dir_writable(parent)?;
    }
    let staged_bat = bat_safe_path(&staged_exe)?;
    let target_bat = bat_safe_path(&target_exe)?;

    let bat_path = std::env::temp_dir().join(format!("blitz-updater-{pid}.bat"));
    let log_path = std::env::temp_dir().join("blitz-updater.log");
    let log_bat = bat_safe_path(&log_path)?;
    let bat_content = format!(
        r#"@echo off
set PID={pid}
set "STAGED={staged}"
set "TARGET={target}"
set "LOG={log}"
set RETRIES=0

echo [%DATE% %TIME%] windows update start pid=%PID% target=%TARGET%>>"%LOG%"

:waitloop
tasklist /FI "PID eq %PID%" 2>NUL | find /I "%PID%" >NUL
if not errorlevel 1 (
    ping -n 2 127.0.0.1 >NUL
    goto waitloop
)

:copyloop
copy /Y "%STAGED%" "%TARGET%" >>"%LOG%" 2>&1
if errorlevel 1 (
    set /a RETRIES+=1
    if %RETRIES% LSS 10 (
        ping -n 2 127.0.0.1 >NUL
        goto copyloop
    )
    echo ERROR: copy failed after %RETRIES% retries>>"%LOG%"
) else (
    echo SUCCESS: installed %TARGET%>>"%LOG%"
)

start "" "%TARGET%"
del "%~f0" & exit
"#,
        pid = pid,
        staged = staged_bat,
        target = target_bat,
        log = log_bat
    );

    std::fs::write(&bat_path, bat_content).map_err(|e| format!("write bat: {e}"))?;

    crate::core::background_command("cmd.exe")
        .args(["/C", "start", "", path_str(&bat_path)?])
        .spawn()
        .map_err(|e| format!("spawn updater: {e}"))?;

    std::process::exit(0);
}

/// Minimum randomized interval (seconds) between background update checks (3 hours).
pub const UPDATE_CHECK_MIN_SECS: u64 = 3 * 3600;
/// Maximum randomized interval (seconds) between background update checks (6 hours).
pub const UPDATE_CHECK_MAX_SECS: u64 = 6 * 3600;

/// Return a randomized delay in `[UPDATE_CHECK_MIN_SECS, UPDATE_CHECK_MAX_SECS]`
/// so long-running / sleep-resumed desktop sessions spread out update checks.
pub fn random_update_check_delay() -> std::time::Duration {
    let span = UPDATE_CHECK_MAX_SECS - UPDATE_CHECK_MIN_SECS + 1;
    let rand_bits = uuid::Uuid::new_v4().as_u128() as u64;
    let secs = UPDATE_CHECK_MIN_SECS + (rand_bits % span);
    std::time::Duration::from_secs(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        assert!(!is_newer_version("1.0.0", "0.9.9"));
        assert!(is_newer_version("0.1.0", "0.1.0.1"));
    }

    #[test]
    fn test_platform_asset_name_non_empty() {
        let name = platform_asset_name();
        assert!(!name.is_empty());
        #[cfg(target_os = "macos")]
        assert!(name.ends_with(".dmg") || name.ends_with(".tar.gz"));
        #[cfg(target_os = "linux")]
        assert!(name.ends_with(".tar.gz"));
        #[cfg(target_os = "windows")]
        assert!(name.ends_with(".zip") || name.ends_with(".exe"));
    }

    #[test]
    fn test_current_app_bundle_helper() {
        // When running `cargo test`, binary is inside `target/debug/deps`, not a .app bundle
        let bundle = current_app_bundle();
        if let Some(b) = bundle {
            assert!(b.extension().and_then(|s| s.to_str()) == Some("app"));
        }
    }

    #[test]
    fn test_random_update_check_delay_within_bounds() {
        let min = std::time::Duration::from_secs(UPDATE_CHECK_MIN_SECS);
        let max = std::time::Duration::from_secs(UPDATE_CHECK_MAX_SECS);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..16 {
            let d = random_update_check_delay();
            assert!(d >= min && d <= max, "delay {d:?} out of bounds");
            seen.insert(d.as_secs());
        }
        assert!(seen.len() > 1, "expected randomized delays");
    }

    #[test]
    fn test_parse_latest_tag_from_location() {
        assert_eq!(
            parse_latest_tag_from_location("https://github.com/h3ma209/Blitz/releases/tag/v0.2.49"),
            Some("v0.2.49")
        );
        assert_eq!(
            parse_latest_tag_from_location(
                "https://github.com/h3ma209/Blitz/releases/tag/v0.2.50?ref=app"
            ),
            Some("v0.2.50")
        );
        assert_eq!(
            parse_latest_tag_from_location("https://github.com/h3ma209/Blitz/releases"),
            None
        );
    }

    #[test]
    fn test_ensure_dir_writable_temp() {
        let dir = std::env::temp_dir().join(format!("blitz-wr-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(ensure_dir_writable(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
