//! Workspace assets management for file payloads, metadata, and binary attachments.
//! Stored in `assets/` at the workspace root; Git sync copies the files requests use to and from the clone.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::core::collection::{Collection, CollectionItem};

pub const DEFAULT_ASSETS_DIR: &str = "assets";

/// Ensures that the workspace `assets/` directory (and subfolders) exists.
/// Sanitizes `subfolder` components to prevent directory traversal outside `assets/`.
pub fn ensure_assets_dir(workspace_root: &Path, subfolder: Option<&str>) -> std::io::Result<PathBuf> {
    let mut dir = workspace_root.join(DEFAULT_ASSETS_DIR);
    if let Some(sub) = subfolder {
        for comp in Path::new(sub).components() {
            if let std::path::Component::Normal(c) = comp {
                dir = dir.join(c);
            }
        }
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn same_contents(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let file_len = |p: &Path| {
        fs::symlink_metadata(p)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
    };
    let (Some(la), Some(lb)) = (file_len(a), file_len(b)) else {
        return false;
    };
    if la != lb {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let read_chunk = |f: &mut fs::File, buf: &mut [u8]| -> Option<usize> {
        let mut total = 0;
        while total < buf.len() {
            match f.read(&mut buf[total..]) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(_) => return None,
            }
        }
        Some(total)
    };
    let mut ba = vec![0u8; 64 * 1024];
    let mut bb = vec![0u8; 64 * 1024];
    loop {
        let (Some(na), Some(nb)) = (read_chunk(&mut fa, &mut ba), read_chunk(&mut fb, &mut bb)) else {
            return false;
        };
        if na != nb || ba[..na] != bb[..nb] {
            return false;
        }
        if na == 0 {
            return true;
        }
    }
}

/// First of `name.ext`, `name-1.ext`, `name-2.ext`… (counting from `first`) in `dir`
/// that is free or already holds the contents of `source`.
fn free_or_same_path(dir: &Path, name: &Path, source: &Path, first: usize) -> PathBuf {
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let ext = name.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (first..)
        .map(|n| if n == 0 { dir.join(name) } else { dir.join(format!("{stem}-{n}{ext}")) })
        .find(|p| !p.exists() || same_contents(p, source))
        .expect("unbounded range")
}

/// Copies an external file into `<workspace_root>/assets/[subfolder]/<filename>`
/// and returns the relative path from the workspace root (e.g. `assets/payloads/data.json`).
/// Reuses a file with identical content; a different file with the same name is kept
/// and the new one gets a numbered name (`data-1.json`).
pub fn copy_file_to_assets(
    workspace_root: &Path,
    source_path: &Path,
    subfolder: Option<&str>,
) -> Result<String, String> {
    if !source_path.exists() {
        return Err(format!("Source file does not exist: {}", source_path.display()));
    }
    let file_name = source_path
        .file_name()
        .ok_or_else(|| "Invalid file name".to_string())?;

    let dest_dir = ensure_assets_dir(workspace_root, subfolder)
        .map_err(|e| format!("Failed to create assets directory: {e}"))?;
    let dest_path = free_or_same_path(&dest_dir, Path::new(file_name), source_path, 0);
    if !dest_path.exists() {
        fs::copy(source_path, &dest_path)
            .map_err(|e| format!("Failed to copy file to assets: {e}"))?;
    }

    // `/` on every OS: the path is shared with teammates through Git sync.
    let rel = dest_path.strip_prefix(workspace_root).unwrap_or(&dest_path);
    let parts: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect();
    Ok(parts.join("/"))
}

/// GitHub rejects a push that contains a larger file.
const MAX_SYNCED_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// Copy the uploaded files that `collections` use from the data folder into the Git clone.
/// Files no request uses any more stay in the clone.
pub fn export_used_assets(
    data_root: &Path,
    clone: &Path,
    collections: &[Collection],
) -> Result<(), String> {
    fn walk<'a>(items: &'a [CollectionItem], out: &mut Vec<&'a str>) {
        for item in items {
            match item {
                CollectionItem::Folder(f) => walk(&f.items, out),
                CollectionItem::Request(r) => {
                    out.push(r.binary_path.trim());
                    out.extend(r.body_formdata.iter().filter(|f| f.is_file).map(|f| f.value.trim()));
                }
            }
        }
    }
    let mut used = Vec::new();
    for col in collections {
        walk(&col.items, &mut used);
    }
    for rel in used {
        // Only plain `assets/…` paths: `assets/../vault.json` must not reach Git.
        let path = Path::new(rel);
        if !path.starts_with(DEFAULT_ASSETS_DIR)
            || !path.components().all(|c| matches!(c, Component::Normal(_)))
        {
            continue;
        }
        let (src, dest) = (data_root.join(path), clone.join(path));
        let Ok(meta) = fs::metadata(&src) else { continue };
        if !meta.is_file() || same_contents(&src, &dest) {
            continue;
        }
        if meta.len() > MAX_SYNCED_FILE_BYTES {
            return Err(format!("{rel} is over 100 MB, too large for Git. Pick it with Browse… instead"));
        }
        let copy = || -> std::io::Result<()> {
            fs::create_dir_all(dest.parent().unwrap_or(clone))?;
            fs::copy(&src, &dest)?;
            // Uploads must reach teammates byte for byte (no CRLF conversion on Windows).
            let attrs = clone.join(".gitattributes");
            if !attrs.exists() {
                fs::write(attrs, "assets/** -text\n")?;
            }
            Ok(())
        };
        copy().map_err(|e| format!("copy {rel}: {e}"))?;
    }
    Ok(())
}

/// Copy the uploaded files in the Git clone into the data folder, where requests read them.
/// A different local file with the same name is kept under a numbered name.
pub fn import_assets(clone: &Path, data_root: &Path) -> Result<(), String> {
    fn walk(from: &Path, to: &Path) -> std::io::Result<()> {
        // `symlink_metadata` / `file_type` do not follow links: a repo must not pull in outside files.
        if !fs::symlink_metadata(from).is_ok_and(|m| m.is_dir()) {
            return Ok(());
        }
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let (src, dest) = (entry.path(), to.join(entry.file_name()));
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(&src, &dest)?;
            } else if kind.is_file() && !same_contents(&src, &dest) {
                if fs::symlink_metadata(&dest).is_ok_and(|m| m.is_file()) {
                    let kept = free_or_same_path(to, Path::new(&entry.file_name()), &dest, 1);
                    if !kept.exists() {
                        fs::copy(&dest, kept)?;
                    }
                }
                fs::copy(&src, &dest)?;
            }
        }
        Ok(())
    }
    walk(&clone.join(DEFAULT_ASSETS_DIR), &data_root.join(DEFAULT_ASSETS_DIR))
        .map_err(|e| format!("copy uploaded files from Git: {e}"))
}

/// Resolves a file path for transmission.
/// If `file_path` is relative, resolves against `workspace_root`.
/// If absolute, returns as-is.
pub fn resolve_asset_path(workspace_root: &Path, file_path: &str) -> PathBuf {
    let p = Path::new(file_path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        workspace_root.join(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_assets_dir_creation_and_copy() {
        let unique_dir = std::env::temp_dir().join(format!("blitz_assets_test_{}", uuid::Uuid::new_v4()));
        let _ = fs::create_dir_all(&unique_dir);
        let ws = unique_dir.as_path();

        // create dummy source
        let src_file = ws.join("sample.pdf");
        fs::write(&src_file, b"%PDF-dummy-content").unwrap();

        let rel = copy_file_to_assets(ws, &src_file, Some("payloads")).unwrap();
        let normalized = rel.replace('\\', "/");
        assert_eq!(normalized, "assets/payloads/sample.pdf");

        let dest = resolve_asset_path(ws, &rel);
        assert!(dest.exists());
        assert_eq!(fs::read(&dest).unwrap(), b"%PDF-dummy-content");

        let _ = fs::remove_dir_all(&unique_dir);
    }

    #[test]
    fn same_name_uploads_keep_both_files() {
        let ws = std::env::temp_dir().join(format!("blitz_same_name_{}", uuid::Uuid::new_v4()));
        let upload = |dir: &str, text: &str| {
            fs::create_dir_all(ws.join(dir)).unwrap();
            let src = ws.join(dir).join("data.csv");
            fs::write(&src, text).unwrap();
            copy_file_to_assets(&ws, &src, Some("payloads")).unwrap()
        };
        assert_eq!(upload("a", "one"), "assets/payloads/data.csv");
        assert_eq!(upload("b", "two"), "assets/payloads/data-1.csv");
        assert_eq!(upload("a", "one"), "assets/payloads/data.csv");
        assert_eq!(upload("b", "two"), "assets/payloads/data-1.csv");
        assert_eq!(fs::read_to_string(ws.join("assets/payloads/data.csv")).unwrap(), "one");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_resolve_asset_path_absolute() {
        let ws = std::path::Path::new("/dummy/ws");
        let abs = if cfg!(windows) { "C:\\foo\\bar.txt" } else { "/var/data/foo.txt" };
        let resolved = resolve_asset_path(ws, abs);
        assert_eq!(resolved, PathBuf::from(abs));
    }

    #[test]
    fn test_assets_dir_sanitizes_traversal() {
        let unique_dir = std::env::temp_dir().join(format!("blitz_traversal_test_{}", uuid::Uuid::new_v4()));
        let dir = ensure_assets_dir(&unique_dir, Some("../../../escaped/sub")).unwrap();
        assert!(dir.starts_with(unique_dir.join(DEFAULT_ASSETS_DIR)));
        let _ = fs::remove_dir_all(&unique_dir);
    }
}
