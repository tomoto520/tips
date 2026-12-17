//! Minimal compile-time-safe i18n skeleton.
//!
//! Locale catalogs are embedded JSON files (`locales/*.json`) with flat,
//! dot-separated keys. Missing keys fall back to English and finally to the
//! key itself, and `{name}` placeholders are substituted at runtime.

use std::collections::BTreeMap;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Locale {
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

impl Locale {
    pub const ALL: [Locale; 2] = [Locale::ZhCn, Locale::En];

    pub fn code(self) -> &'static str {
        match self {
            Locale::ZhCn => "zh-CN",
            Locale::En => "en",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Locale::ZhCn => "简体中文",
            Locale::En => "English",
        }
    }

    pub fn fallback() -> Self {
        Locale::En
    }
}

impl Default for Locale {
    fn default() -> Self {
        Locale::ZhCn
    }
}

impl FromStr for Locale {
    type Err = String;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let normalized = input.trim().replace('_', "-").to_ascii_lowercase();
        match normalized.as_str() {
            "zh" | "zh-cn" | "zh-hans" | "zh-hans-cn" => Ok(Locale::ZhCn),
            "en" | "en-us" | "en-gb" => Ok(Locale::En),
            other => Err(format!(
                "unsupported locale `{other}` (expected one of: zh-CN, en)"
            )),
        }
    }
}

type Catalog = BTreeMap<String, String>;

#[derive(Clone)]
pub struct I18n {
    locale: Locale,
    catalogs: BTreeMap<Locale, Catalog>,
}

impl I18n {
    pub fn new(locale: Locale) -> Self {
        let mut catalogs = BTreeMap::new();
        catalogs.insert(Locale::En, parse_catalog(include_str!("../locales/en.json")));
        catalogs.insert(
            Locale::ZhCn,
            parse_catalog(include_str!("../locales/zh-CN.json")),
        );
        Self { locale, catalogs }
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
    }

    /// Look up `key` in the active locale, falling back to English and then to
    /// the key itself. Returns the raw template (placeholders not expanded).
    pub fn translate(&self, locale: Locale, key: &str) -> String {
        if let Some(value) = self
            .catalogs
            .get(&locale)
            .and_then(|catalog| catalog.get(key))
        {
            return value.clone();
        }
        if let Some(value) = self
            .catalogs
            .get(&Locale::fallback())
            .and_then(|catalog| catalog.get(key))
        {
            return value.clone();
        }
        key.to_string()
    }

    /// Translate in the active locale.
    pub fn t(&self, key: &str) -> String {
        self.translate(self.locale, key)
    }

    /// Translate in the active locale and replace `{name}` placeholders.
    pub fn tf(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut out = self.t(key);
        for (name, value) in args {
            out = out.replace(&format!("{{{name}}}"), value);
        }
        out
    }

    /// Number of keys in a locale catalog (useful for parity checks).
    pub fn catalog_len(&self, locale: Locale) -> usize {
        self.catalogs
            .get(&locale)
            .map(|catalog| catalog.len())
            .unwrap_or(0)
    }

    /// Keys present in the fallback catalog but missing from `locale`.
    pub fn missing_keys(&self, locale: Locale) -> Vec<String> {
        let fallback = self.catalogs.get(&Locale::fallback());
        let target = self.catalogs.get(&locale);
        let Some(fallback) = fallback else {
            return Vec::new();
        };
        let Some(target) = target else {
            return fallback.keys().cloned().collect();
        };
        fallback
            .keys()
            .filter(|key| !target.contains_key(*key))
            .cloned()
            .collect()
    }
}

fn parse_catalog(source: &str) -> Catalog {
    serde_json::from_str(source).expect("embedded locale catalog must be valid flat JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_aliases() {
        assert_eq!("zh-CN".parse::<Locale>().unwrap(), Locale::ZhCn);
        assert_eq!("zh_cn".parse::<Locale>().unwrap(), Locale::ZhCn);
        assert_eq!("zh".parse::<Locale>().unwrap(), Locale::ZhCn);
        assert_eq!("EN-us".parse::<Locale>().unwrap(), Locale::En);
        assert!("fr".parse::<Locale>().is_err());
    }

    #[test]
    fn translates_and_switches_locale_at_runtime() {
        let mut i18n = I18n::new(Locale::ZhCn);
        assert_eq!(i18n.t("app.title"), "Tips — M0 技术验证");
        assert_eq!(i18n.t("common.enabled"), "已启用");

        i18n.set_locale(Locale::En);
        assert_eq!(i18n.t("app.title"), "Tips — M0 Tech Spike");
        assert_eq!(i18n.t("common.enabled"), "enabled");
    }

    #[test]
    fn interpolates_placeholders() {
        let i18n = I18n::new(Locale::En);
        let text = i18n.tf(
            "status.db",
            &[("version", "2"), ("journal", "wal")],
        );
        assert_eq!(text, "SQLite: schema v2, journal wal");

        let zh = I18n::new(Locale::ZhCn).tf(
            "status.hotkey",
            &[("hotkey", "Ctrl+Alt+Space")],
        );
        assert_eq!(zh, "全局快捷键：Ctrl+Alt+Space");
    }

    #[test]
    fn falls_back_to_english_then_key() {
        let mut i18n = I18n::new(Locale::ZhCn);
        // Directly remove a key from the zh catalog to exercise fallback.
        i18n.catalogs
            .get_mut(&Locale::ZhCn)
            .unwrap()
            .remove("app.subtitle");
        assert_eq!(
            i18n.t("app.subtitle"),
            "Borderless · Always on top · Snap · Hotkey · Tray · SQLite · i18n"
        );
        assert_eq!(i18n.t("does.not.exist"), "does.not.exist");
    }

    #[test]
    fn catalogs_have_key_parity() {
        let i18n = I18n::new(Locale::En);
        assert!(i18n.missing_keys(Locale::En).is_empty());
        assert!(
            i18n.missing_keys(Locale::ZhCn).is_empty(),
            "zh-CN is missing keys: {:?}",
            i18n.missing_keys(Locale::ZhCn)
        );
        assert_eq!(
            i18n.catalog_len(Locale::ZhCn),
            i18n.catalog_len(Locale::En)
        );
    }
}
