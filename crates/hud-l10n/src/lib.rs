//! Shared lightweight localization backed by `locales/{zh-CN,en,ja}.json`.
use std::{
    collections::HashMap,
    fmt::Display,
    sync::{
        atomic::{AtomicU8, Ordering},
        OnceLock,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    ZhCn = 0,
    En = 1,
    Ja = 2,
}

impl Language {
    pub fn from_index(idx: u8) -> Self {
        match idx {
            1 => Self::En,
            2 => Self::Ja,
            _ => Self::ZhCn,
        }
    }

    pub fn from_tag(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase().replace('_', "-");
        if lower.is_empty() {
            return None;
        }
        if lower.starts_with("zh") {
            Some(Self::ZhCn)
        } else if lower.starts_with("ja") {
            Some(Self::Ja)
        } else if lower.starts_with("en") {
            Some(Self::En)
        } else {
            None
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
            Self::Ja => "ja",
        }
    }

    fn catalog(self) -> &'static HashMap<String, String> {
        static ZH: OnceLock<HashMap<String, String>> = OnceLock::new();
        static EN: OnceLock<HashMap<String, String>> = OnceLock::new();
        static JA: OnceLock<HashMap<String, String>> = OnceLock::new();
        match self {
            Self::ZhCn => ZH.get_or_init(|| {
                serde_json::from_str(include_str!("../../../locales/zh-CN.json"))
                    .expect("valid zh-CN catalog")
            }),
            Self::En => EN.get_or_init(|| {
                serde_json::from_str(include_str!("../../../locales/en.json"))
                    .expect("valid en catalog")
            }),
            Self::Ja => JA.get_or_init(|| {
                serde_json::from_str(include_str!("../../../locales/ja.json"))
                    .expect("valid ja catalog")
            }),
        }
    }
}

static SYSTEM_LANG: AtomicU8 = AtomicU8::new(Language::ZhCn as u8);
static CURRENT_LANG: AtomicU8 = AtomicU8::new(Language::ZhCn as u8);

pub fn set_system_language_tag(tag: &str) {
    let lang = Language::from_tag(tag).unwrap_or(Language::En);
    SYSTEM_LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn system_language() -> Language {
    Language::from_index(SYSTEM_LANG.load(Ordering::Relaxed))
}

pub fn set_language_setting(setting: &str) {
    let lang = if setting.eq_ignore_ascii_case("system") {
        system_language()
    } else {
        Language::from_tag(setting).unwrap_or_else(system_language)
    };
    CURRENT_LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Language {
    Language::from_index(CURRENT_LANG.load(Ordering::Relaxed))
}

pub fn tr_in(lang: Language, key: &str) -> String {
    lang.catalog()
        .get(key)
        .or_else(|| Language::En.catalog().get(key))
        .map(String::as_str)
        .unwrap_or(key)
        .to_owned()
}

pub fn tr(key: &str) -> String {
    tr_in(current(), key)
}

pub fn fill(template: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let Some(end_rel) = rest[start + 2..].find("}}") else {
            break;
        };
        let name = rest[start + 2..start + 2 + end_rel].trim();
        out.push_str(&rest[..start]);
        match values.iter().find(|(k, _)| *k == name) {
            Some((_, v)) => out.push_str(&v.to_string()),
            None => out.push_str(&rest[start..start + 4 + end_rel]),
        }
        rest = &rest[start + 4 + end_rel..];
    }
    out.push_str(rest);
    out
}

#[macro_export]
macro_rules! tr {
    ($key:expr) => {
        $crate::tr($key)
    };
    ($key:expr $(, $name:ident = $value:expr)+ $(,)?) => {
        $crate::fill(
            &$crate::tr($key),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tags_and_resolves_system_setting() {
        assert_eq!(Language::from_tag("zh-CN"), Some(Language::ZhCn));
        assert_eq!(Language::from_tag("zh_Hans"), Some(Language::ZhCn));
        assert_eq!(Language::from_tag("en-US"), Some(Language::En));
        assert_eq!(Language::from_tag("ja-JP"), Some(Language::Ja));
        assert_eq!(Language::from_tag("fr-FR"), None);

        set_system_language_tag("ja-JP");
        set_language_setting("system");
        assert_eq!(current(), Language::Ja);
        set_language_setting("en");
        assert_eq!(current(), Language::En);
        set_language_setting("zh-CN");
        assert_eq!(current(), Language::ZhCn);
    }

    #[test]
    fn translates_keys_and_fills_placeholders() {
        assert_eq!(tr_in(Language::En, "tray.quit"), "Quit Agent HUD");
        assert_eq!(tr_in(Language::ZhCn, "tray.quit"), "退出 Agent HUD");
        assert_eq!(tr_in(Language::Ja, "tray.quit"), "Agent HUD を終了");

        let rendered = fill(
            &tr_in(Language::En, "hotkey.approved"),
            &[("summary", &"cargo test")],
        );
        assert_eq!(rendered, "Hotkey approved: cargo test");
    }
}
