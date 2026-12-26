//! Настройки в JSON-файле рядом с остальными данными приложений пользователя.

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::theme::{Accent, Mode};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub ping_hosts: Vec<String>,
    pub ping_interval_ms: u64,
    pub ip_interval_s: u64,
    pub language: String,
    pub notify_ip: bool,
    pub notify_network: bool,
    pub disabled_providers: Vec<String>,
    /// macOS: показывать флаг рядом с иконкой в строке меню.
    pub menubar_text: bool,
    /// Показывать под адресом ответ каждой гео-базы, а не только итог.
    pub show_bases: bool,
    /// Тема: тёмная, светлая или как в системе.
    pub theme: Mode,
    /// Цвет акцента.
    pub accent: Accent,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ping_hosts: vec!["1.1.1.1".into(), "8.8.8.8".into(), "77.88.8.8".into()],
            ping_interval_ms: 1000,
            ip_interval_s: 60,
            language: "auto".into(),
            notify_ip: false,
            notify_network: false,
            disabled_providers: Vec::new(),
            menubar_text: true,
            show_bases: false,
            theme: Mode::default(),
            accent: Accent::default(),
        }
    }
}

pub fn path() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")?.join("NetPulse")
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support/NetPulse")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))?.join("netpulse")
    };
    Some(dir.join("config.json"))
}

impl Config {
    pub fn from_json(text: &str) -> Self {
        let d = Config::default();
        let Ok(v) = serde_json::from_str::<Value>(text) else { return d };
        let num = |k: &str, def: u64| v.get(k).and_then(Value::as_u64).unwrap_or(def);
        let flag = |k: &str, def: bool| v.get(k).and_then(Value::as_bool).unwrap_or(def);
        Config {
            ping_hosts: v
                .get("ping_hosts")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|h| h.as_str().map(str::to_string)).collect())
                .unwrap_or(d.ping_hosts),
            ping_interval_ms: num("ping_interval_ms", d.ping_interval_ms).clamp(200, 60_000),
            ip_interval_s: num("ip_interval_s", d.ip_interval_s).clamp(10, 3600),
            language: match v.get("language").and_then(Value::as_str) {
                Some(lang @ ("ru" | "en")) => lang.to_owned(),
                _ => d.language,
            },
            notify_ip: flag("notify_ip", false),
            notify_network: flag("notify_network", false),
            disabled_providers: v.get("disabled_providers").and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default(),
            menubar_text: flag("menubar_text", d.menubar_text),
            show_bases: flag("show_bases", d.show_bases),
            // Незнакомое имя (файл от более новой версии, опечатка) — оформление по умолчанию.
            theme: v.get("theme").and_then(Value::as_str).and_then(Mode::from_id).unwrap_or(d.theme),
            accent: v.get("accent").and_then(Value::as_str).and_then(Accent::from_id).unwrap_or(d.accent),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&json!({
            "ping_hosts": self.ping_hosts,
            "ping_interval_ms": self.ping_interval_ms,
            "ip_interval_s": self.ip_interval_s,
            "language": self.language,
            "notify_ip": self.notify_ip,
            "notify_network": self.notify_network,
            "disabled_providers": self.disabled_providers,
            "menubar_text": self.menubar_text,
            "show_bases": self.show_bases,
            "theme": self.theme.id(),
            "accent": self.accent.id(),
        }))
        .unwrap_or_default()
    }

    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| Self::from_json(&t))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, self.to_json());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_garbage() {
        let mut c = Config::default();
        c.ping_hosts.push("example.org".into());
        c.ping_interval_ms = 2500;
        c.menubar_text = false;
        c.show_bases = true;
        c.language = "en".into();
        c.disabled_providers = vec!["DB-IP".into(), "GeoJS".into()];
        c.notify_ip = true;
        c.notify_network = true;
        c.theme = Mode::Light;
        c.accent = Accent::Violet;
        assert_eq!(Config::from_json(&c.to_json()), c);
        assert_eq!(Config::from_json("not json"), Config::default());
        assert_eq!(Config::from_json(r#"{"ping_interval_ms": 1}"#).ping_interval_ms, 200);
    }

    #[test]
    fn appearance_survives_old_and_odd_files() {
        // Файл настроек от версии с большим окном и спидтестом: лишние поля пропускаются, остальное читается.
        let old = Config::from_json(r#"{"ping_interval_ms": 2000, "close_to_tray": false, "speed_server": 3, "custom_url": "https://example.org/f.bin", "ping_hosts": ["ya.ru"]}"#);
        assert_eq!((old.theme, old.accent, old.ping_interval_ms), (Mode::Dark, Accent::Green, 2000));
        assert_eq!(old.language, "auto");
        assert!(!old.notify_ip && !old.notify_network && old.disabled_providers.is_empty());
        assert_eq!(Config::from_json(r#"{"language":"xx","notify_ip":1}"#), Config::default());
        assert_eq!((old.ping_hosts, old.show_bases), (vec!["ya.ru".to_string()], false));
        let picked = Config::from_json(r#"{"theme": "system", "accent": "pink"}"#);
        assert_eq!((picked.theme, picked.accent), (Mode::System, Accent::Pink));
        let odd = Config::from_json(r#"{"theme": "sepia", "accent": 7}"#);
        assert_eq!((odd.theme, odd.accent), (Mode::Dark, Accent::Green));
    }
}