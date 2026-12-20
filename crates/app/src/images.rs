//! Image import, Markdown reference scanning and orphan cleanup.

#![cfg_attr(not(feature = "gpui-component-ui"), allow(dead_code))]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tips_core::db::Note;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrphanCleanup {
    pub removed: Vec<String>,
    pub kept: Vec<String>,
    pub errors: Vec<String>,
}

pub fn validate_image_source(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("file not found: {}", path.display()));
    }
    if !path.is_file() {
        return Err(format!("not a file: {}", path.display()));
    }
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Ok(()),
        _ => Err(format!(
            "unsupported image type `{ext}` (expected png/jpg/jpeg/gif/webp)"
        )),
    }
}

pub fn image_dest_filename(now_ms: u64, original: &Path) -> String {
    let base = original
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("image");
    let sanitized: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{now_ms}_{sanitized}")
}

fn unique_image_dest(images_dir: &Path, now_ms: u64, original: &Path) -> PathBuf {
    let base_name = image_dest_filename(now_ms, original);
    let candidate = images_dir.join(&base_name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match base_name.rsplit_once('.') {
        Some((stem, ext)) => (stem.to_string(), format!(".{ext}")),
        None => (base_name.clone(), String::new()),
    };
    let mut suffix = 1u32;
    loop {
        let candidate = images_dir.join(format!("{stem}_{suffix}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
        suffix += 1;
    }
}

/// Validate and copy an image into `<data_dir>/images/`, returning the
/// Markdown-relative path (`images/<file>`).
pub fn import_image_file(data_dir: &Path, source: &Path, now_ms: u64) -> Result<String, String> {
    validate_image_source(source)?;
    let images_dir = data_dir.join("images");
    std::fs::create_dir_all(&images_dir).map_err(|err| format!("create images dir: {err}"))?;
    let dest = unique_image_dest(&images_dir, now_ms, source);
    std::fs::copy(source, &dest).map_err(|err| format!("copy image: {err}"))?;
    let file_name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "invalid destination image name".to_string())?;
    Ok(format!("images/{file_name}"))
}

/// Collect file names under `images/` referenced by any note body. The scan
/// is deliberately conservative: it matches Markdown image links, HTML
/// `<img src>`, `./images/...` and absolute paths containing `images/`.
pub fn referenced_image_files(notes: &[Note]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for note in notes {
        let body = note.body.replace('\\', "/");
        let mut rest = body.as_str();
        while let Some(pos) = rest.find("images/") {
            let after = &rest[pos + "images/".len()..];
            let end = after
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(
                            c,
                            ')' | '"'
                                | '\''
                                | '>'
                                | '<'
                                | '?'
                                | '#'
                                | ']'
                                | '}'
                                | ','
                                | ';'
                                | '，'
                                | '。'
                                | '；'
                        )
                })
                .unwrap_or(after.len());
            let name = after[..end].trim_end_matches(['.', ',', ';', ':']);
            if !name.is_empty() && !name.contains('/') {
                out.insert(name.to_string());
            }
            rest = &after[end..];
        }
    }
    out
}

/// Remove files under `<data_dir>/images/` that are no longer referenced by
/// any of the remaining notes.
pub fn cleanup_orphan_images(data_dir: &Path, remaining_notes: &[Note]) -> OrphanCleanup {
    let mut cleanup = OrphanCleanup::default();
    let images_dir = data_dir.join("images");
    if !images_dir.is_dir() {
        return cleanup;
    }
    let referenced = referenced_image_files(remaining_notes);
    let entries = match std::fs::read_dir(&images_dir) {
        Ok(entries) => entries,
        Err(err) => {
            let message = format!("read images dir: {err}");
            log::error!("{message}");
            cleanup.errors.push(message);
            return cleanup;
        }
    };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                match entry.file_type() {
                    Ok(file_type) if file_type.is_file() => {}
                    _ => continue,
                }
                if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                    files.push((name.to_string(), path));
                }
            }
            Err(err) => {
                let message = format!("read images entry: {err}");
                log::error!("{message}");
                cleanup.errors.push(message);
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path) in files {
        if referenced.contains(&name) {
            cleanup.kept.push(name);
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                log::info!("removed orphan image: {name}");
                cleanup.removed.push(name);
            }
            Err(err) => {
                let message = format!("remove orphan image {name}: {err}");
                log::error!("{message}");
                cleanup.errors.push(message);
            }
        }
    }
    cleanup
}

pub fn sanitize_alt(alt: &str) -> String {
    alt.replace(['\n', '\r'], " ")
        .replace(']', ")")
        .trim()
        .to_string()
}

pub fn append_image_markdown(existing: &str, relative: &str, alt: &str) -> String {
    let snippet = format!("![{}]({})", sanitize_alt(alt), relative);
    if existing.is_empty() {
        format!("{snippet}\n")
    } else if existing.ends_with("\n\n") {
        format!("{existing}{snippet}\n")
    } else if existing.ends_with('\n') {
        format!("{existing}\n{snippet}\n")
    } else {
        format!("{existing}\n\n{snippet}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use tips_core::db::Database;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "tips-images-{tag}-{}-{}-{n}",
            std::process::id(),
            crate::report::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn import_copies_with_unique_names_and_rejects_non_images() {
        let root = temp_dir("import");
        let data_dir = root.join("data");
        let source = root.join("My Photo (1).png");
        std::fs::write(&source, b"png-bytes").unwrap();

        let first = import_image_file(&data_dir, &source, 1234).unwrap();
        let second = import_image_file(&data_dir, &source, 1234).unwrap();
        assert_eq!(first, "images/1234_My_Photo__1_.png");
        assert_eq!(second, "images/1234_My_Photo__1__1.png");
        assert_eq!(std::fs::read(data_dir.join(&first)).unwrap(), b"png-bytes");
        assert_eq!(std::fs::read(data_dir.join(&second)).unwrap(), b"png-bytes");

        let txt = root.join("notes.txt");
        std::fs::write(&txt, b"nope").unwrap();
        assert!(import_image_file(&data_dir, &txt, 1).is_err());
        assert!(import_image_file(&data_dir, &root.join("missing.png"), 1).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn referenced_images_cover_markdown_html_and_paths() {
        let notes = vec![
            Note {
                id: 1,
                title: "a".into(),
                body: "![alt](images/a.png)\n![b](./images/b.png \"title\")".into(),
                pinned: false,
                updated_at: String::new(),
                tag: String::new(),
                variant: "default".to_string(),
            },
            Note {
                id: 2,
                title: "b".into(),
                body: "<img src=\"images/c.png\"> and images\\d.png".into(),
                pinned: false,
                updated_at: String::new(),
                tag: String::new(),
                variant: "default".to_string(),
            },
            Note {
                id: 3,
                title: "c".into(),
                body: "plain images/e.png, other/images2/f.png, ![x](<images/g.png>)".into(),
                pinned: false,
                updated_at: String::new(),
                tag: String::new(),
                variant: "default".to_string(),
            },
        ];
        let referenced = referenced_image_files(&notes);
        let expected: BTreeSet<String> = ["a.png", "b.png", "c.png", "d.png", "e.png", "g.png"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(referenced, expected);
    }

    #[test]
    fn cleanup_removes_only_unreferenced_files() {
        let root = temp_dir("cleanup");
        let images = root.join("images");
        std::fs::create_dir_all(&images).unwrap();
        for name in ["a.png", "b.png", "c.png", "d.png"] {
            std::fs::write(images.join(name), b"img").unwrap();
        }
        let notes = vec![
            Note {
                id: 1,
                title: "one".into(),
                body: "![a](images/a.png) ![shared](images/b.png)".into(),
                pinned: false,
                updated_at: String::new(),
                tag: String::new(),
                variant: "default".to_string(),
            },
            Note {
                id: 2,
                title: "two".into(),
                body: "![shared](images/b.png)".into(),
                pinned: false,
                updated_at: String::new(),
                tag: String::new(),
                variant: "default".to_string(),
            },
        ];
        let cleanup = cleanup_orphan_images(&root, &notes);
        assert_eq!(cleanup.removed, vec!["c.png", "d.png"]);
        assert_eq!(cleanup.kept, vec!["a.png", "b.png"]);
        assert!(cleanup.errors.is_empty());
        assert!(images.join("a.png").exists());
        assert!(images.join("b.png").exists());
        assert!(!images.join("c.png").exists());
        assert!(!images.join("d.png").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_note_cleanup_keeps_shared_and_removes_exclusive_images() {
        let root = temp_dir("db-cleanup");
        let db = Database::open(&root.join("tips.db")).unwrap();
        let images = root.join("images");
        std::fs::create_dir_all(&images).unwrap();
        for name in ["one.png", "shared.png", "two.png"] {
            std::fs::write(images.join(name), b"img").unwrap();
        }
        let n1 = db
            .create_note(
                "one",
                "![one](images/one.png) ![s](images/shared.png)",
                false,
            )
            .unwrap();
        db.create_note("two", "![s](images/shared.png) ![t](images/two.png)", false)
            .unwrap();
        db.delete_note(n1).unwrap();
        let remaining = db.list_notes().unwrap();
        let cleanup = cleanup_orphan_images(&root, &remaining);
        assert_eq!(cleanup.removed, vec!["one.png"]);
        assert_eq!(cleanup.kept, vec!["shared.png", "two.png"]);
        assert!(!images.join("one.png").exists());
        assert!(images.join("shared.png").exists());
        assert!(images.join("two.png").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn markdown_helpers_escape_alt_and_space_images() {
        assert_eq!(
            append_image_markdown("hello", "images/a.png", "a ] b"),
            "hello\n\n![a ) b](images/a.png)\n"
        );
        assert_eq!(
            append_image_markdown("# Title\n", "images/a.png", ""),
            "# Title\n\n![](images/a.png)\n"
        );
        assert_eq!(
            append_image_markdown("", "images/a.png", "alt"),
            "![alt](images/a.png)\n"
        );
        assert_eq!(
            image_dest_filename(1234, Path::new("/tmp/My Photo (1).png")),
            "1234_My_Photo__1_.png"
        );
    }
}
