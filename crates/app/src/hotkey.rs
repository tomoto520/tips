//! Global hotkey registration via `global-hotkey` 0.11.
//!
//! Linux support in 0.11 is X11-only; Wayland sessions will return the raw
//! backend error, which the M0 report preserves verbatim.

use global_hotkey::GlobalHotKeyManager;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};

pub const DEFAULT_BINDING: &str = "Ctrl+Alt+Space";

pub struct HotkeyRegistration {
    manager: GlobalHotKeyManager,
    hotkey: HotKey,
}

impl HotkeyRegistration {
    pub fn register_default() -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|err| format!("{err}"))?;
        let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
        manager
            .register(hotkey)
            .map_err(|err| format!("register {DEFAULT_BINDING}: {err}"))?;
        Ok(Self { manager, hotkey })
    }

    pub fn hotkey_id(&self) -> u32 {
        self.hotkey.id
    }
}

impl Drop for HotkeyRegistration {
    fn drop(&mut self) {
        let _ = self.manager.unregister(self.hotkey);
    }
}
