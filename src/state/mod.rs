//! Pure-Rust persistent config state and live STB system telemetry reader.

#![allow(dead_code)]

pub mod apps;
pub mod button_mapper;
pub mod calendar_notes;
pub mod i18n;
pub mod profiles;
pub mod scenes;

use button_mapper::ButtonMapping;
use calendar_notes::{CalEvent, NoteItem};
use profiles::ProfileRecord;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = "ferrodeck_v3.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistentConfig {
    pub setup_done: bool,
    pub liquid_glass_blur: bool,
    pub low_ram_900mb_mode: bool,
    pub show_fps_hud: bool,
    pub adaptive_remote_hints: bool,
    pub spring_stiffness: f32,
    pub clock_style: String, // "dot-matrix" | "minimal" | "compact"
    pub clock_24h: bool,
    pub language: String,
    pub nav_sounds: bool,
    pub caffeine_on: bool,
    pub adguard_dns: bool,
    pub ask_profile_on_wake: bool,
    pub weather_fahrenheit: bool,
    pub weather_city: String,
    pub weather_lat: f64,
    pub weather_lon: f64,
    pub weather_country: String,
    pub weather_manual: bool,
    pub prayer_method: u32,
    pub football_league: String,
    pub news_country: String,
    pub ical_url: String,
    pub active_profile_id: String,
    pub profiles: Vec<ProfileRecord>,
    pub dock_order: Vec<String>,
    pub pinned_keys: HashSet<String>,
    pub hidden_keys: HashSet<String>,
    pub renamed_apps: HashMap<String, String>,
    pub app_categories: HashMap<String, String>,
    pub recent_pkgs: Vec<String>,
    pub renamed_inputs: HashMap<String, String>,
    pub hidden_inputs: HashSet<String>,
    pub input_cec_enabled: HashMap<String, bool>,
    pub widget_order: Vec<String>,
    pub disabled_widgets: HashSet<String>,
    pub button_mappings: Vec<ButtonMapping>,
    pub bm_home_fix: bool,
    pub bm_vol_fix_mode: u8,
    pub disabled_debloat_pkgs: Vec<String>,
    pub search_recent: Vec<String>,
    pub notes: Vec<NoteItem>,
    pub local_events: Vec<CalEvent>,
    pub stremio_auth_key: String,
    pub nuvio_access_token: String,
}

impl Default for PersistentConfig {
    fn default() -> Self {
        Self {
            setup_done: false,
            liquid_glass_blur: true,
            low_ram_900mb_mode: true, // Safe default for 900 MB RAM MediaTek/Jio STBs
            show_fps_hud: false,
            adaptive_remote_hints: true,
            spring_stiffness: 280.0,
            clock_style: "dot-matrix".into(),
            clock_24h: true,
            language: "en".into(),
            nav_sounds: false, // P3: off by default, zero startup audio probing
            caffeine_on: false,
            adguard_dns: false,
            ask_profile_on_wake: false,
            weather_fahrenheit: false,
            weather_city: String::new(),
            weather_lat: 0.0,
            weather_lon: 0.0,
            weather_country: String::new(),
            weather_manual: false,
            prayer_method: 2,
            football_league: "all".into(),
            news_country: "IN".into(),
            ical_url: String::new(),
            active_profile_id: "admin".into(),
            profiles: profiles::default_profiles(),
            dock_order: Vec::new(),
            pinned_keys: HashSet::new(),
            hidden_keys: HashSet::new(),
            renamed_apps: HashMap::new(),
            app_categories: HashMap::new(),
            recent_pkgs: Vec::new(),
            renamed_inputs: HashMap::new(),
            hidden_inputs: HashSet::new(),
            input_cec_enabled: HashMap::new(),
            widget_order: vec![
                "weather".into(),
                "prayer".into(),
                "football".into(),
                "cricket".into(),
                "cleanup".into(),
                "calendar".into(),
                "notes".into(),
                "news".into(),
                "releases".into(),
                "top_media".into(),
                "cinemas".into(),
            ],
            disabled_widgets: HashSet::new(),
            button_mappings: Vec::new(),
            bm_home_fix: false,
            bm_vol_fix_mode: 1,
            disabled_debloat_pkgs: Vec::new(),
            search_recent: Vec::new(),
            notes: Vec::new(),
            local_events: Vec::new(),
            stremio_auth_key: String::new(),
            nuvio_access_token: String::new(),
        }
    }
}

impl PersistentConfig {
    pub fn load(dir: &Path) -> Self {
        let path: PathBuf = dir.join(CONFIG_FILE);
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                if cfg.profiles.is_empty() {
                    cfg.profiles = profiles::default_profiles();
                }
                return cfg;
            }
        }
        Self::default()
    }

    /// Atomic save (write tmp + rename) so sudden TV power loss never corrupts config.
    pub fn save(&self, dir: &Path) {
        let _ = fs::create_dir_all(dir);
        let tmp = dir.join(format!("{CONFIG_FILE}.tmp"));
        let dst = dir.join(CONFIG_FILE);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &dst);
            }
        }
    }
}

/// Live system health metrics read cleanly from `/proc` & `/sys` (no root/Binder needed).
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemTelemetry {
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub ram_pct: i32,
    pub cpu_pct: i32,
    pub temp_c: i32,
    pub rss_mb: u64,
}

pub fn read_system_telemetry() -> SystemTelemetry {
    let mut t = SystemTelemetry::default();
    if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
        let mut total_kb = 0u64;
        let mut avail_kb = 0u64;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = parse_first_u64(rest);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = parse_first_u64(rest);
            }
        }
        if total_kb > 0 {
            let used_kb = total_kb.saturating_sub(avail_kb);
            t.ram_total_mb = total_kb / 1024;
            t.ram_used_mb = used_kb / 1024;
            t.ram_pct = ((used_kb * 100) / total_kb) as i32;
        }
    }
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                t.rss_mb = parse_first_u64(rest) / 1024;
                break;
            }
        }
    }
    for zone in [
        "/sys/class/thermal/thermal_zone0/temp",
        "/sys/class/thermal/thermal_zone1/temp",
    ] {
        if let Ok(raw) = fs::read_to_string(zone) {
            let v: i64 = raw.trim().parse().unwrap_or(0);
            if v > 0 {
                t.temp_c = if v > 1000 { (v / 1000) as i32 } else { v as i32 };
                break;
            }
        }
    }
    t
}

fn parse_first_u64(s: &str) -> u64 {
    s.split_whitespace()
        .next()
        .and_then(|tok| tok.parse::<u64>().ok())
        .unwrap_or(0)
}
