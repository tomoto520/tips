//! Global hotkey registration via `global-hotkey` 0.11.
//!
//! Linux support in 0.11 is X11-only; Wayland sessions will return the raw
//! backend error, which the M0/MVP report preserves verbatim.

#![cfg_attr(not(feature = "gpui-component-ui"), allow(dead_code))]

use global_hotkey::GlobalHotKeyManager;
use global_hotkey::hotkey::HotKey;

pub const DEFAULT_BINDING: &str = "Ctrl+Alt+Space";

pub fn parse_binding(binding: &str) -> Result<HotKey, String> {
    let trimmed = binding.trim();
    if trimmed.is_empty() {
        return Err("hotkey binding is empty".to_string());
    }
    trimmed.parse::<HotKey>().map_err(|err| err.to_string())
}

/// Normalize user input for display/storage: trim and collapse spaces around `+`.
pub fn canonical_binding(binding: &str) -> String {
    binding
        .split('+')
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("+")
}

pub struct HotkeyRegistration {
    manager: GlobalHotKeyManager,
    hotkey: HotKey,
    binding: String,
}

impl HotkeyRegistration {
    pub fn register(binding: &str) -> Result<Self, String> {
        let hotkey = parse_binding(binding)?;
        let canonical = canonical_binding(binding);
        let manager = GlobalHotKeyManager::new().map_err(|err| format!("{err}"))?;
        manager
            .register(hotkey)
            .map_err(|err| format!("register {canonical}: {err}"))?;
        Ok(Self {
            manager,
            hotkey,
            binding: canonical,
        })
    }

    pub fn hotkey_id(&self) -> u32 {
        self.hotkey.id
    }

    pub fn binding(&self) -> &str {
        &self.binding
    }

    /// Replace the active binding. On failure the previous binding is restored
    /// and the raw backend error is returned.
    pub fn rebind(&mut self, binding: &str) -> Result<String, String> {
        let next = parse_binding(binding)?;
        let canonical = canonical_binding(binding);
        if next.id == self.hotkey.id {
            self.binding = canonical.clone();
            return Ok(canonical);
        }
        let previous = self.hotkey;
        let _ = self.manager.unregister(previous);
        if let Err(err) = self.manager.register(next) {
            let _ = self.manager.register(previous);
            return Err(format!("register {canonical}: {err}"));
        }
        self.hotkey = next;
        self.binding = canonical.clone();
        Ok(canonical)
    }
}

impl Drop for HotkeyRegistration {
    fn drop(&mut self) {
        let _ = self.manager.unregister(self.hotkey);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_canonicalizes_bindings() {
        assert_eq!(canonical_binding(" Ctrl + Alt + Space "), "Ctrl+Alt+Space");
        let parsed = parse_binding("Ctrl+Alt+Space").unwrap();
        assert_eq!(parsed.id, parse_binding("control+alt+space").unwrap().id);
        assert!(parse_binding("").is_err());
        assert!(parse_binding("Ctrl+BogusKey").is_err());
    }
}
