//! Autostart integration:
//! - Linux: XDG autostart desktop entry (`~/.config/autostart/tips.desktop`);
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `Tips`;
//! - macOS: `~/Library/LaunchAgents/com.tips.app.plist`.
//!
//! Pure builders and file helpers are unit-tested on Linux; Windows registry
//! and macOS LaunchAgent runtime behavior need real-device validation (see
//! `docs/MVP-GAPS.md`).

#![cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]

use std::path::{Path, PathBuf};

pub const DESKTOP_FILE_NAME: &str = "tips.desktop";

#[allow(dead_code)]
pub const WINDOWS_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[allow(dead_code)]
pub const WINDOWS_RUN_VALUE: &str = "Tips";
#[allow(dead_code)]
pub const MACOS_LAUNCH_AGENT_LABEL: &str = "com.tips.app";
#[allow(dead_code)]
pub const MACOS_PLIST_NAME: &str = "com.tips.app.plist";

/// Command stored in the Windows Run registry value (quoted executable path).
#[allow(dead_code)]
pub fn windows_run_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    format!("\"{}\"", raw.replace('"', "\\\""))
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// LaunchAgent property list with `RunAtLoad=true` for the current executable.
#[allow(dead_code)]
pub fn launch_agent_plist(exe: &Path, label: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>{}</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>{}</string>\n\
         \t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         \t<key>KeepAlive</key>\n\
         \t<false/>\n\
         </dict>\n\
         </plist>\n",
        xml_escape(label),
        xml_escape(&exe.to_string_lossy())
    )
}

/// `~/Library/LaunchAgents/com.tips.app.plist`.
#[allow(dead_code)]
pub fn launch_agent_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(MACOS_PLIST_NAME)
}

/// Write or remove a LaunchAgent plist atomically (temp file + rename).
#[allow(dead_code)]
fn set_plist_at(path: &Path, exe: &Path, enabled: bool) -> Result<PathBuf, String> {
    if enabled {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("create LaunchAgents dir {}: {err}", parent.display()))?;
        }
        let tmp = path.with_extension("plist.tmp");
        std::fs::write(&tmp, launch_agent_plist(exe, MACOS_LAUNCH_AGENT_LABEL))
            .map_err(|err| format!("write {}: {err}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|err| {
            let _ = std::fs::remove_file(&tmp);
            format!("rename {}: {err}", path.display())
        })?;
    } else {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("remove {}: {err}", path.display())),
        }
    }
    Ok(path.to_path_buf())
}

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

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::*;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey,
        RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };

    fn wide(input: &str) -> Vec<u16> {
        input.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_run_key(access: u32) -> Result<HKEY, String> {
        let key = wide(WINDOWS_RUN_KEY);
        let mut handle: HKEY = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, access, &mut handle) };
        if status != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW({WINDOWS_RUN_KEY}) failed: {status}"));
        }
        Ok(handle)
    }

    fn display_path() -> PathBuf {
        PathBuf::from(format!("HKCU\\{WINDOWS_RUN_KEY}\\{WINDOWS_RUN_VALUE}"))
    }

    pub(super) fn is_enabled() -> bool {
        let Ok(handle) = open_run_key(KEY_QUERY_VALUE) else {
            return false;
        };
        let name = wide(WINDOWS_RUN_VALUE);
        let mut kind = 0u32;
        let mut size = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                handle,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        unsafe {
            RegCloseKey(handle);
        }
        status == ERROR_SUCCESS
    }

    pub(super) fn current_path() -> Option<PathBuf> {
        Some(display_path())
    }

    pub(super) fn set_enabled(enabled: bool) -> Result<PathBuf, String> {
        let exe = std::env::current_exe()
            .map_err(|err| format!("resolve current executable: {err}"))?;
        let handle = open_run_key(KEY_SET_VALUE)?;
        let name = wide(WINDOWS_RUN_VALUE);
        let status = if enabled {
            let command = windows_run_command(&exe);
            let data = wide(&command);
            unsafe {
                RegSetValueExW(
                    handle,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr() as *const u8,
                    (data.len() * 2) as u32,
                )
            }
        } else {
            let status = unsafe { RegDeleteValueW(handle, name.as_ptr()) };
            if status == ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                status
            }
        };
        unsafe {
            RegCloseKey(handle);
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "updating HKCU\\{WINDOWS_RUN_KEY}\\{WINDOWS_RUN_VALUE} failed: {status}"
            ));
        }
        Ok(display_path())
    }
}

#[cfg(target_os = "windows")]
pub fn is_enabled() -> bool {
    windows_impl::is_enabled()
}

#[cfg(target_os = "windows")]
pub fn current_path() -> Option<PathBuf> {
    windows_impl::current_path()
}

#[cfg(target_os = "windows")]
pub fn set_enabled(enabled: bool) -> Result<PathBuf, String> {
    windows_impl::set_enabled(enabled)
}

#[cfg(target_os = "macos")]
mod macos_impl {
    use super::*;

    fn home_dir() -> Option<PathBuf> {
        std::env::var("HOME")
            .ok()
            .filter(|home| !home.trim().is_empty())
            .map(PathBuf::from)
    }

    pub(super) fn is_enabled() -> bool {
        home_dir()
            .map(|home| launch_agent_path(&home).is_file())
            .unwrap_or(false)
    }

    pub(super) fn current_path() -> Option<PathBuf> {
        home_dir().map(|home| launch_agent_path(&home))
    }

    pub(super) fn set_enabled(enabled: bool) -> Result<PathBuf, String> {
        let home = home_dir().ok_or_else(|| "cannot resolve HOME".to_string())?;
        let exe = std::env::current_exe()
            .map_err(|err| format!("resolve current executable: {err}"))?;
        let path = launch_agent_path(&home);
        set_plist_at(&path, &exe, enabled)
    }
}

#[cfg(target_os = "macos")]
pub fn is_enabled() -> bool {
    macos_impl::is_enabled()
}

#[cfg(target_os = "macos")]
pub fn current_path() -> Option<PathBuf> {
    macos_impl::current_path()
}

#[cfg(target_os = "macos")]
pub fn set_enabled(enabled: bool) -> Result<PathBuf, String> {
    macos_impl::set_enabled(enabled)
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub fn is_enabled() -> bool {
    false
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub fn current_path() -> Option<PathBuf> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub fn set_enabled(_enabled: bool) -> Result<PathBuf, String> {
    Err("autostart is not supported on this platform".to_string())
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

    #[test]
    fn windows_run_command_quotes_executable() {
        assert_eq!(
            windows_run_command(Path::new(r"C:\Program Files\Tips\tips-app.exe")),
            "\"C:\\Program Files\\Tips\\tips-app.exe\""
        );
    }

    #[test]
    fn launch_agent_plist_has_required_keys_and_escapes_xml() {
        let plist = launch_agent_plist(
            Path::new("/Applications/Tips & Co/tips-app"),
            MACOS_LAUNCH_AGENT_LABEL,
        );
        assert!(plist.contains("<key>Label</key>"));
        assert!(plist.contains("<string>com.tips.app</string>"));
        assert!(plist.contains("<key>ProgramArguments</key>"));
        assert!(plist.contains("<string>/Applications/Tips &amp; Co/tips-app</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(plist.contains("<true/>"));
        assert_eq!(
            launch_agent_path(Path::new("/Users/demo")),
            PathBuf::from("/Users/demo/Library/LaunchAgents/com.tips.app.plist")
        );
    }

    #[test]
    fn plist_enable_and_disable_are_idempotent() {
        let root = temp_dir("plist");
        let path = launch_agent_path(&root);
        let exe = Path::new("/Applications/Tips/tips-app");
        set_plist_at(&path, exe, true).unwrap();
        assert!(path.is_file());
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("/Applications/Tips/tips-app"));
        set_plist_at(&path, exe, true).unwrap();
        set_plist_at(&path, exe, false).unwrap();
        assert!(!path.exists());
        set_plist_at(&path, exe, false).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
}
