//! Linux XDG autostart integration (`~/.config/autostart/tips.desktop`).
//!
//! Windows Run-key and macOS LaunchAgent implementations are documented as
//! gaps in `docs/MVP-GAPS.md` (need real-device validation).

use std::path::{Path, PathBuf};

pub const DESKTOP_FILE_NAME: &str = "tips.desktop";

/// Quote an executable path for the freedesktop Desktop Entry `Exec=` field.
pub fn desktop_exec_quote(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let needs_quote = raw
        .chars()
        .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')));
    let escaped: String = raw
        .chars()
        .map(|c| match c {
            '%' => "%%".to_string(),
            c if needs_quote => match c {
                '\\' => "\\\\".to_string(),
                '"' => "\\\"".to_string(),
                '`' => "\\`".to_string(),
                '$' => "\\$".to_string(),
                other => other.to_string(),
            },
            c => c.to_string(),
        })
        .collect();
    if needs_quote {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

pub fn desktop_entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=Tips\n\
         Comment=Tips notes and todos\n\
         Exec={}\n\
         Icon=tips\n\
         Terminal=false\n\
         Categories=Utility;\n\
         StartupNotify=false\n\
         X-GNOME-Autostart-enabled=true\n",
        desktop_exec_quote(exe)
    )
}

impl AutostartLocation {
    pub fn new(config_home: &Path) -> Self {
        Self {
            config_home: config_home.to_path_buf(),
        }
    }

    pub fn file_path(&self) -> PathBuf {
        self.config_home.join("autostart").join(DESKTOP_FILE_NAME)
    }

    pub fn is_enabled(&self) -> bool {
        self.file_path().is_file()
    }

    pub fn set_enabled(&self, exe: &Path, enabled: bool) -> Result<PathBuf, String> {
        let path = self.file_path();
        if enabled {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|err| {
                    format!("create autostart directory {}: {err}", parent.display())
                })?;
            }
            let tmp = path.with_extension("desktop.tmp");
            std::fs::write(&tmp, desktop_entry(exe))
                .map_err(|err| format!("write {}: {err}", tmp.display()))?;
            std::fs::rename(&tmp, &path).map_err(|err| {
                let _ = std::fs::remove_file(&tmp);
                format!("rename {}: {err}", path.display())
            })?;
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(format!("remove {}: {err}", path.display())),
            }
        }
        Ok(path)
    }
}

pub struct AutostartLocation {
    config_home: PathBuf,
}

#[cfg(target_os = "linux")]
pub fn resolve_config_home() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Some(PathBuf::from(home).join(".config"));
    }
    None
}

#[cfg(target_os = "linux")]
fn location() -> Result<AutostartLocation, String> {
    let config_home = resolve_config_home()
        .ok_or_else(|| "cannot resolve XDG_CONFIG_HOME or HOME".to_string())?;
    Ok(AutostartLocation::new(&config_home))
}

#[cfg(target_os = "linux")]
pub fn is_enabled() -> bool {
    location().map(|loc| loc.is_enabled()).unwrap_or(false)
}

#[cfg(target_os = "linux")]
pub fn current_path() -> Option<PathBuf> {
    location().ok().map(|loc| loc.file_path())
}

#[cfg(target_os = "linux")]
pub fn set_enabled(enabled: bool) -> Result<PathBuf, String> {
    let loc = location()?;
    let exe = std::env::current_exe()
        .map_err(|err| format!("resolve current executable: {err}"))?;
    loc.set_enabled(&exe, enabled)
}

#[cfg(not(target_os = "linux"))]
pub fn is_enabled() -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn current_path() -> Option<PathBuf> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn set_enabled(_enabled: bool) -> Result<PathBuf, String> {
    Err("autostart is currently implemented for Linux XDG sessions only".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "tips-autostart-{tag}-{}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn quotes_exec_paths_per_desktop_entry_rules() {
        assert_eq!(
            desktop_exec_quote(Path::new("/usr/bin/tips-app")),
            "/usr/bin/tips-app"
        );
        assert_eq!(
            desktop_exec_quote(Path::new("/opt/My Apps/tips-app")),
            "\"/opt/My Apps/tips-app\""
        );
        assert_eq!(
            desktop_exec_quote(Path::new("/tmp/100% $x/tips")),
            "\"/tmp/100%% \\$x/tips\""
        );
    }

    #[test]
    fn desktop_entry_contains_required_fields() {
        let entry = desktop_entry(Path::new("/opt/tips/tips-app"));
        assert!(entry.contains("[Desktop Entry]"));
        assert!(entry.contains("Type=Application"));
        assert!(entry.contains("Exec=/opt/tips/tips-app"));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"));
        assert!(entry.contains("Terminal=false"));
    }

    #[test]
    fn enable_and_disable_are_idempotent() {
        let root = temp_dir("toggle");
        let loc = AutostartLocation::new(&root);
        let exe = Path::new("/opt/tips/tips-app");
        assert!(!loc.is_enabled());
        let path = loc.set_enabled(exe, true).unwrap();
        assert_eq!(path, root.join("autostart").join("tips.desktop"));
        assert!(path.is_file());
        assert!(loc.is_enabled());
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("Exec=/opt/tips/tips-app"));
        // Enabling twice stays enabled and does not fail.
        assert_eq!(loc.set_enabled(exe, true).unwrap(), path);
        loc.set_enabled(exe, false).unwrap();
        assert!(!path.exists());
        assert!(!loc.is_enabled());
        // Disabling twice stays disabled.
        loc.set_enabled(exe, false).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
}
