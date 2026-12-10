use crate::json::{Value, parse, obj};
use crate::util::home_dir;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    pub max_cache_bytes: u64,
    pub cache_days: u32,
    pub app_retain: usize,
    pub github_urls: Vec<String>,
    pub check_interval_minutes: u64,
    pub auto_update: bool,
    pub unsafe_code_policy: String,
    pub notify_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_cache_bytes: 10 * 1024 * 1024 * 1024,
            cache_days: 14,
            app_retain: 2,
            github_urls: Vec::new(),
            check_interval_minutes: 60,
            auto_update: true,
            unsafe_code_policy: "quarantine".to_string(),
            notify_enabled: true,
        }
    }
}

pub fn config_dir() -> PathBuf {
    home_dir().join(".rsut")
}

pub fn state_file() -> PathBuf {
    config_dir().join("state.json")
}

pub fn state_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

pub fn load() -> Settings {
    let file = state_file();
    if let Ok(text) = fs::read_to_string(&file) {
        if let Some(value) = parse(&text) {
            return from_value(&value);
        }
    }
    Settings::default()
}

pub fn save(settings: &Settings) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(state_file(), to_value(settings));
}

fn from_value(value: &Value) -> Settings {
    let mut settings = Settings::default();
    if let Some(max) = value.get("max_cache_bytes").and_then(number_or_str) {
        if max.trim().chars().all(|c| c.is_ascii_digit()) {
            if let Ok(parsed) = max.trim().parse() {
                settings.max_cache_bytes = parsed;
            }
        } else if let Some(parsed) = crate::util::parse_size(&max) {
            settings.max_cache_bytes = parsed;
        }
    }
    if let Some(days) = value.get("cache_days").and_then(number_or_str) {
        if let Ok(parsed) = days.trim().parse() {
            settings.cache_days = parsed;
        }
    }
    if let Some(retain) = value.get("app_retain").and_then(number_or_str) {
        if let Ok(parsed) = retain.trim().parse() {
            settings.app_retain = parsed;
        }
    }
    if let Some(items) = value.get("github_urls").and_then(|v| v.as_array()) {
        settings.github_urls = items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
    }
    if let Some(mins) = value.get("check_interval_minutes").and_then(number_or_str) {
        if let Ok(parsed) = mins.trim().parse() {
            settings.check_interval_minutes = parsed;
        }
    }
    if let Some(flag) = value.get("auto_update").and_then(|v| v.as_bool()) {
        settings.auto_update = flag;
    }
    if let Some(policy) = value.get("unsafe_code_policy").and_then(|v| v.as_str()) {
        settings.unsafe_code_policy = policy.to_string();
    }
    if let Some(flag) = value.get("notify_enabled").and_then(|v| v.as_bool()) {
        settings.notify_enabled = flag;
    }
    settings
}

/// Accept either a JSON number or a string such as "10G" / "14".
fn number_or_str(value: &Value) -> Option<String> {
    match value {
        Value::Number(n) => Some(format!("{}", *n as u64)),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn to_value(settings: &Settings) -> String {
    let max = format!("{}", settings.max_cache_bytes);
    let value = obj(vec![
        ("max_cache_bytes", Value::String(max)),
        ("cache_days", Value::Number(settings.cache_days as f64)),
        ("app_retain", Value::Number(settings.app_retain as f64)),
        ("github_urls", Value::Array(settings.github_urls.iter().map(|s| Value::String(s.clone())).collect())),
        ("check_interval_minutes", Value::Number(settings.check_interval_minutes as f64)),
        ("auto_update", Value::Bool(settings.auto_update)),
        ("unsafe_code_policy", Value::String(settings.unsafe_code_policy.clone())),
        ("notify_enabled", Value::Bool(settings.notify_enabled)),
    ]);
    crate::json::to_pretty(&value)
}
