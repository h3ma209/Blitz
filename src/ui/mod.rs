//! Requester workbench shell (reports/02 product-docs UX mapping).

mod assertions_editor;
pub(crate) mod code_editor;
mod collection_editor;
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

#[cfg(test)]
mod tests {
    use super::list_window;

    #[test]
    fn list_window_keeps_short_and_slices_long_lists() {
        assert_eq!(list_window(40, 20, 100, 120), (0, 40));
        let (s, e) = list_window(500, 250, 100, 120);
        assert!(s <= 250 && 250 < e);
        assert_eq!(e - s, 120);
        assert_eq!(list_window(500, 999, 100, 120), (380, 500));
    }
}
