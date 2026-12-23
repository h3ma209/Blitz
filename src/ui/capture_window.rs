//! `blitz __capture <job.json>`: boots the real workbench in an unfocused window with
//! the Runner results screen showing a recorded report, expands each requested row
//! through the UI, and snapshots the webview with the platform API
//! (WKWebView / WebView2 / WebKitGTK). Writes nothing to the user's data folder.
//! See `core::run_capture` for the parent side.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use dioxus::desktop::{use_window, Config, DesktopContext, LogicalSize, WindowBuilder};
use dioxus::prelude::*;

use crate::core::run_capture::{CaptureJob, CaptureManifest};

static JOB: OnceLock<CaptureJob> = OnceLock::new();

/// The job when this process is the screenshot window.
pub fn job() -> Option<&'static CaptureJob> {
    JOB.get()
}

/// Shots show only the stage: the request with its response, or the Collection Runner.
/// Everything around it is hidden, including the status line with the data folder path.
/// A background window throttles CSS transitions, so motion is off to avoid
/// catching a tab or row halfway. In the stacked layout the request pane is kept short
/// so the response gets most of the height.
const CAPTURE_CSS: &str = "*,*::before,*::after{transition:none!important;animation:none!important}\
    .app-shell{grid-template:minmax(0,1fr)/minmax(0,1fr)!important;grid-template-areas:'main'!important}\
    .app-shell>:not(.workbench),.workbench>:not(.workbench-stage),\
    .console-wrap,.status-line{display:none!important}\
    .workbench{--request-h:240px!important;border:0!important}";

pub fn launch(job_path: &str) -> i32 {
    let job: CaptureJob = match std::fs::read_to_string(job_path)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(job) => job,
        Err(e) => {
            eprintln!("capture: cannot read job {job_path}: {e}");
            return 2;
        }
    };
    let _ = JOB.set(job);
    crate::storage::json_store::set_read_only();

    let wb = WindowBuilder::new()
        .with_title("⚡ Blitz · capturing")
        // Never take focus from whatever the user is working in.
        .with_focused(false)
        .with_inner_size(LogicalSize::new(1440.0, 820.0));
    let cfg = Config::new()
        .with_background_color((30, 32, 33, 255))
        .with_window(wb)
        .with_custom_head(format!(
            "<style>{}</style><style>{CAPTURE_CSS}</style>",
            crate::brand::STYLES_CSS.as_str()
        ));
    #[cfg(not(target_os = "macos"))]
    let cfg = cfg.with_menu(None);

    dioxus::LaunchBuilder::desktop().with_cfg(cfg).launch(CaptureApp);
    0
}

#[component]
fn CaptureApp() -> Element {
    let win = use_window();
    use_hook(|| {
        #[cfg(target_os = "macos")]
        hide_from_dock();
    });
    use_future(move || {
        let win = win.clone();
        async move {
            let Some(job) = job() else { return };
            let mut manifest = CaptureManifest::default();
            if let Some(shot) = &job.request {
                let res = match show_response().await {
                    Ok(()) => snapshot_png(&win, shot.file.clone()).await,
                    Err(e) => Err(e),
                };
                match res {
                    Ok(()) => manifest.shots.push((0, shot.file.clone())),
                    Err(e) => manifest.errors.push(e),
                }
            }
            for s in &job.steps {
                let shown = show_row(s.index).await;
                let res = match shown {
                    Ok(()) => snapshot_png(&win, s.file.clone()).await,
                    Err(e) => Err(e),
                };
                match res {
                    Ok(()) => manifest.shots.push((s.index, s.file.clone())),
                    Err(e) => manifest.errors.push(format!("step {}: {e}", s.index + 1)),
                }
            }
            let body = serde_json::to_vec_pretty(&manifest).unwrap_or_default();
            let code = i32::from(std::fs::write(&job.manifest, body).is_err());
            std::process::exit(code);
        }
    });
    rsx! {
        crate::ui::Workbench {}
    }
}

/// Wait until boot is over and the request tab shows the loaded response.
async fn show_response() -> Result<(), String> {
    let js = r#"
        const sleep = ms => new Promise(r => setTimeout(r, ms));
        const ready = () => !document.querySelector('.startup-splash')
            && document.querySelector('.response-body, .response-diagnose-panel')
            && !document.querySelector('.response-empty-hero');
        const until = Date.now() + 15000;
        while (!ready() && Date.now() < until) await sleep(50);
        if (!ready()) return 'response panel did not show the response';
        // The bullet marks a request that has a body: show it instead of the query params.
        [...document.querySelectorAll('.builder-tab')]
            .find(t => t.textContent.trim() === 'Body •')?.click();
        await new Promise(r => { requestAnimationFrame(() => r()); setTimeout(r, 250); });
        return 'ok';
    "#;
    match tokio::time::timeout(Duration::from_secs(25), document::eval(js)).await {
        Ok(Ok(v)) if v.as_str() == Some("ok") => Ok(()),
        Ok(Ok(v)) => Err(v.as_str().unwrap_or("unexpected page state").to_string()),
        Ok(Err(e)) => Err(format!("page script failed: {e}")),
        Err(_) => Err("request tab did not appear in time".into()),
    }
}

/// Through the Runner results UI: collapse open rows, expand row `index`, scroll it to
/// the top and wait for a frame. Occluded or minimized windows throttle
/// requestAnimationFrame, so every wait has a timeout.
async fn show_row(index: usize) -> Result<(), String> {
    let js = format!(
        r#"
        const sleep = ms => new Promise(r => setTimeout(r, ms));
        const rows = () => document.querySelectorAll('.runner-results-list .runner-result-item');
        const resultsTab = () => [...document.querySelectorAll('.runner-right-tabs .vars-tab')]
            .find(t => t.textContent.trim().startsWith('Results'));
        let until = Date.now() + 15000;
        while ((rows().length <= {index} || document.querySelector('.startup-splash')) && Date.now() < until) {{
            const tab = resultsTab();
            if (tab && !tab.classList.contains('active')) tab.click();
            await sleep(50);
        }}
        if (rows().length <= {index}) return 'results row {index} not found';
        for (const open of document.querySelectorAll('.runner-results-list .runner-result-details')) {{
            open.closest('.runner-result-item')?.querySelector('.runner-result-summary')?.click();
        }}
        until = Date.now() + 3000;
        while (document.querySelector('.runner-results-list .runner-result-details') && Date.now() < until) {{
            await sleep(16);
        }}
        rows()[{index}].querySelector('.runner-result-summary').click();
        until = Date.now() + 3000;
        while (!rows()[{index}].querySelector('.runner-result-details') && Date.now() < until) {{
            await sleep(16);
        }}
        rows()[{index}].querySelectorAll('details').forEach(d => d.open = true);
        rows()[{index}].scrollIntoView({{ block: 'nearest' }});
        await new Promise(r => {{ requestAnimationFrame(() => r()); setTimeout(r, 250); }});
        return 'ok';
        "#
    );
    let eval = document::eval(&js);
    match tokio::time::timeout(Duration::from_secs(25), eval).await {
        Ok(Ok(v)) if v.as_str() == Some("ok") => Ok(()),
        Ok(Ok(v)) => Err(v.as_str().unwrap_or("unexpected page state").to_string()),
        Ok(Err(e)) => Err(format!("page script failed: {e}")),
        Err(_) => Err("results screen did not appear in time".into()),
    }
}

#[cfg(target_os = "macos")]
fn hide_from_dock() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

/// Snapshot the visible webview into `path` as PNG.
async fn snapshot_png(win: &DesktopContext, path: PathBuf) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    platform::snapshot(win, path, Box::new(move |res| {
        let _ = tx.send(res);
    }))?;
    match tokio::time::timeout(Duration::from_secs(10), rx).await {
        Ok(Ok(res)) => res,
        Ok(Err(_)) => Err("snapshot callback dropped".into()),
        Err(_) => Err("snapshot timed out".into()),
    }
}

type Done = Box<dyn FnOnce(Result<(), String>) + 'static>;

fn ensure_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(p) => std::fs::create_dir_all(p).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use block2::RcBlock;
    use dioxus::desktop::wry::WebViewExtMacOS;
    use dioxus::desktop::DesktopContext;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError, NSString};

    use super::Done;

    pub fn snapshot(win: &DesktopContext, path: PathBuf, done: Done) -> Result<(), String> {
        super::ensure_parent(&path)?;
        let webview = win.webview.webview();
        // The handler is an Fn block; hand `done` out exactly once.
        let done = RefCell::new(Some(done));
        let block = RcBlock::new(move |img: *mut NSImage, err: *mut NSError| {
            let Some(done) = done.borrow_mut().take() else { return };
            let res = match unsafe { img.as_ref() } {
                Some(img) => write_png(img, &path),
                None => Err(unsafe { err.as_ref() }
                    .map(|e| e.localizedDescription().to_string())
                    .unwrap_or_else(|| "snapshot returned no image".into())),
            };
            done(res);
        });
        unsafe { webview.takeSnapshotWithConfiguration_completionHandler(None, &block) };
        Ok(())
    }

    fn write_png(img: &NSImage, path: &std::path::Path) -> Result<(), String> {
        let tiff = img.TIFFRepresentation().ok_or("no TIFF data")?;
        let rep = NSBitmapImageRep::imageRepWithData(&tiff).ok_or("cannot decode snapshot")?;
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }
        .ok_or("cannot encode PNG")?;
        let target = NSString::from_str(&path.to_string_lossy());
        if png.writeToFile_atomically(&target, true) {
            Ok(())
        } else {
            Err(format!("cannot write {}", path.display()))
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::path::PathBuf;

    use dioxus::desktop::wry::WebViewExtWindows;
    use dioxus::desktop::DesktopContext;
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{STGM_CREATE, STGM_WRITE};
    use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

    use super::Done;

    /// FILE_ATTRIBUTE_NORMAL
    const NORMAL: u32 = 0x80;

    pub fn snapshot(win: &DesktopContext, path: PathBuf, done: Done) -> Result<(), String> {
        super::ensure_parent(&path)?;
        let controller = win.webview.controller();
        let core = unsafe { controller.CoreWebView2() }.map_err(|e| e.to_string())?;
        // WebView2 writes the PNG straight into a file-backed stream.
        let stream = unsafe {
            SHCreateStreamOnFileEx(&HSTRING::from(path.as_os_str()), (STGM_CREATE | STGM_WRITE).0, NORMAL, true, None)
        }
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let keep = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |res| {
            drop(keep); // closes the file
            done(res.map_err(|e| e.to_string()));
            Ok(())
        }));
        unsafe { core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler) }
            .map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::path::PathBuf;

    use dioxus::desktop::wry::WebViewExtUnix;
    use dioxus::desktop::DesktopContext;
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};

    use super::Done;

    pub fn snapshot(win: &DesktopContext, path: PathBuf, done: Done) -> Result<(), String> {
        super::ensure_parent(&path)?;
        let webview = win.webview.webview();
        webview.snapshot(
            SnapshotRegion::Visible,
            SnapshotOptions::NONE,
            None::<&webkit2gtk::gio::Cancellable>,
            move |res| {
                let out = res.map_err(|e| e.to_string()).and_then(|surface| {
                    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
                    surface.write_to_png(&mut file).map_err(|e| e.to_string())
                });
                done(out);
            },
        );
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    use std::path::PathBuf;

    use dioxus::desktop::DesktopContext;

    use super::Done;

    pub fn snapshot(_: &DesktopContext, _: PathBuf, _: Done) -> Result<(), String> {
        Err("screenshots are not supported on this platform".into())
    }
}
