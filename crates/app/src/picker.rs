//! System image file picker backed by `rfd`, with a deterministic fallback
//! path dialog when the picker is unavailable or produces no selection.

#![cfg_attr(not(feature = "gpui-component-ui"), allow(dead_code))]

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickOutcome {
    Selected(PathBuf),
    /// The system picker failed, was unavailable, or was cancelled; the app
    /// opens its built-in path input dialog instead.
    Fallback,
}

/// Environment override (`TIPS_FILE_PICKER=fallback`) to force the built-in
/// path dialog (also used by tests/headless sessions).
pub fn picker_env_forces_fallback(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("fallback" | "off" | "0" | "false")
    )
}

pub fn interpret_pick(result: Option<PathBuf>) -> PickOutcome {
    match result {
        Some(path) => PickOutcome::Selected(path),
        None => PickOutcome::Fallback,
    }
}

/// Open the native file picker (XDG Desktop Portal via rfd on Linux; native
/// dialogs on Windows/macOS). Returns `None` on cancel or failure.
pub fn pick_image_file(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp"])
        .pick_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interprets_selected_and_missing_results() {
        let path = PathBuf::from("/tmp/photo.png");
        assert_eq!(
            interpret_pick(Some(path.clone())),
            PickOutcome::Selected(path)
        );
        assert_eq!(interpret_pick(None), PickOutcome::Fallback);
    }

    #[test]
    fn detects_fallback_env_override() {
        assert!(picker_env_forces_fallback(Some("fallback")));
        assert!(picker_env_forces_fallback(Some(" FALLBACK ")));
        assert!(picker_env_forces_fallback(Some("off")));
        assert!(!picker_env_forces_fallback(Some("rfd")));
        assert!(!picker_env_forces_fallback(None));
    }
}
