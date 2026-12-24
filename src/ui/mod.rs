//! Requester workbench shell (reports/02 product-docs UX mapping).

mod assertions_editor;
pub(crate) mod capture_window;
pub(crate) mod code_editor;
mod collection_editor;
mod run_history;
pub(crate) mod command_palette;
mod comment_toggle;
mod conflict_resolver;
mod console_panel;
mod dismiss_backdrop;
mod empty_state;
mod env_diff_view;
mod env_selector;
pub(crate) mod icons;
mod json_highlight;
mod js_highlight;
mod line_comments;
mod var_autocomplete;
mod lint_panel;
mod loading;
mod modal_shell;
mod perf_modal;
mod request_builder;
mod response_viewer;
mod runner_panel;
mod select_menu;
pub(crate) mod settings_panel;
mod theme_selector;
mod sidebar;
mod sidebar_history;
mod sidebar_shortcuts;
mod team_modal;
mod toast;
mod var_hover;
mod whats_new_panel;
pub(crate) mod workbench;

pub(crate) use assertions_editor::AssertionsEditor;
pub(crate) use team_modal::TeamModal;
pub(crate) use toast::{push_toast, Toast, ToastContainer, ToastLevel};

pub(crate) use collection_editor::CollectionEditor;
pub(crate) use lint_panel::LintPanel;
pub(crate) use conflict_resolver::{ConflictResolver, ConflictState};
pub(crate) use dismiss_backdrop::DismissBackdrop;
pub(crate) use select_menu::{SelectMenu, SelectOption};
pub(crate) use empty_state::EmptyState;
pub(crate) use modal_shell::ModalShell;
pub(crate) use env_diff_view::EnvDiffView;
pub(crate) use perf_modal::PerformanceModal;
pub(crate) use whats_new_panel::{WhatsNewAction, WhatsNewPanel};

pub(crate) use code_editor::ScriptCodeEditor;
pub(crate) use line_comments::CommentableTextarea;
pub use workbench::Workbench;

/// Copy text to the system clipboard reliably across desktop OSes.
/// Uses Win32 `CF_UNICODETEXT` directly on Windows (since WebView2 `navigator.clipboard.writeText`
/// is often blocked in non-HTTPS custom-scheme contexts) and `navigator.clipboard.writeText` elsewhere.
pub(crate) fn copy_to_clipboard(text: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = copy_text_to_clipboard_windows(text);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let script = format!(
            "navigator.clipboard.writeText({});",
            serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
        );
        dioxus::prelude::spawn(async move {
            let _ = dioxus::prelude::document::eval(&script).await;
        });
    }
}

#[cfg(target_os = "windows")]
fn copy_text_to_clipboard_windows(text: &str) -> bool {
    use std::ffi::c_void;
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hWndNewOwner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(uFormat: u32, hMem: *mut c_void) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(uFlags: u32, dwBytes: usize) -> *mut c_void;
        fn GlobalLock(hMem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(hMem: *mut c_void) -> i32;
        fn GlobalFree(hMem: *mut c_void) -> *mut c_void;
    }

    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * std::mem::size_of::<u16>();

    let mut opened = false;
    for _ in 0..5 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if !opened {
        return false;
    }

    let ok = unsafe {
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            false
        } else {
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                GlobalFree(hmem);
                false
            } else {
                std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
                GlobalUnlock(hmem);
                if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                    GlobalFree(hmem);
                    false
                } else {
                    true
                }
            }
        }
    };
    unsafe {
        CloseClipboard();
    }
    ok
}

/// Compute a `[start, end)` visible slice for virtualized lists when `len > threshold`.
pub(crate) fn list_window(len: usize, anchor: usize, threshold: usize, span: usize) -> (usize, usize) {
    if len <= threshold || span == 0 {
        return (0, len);
    }
    let anchor = anchor.min(len - 1);
    let end = (anchor.saturating_sub(24) + span).min(len);
    let start = end.saturating_sub(span);
    (start, end)
}

/// Compute viewport-clamped, flip-up, zoom-adjusted `(left_css, top_css)` for a fixed floating menu.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn floating_menu_css_pos(
    cursor_x: f64,
    cursor_y: f64,
    menu_w: f64,
    menu_h: f64,
    viewport_w: f64,
    viewport_h: f64,
    zoom: f64,
    margin: f64,
) -> (f64, f64) {
    let z = if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 };
    let target_x = if cursor_x + menu_w + margin > viewport_w {
        (viewport_w - menu_w - margin).max(margin)
    } else {
        cursor_x.max(margin)
    };
    let target_y = if cursor_y + menu_h + margin > viewport_h {
        let flipped = cursor_y - menu_h;
        if flipped >= margin {
            flipped
        } else {
            (viewport_h - menu_h - margin).max(margin)
        }
    } else {
        cursor_y.max(margin)
    };
    (target_x / z, target_y / z)
}

/// JS snippet that positions a `position: fixed` floating menu element near `(x, y)`
/// with viewport clamping, flip-up near bottom edge, CSS zoom normalization, and
/// a second-pass `getBoundingClientRect` delta correction for any containing block.
pub(crate) fn floating_menu_place_script(element_id: &str, x: f64, y: f64) -> String {
    let id = serde_json::to_string(element_id).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"
        requestAnimationFrame(() => {{
            const el = document.getElementById({id});
            if (!el) return;
            const zoom = parseFloat(getComputedStyle(document.documentElement).zoom) || 1;
            const vw = document.documentElement.clientWidth || window.innerWidth;
            const vh = document.documentElement.clientHeight || window.innerHeight;
            const margin = 8;
            el.style.maxHeight = Math.max(120, Math.floor((vh - margin * 2) / zoom)) + 'px';
            const rect = el.getBoundingClientRect();
            const w = rect.width;
            const h = rect.height;
            let targetX = {x};
            let targetY = {y};
            if (targetX + w + margin > vw) {{
                targetX = Math.max(margin, vw - w - margin);
            }} else {{
                targetX = Math.max(margin, targetX);
            }}
            if (targetY + h + margin > vh) {{
                const flipped = targetY - h;
                targetY = flipped >= margin ? flipped : Math.max(margin, vh - h - margin);
            }} else {{
                targetY = Math.max(margin, targetY);
            }}
            el.style.left = (targetX / zoom) + 'px';
            el.style.top = (targetY / zoom) + 'px';
            const after = el.getBoundingClientRect();
            const dx = targetX - after.left;
            const dy = targetY - after.top;
            if (Math.abs(dx) > 0.5 || Math.abs(dy) > 0.5) {{
                el.style.left = (parseFloat(el.style.left) + dx / zoom) + 'px';
                el.style.top = (parseFloat(el.style.top) + dy / zoom) + 'px';
            }}
            el.style.visibility = 'visible';
        }});
        "#
    )
}

#[cfg(test)]
mod tests {
    use super::{floating_menu_css_pos, list_window};

    #[test]
    fn list_window_keeps_short_and_slices_long_lists() {
        assert_eq!(list_window(40, 20, 100, 120), (0, 40));
        let (s, e) = list_window(500, 250, 100, 120);
        assert!(s <= 250 && 250 < e);
        assert_eq!(e - s, 120);
        assert_eq!(list_window(500, 999, 100, 120), (380, 500));
    }

    #[test]
    fn floating_menu_css_pos_flips_clamps_and_unzooms() {
        assert_eq!(floating_menu_css_pos(100.0, 200.0, 180.0, 220.0, 1200.0, 800.0, 1.0, 8.0), (100.0, 200.0));
        assert_eq!(floating_menu_css_pos(100.0, 760.0, 180.0, 220.0, 1200.0, 800.0, 1.0, 8.0), (100.0, 540.0));
        assert_eq!(floating_menu_css_pos(100.0, 150.0, 180.0, 220.0, 1200.0, 250.0, 1.0, 8.0), (100.0, 22.0));
        assert_eq!(floating_menu_css_pos(1150.0, 100.0, 180.0, 220.0, 1200.0, 800.0, 1.0, 8.0), (1012.0, 100.0));
        assert_eq!(floating_menu_css_pos(125.0, 250.0, 180.0, 220.0, 1200.0, 800.0, 1.25, 8.0), (100.0, 200.0));
    }
}
