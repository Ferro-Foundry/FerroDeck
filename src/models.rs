use serde::Deserialize;
use slint::Image;
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct StateSyncPayload {
    pub setup_done: bool,
    pub look_mode: String,
    pub active_scene: String,
    pub clock_style: String,
    pub clock_align: String,
    pub clock_24h: bool,
    pub time_text: String,
    pub date_text: String,
    pub dock_scale_pct: i32,
    pub dock_rows: i32,
    pub dashboard_enabled: bool,
    pub nav_sounds: bool,
    pub caffeine_on: bool,
    pub accessibility_on: bool,
    pub home_fix_on: bool,
    pub vol_fix_on: bool,
    pub adb_status: String,
    pub adb_paired: bool,
    pub debloat_status: String,
    pub adguard_dns: bool,
    pub language: String,
    pub rtl: bool,
    pub version: String,
    pub wifi_status: String,
    pub has_ethernet: bool,
    pub profile_name: String,
    pub profile_emoji: String,
    pub ask_on_wake: bool,
    pub weather_temp: String,
    pub weather_city: String,
    pub weather_desc: String,
    pub continue_watching: Vec<CwJson>,
    pub widgets_cfg: Vec<WidgetCfgJson>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct CwJson {
    pub key: String,
    pub title: String,
    pub sub: String,
    pub badge: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct WidgetCfgJson {
    pub id: String,
    pub title: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AppEntryJson {
    pub key: String,
    pub pkg: String,
    pub label: String,
    pub hidden: bool,
    pub other: bool,
    pub row: i32,
    pub special: bool,
    pub plumbing: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct CcStateJson {
    pub wifi_enabled: bool,
    pub wifi_status: String,
    pub wifi_bars: i32,
    pub has_ethernet: bool,
    pub bt_enabled: bool,
    pub bt_status: String,
    pub bt_discovering: bool,
    pub memory_text: String,
    pub memory_pct: i32,
    pub dnd_on: bool,
    pub volume_val: i32,
    pub volume_max: i32,
    pub volume_muted: bool,
    pub audio_output: String,
    pub sleep_mins: i32,
    pub sleep_text: String,
    pub caffeine_on: bool,
    pub transparent_style: bool,
    pub notice: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct WifiNetJson {
    pub ssid: String,
    pub security: String,
    pub connected: bool,
    pub saved: bool,
    pub secured: bool,
    pub bars: i32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct BtDevJson {
    pub address: String,
    pub name: String,
    pub status: String,
    pub kind: String,
    pub paired: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct WidgetJson {
    pub id: String,
    pub header: String,
    pub badge: String,
    pub title: String,
    pub line1: String,
    pub line2: String,
    pub accent: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DetailPayload {
    pub id: String,
    pub title: String,
    pub rows: Vec<DetailRowJson>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DetailRowJson {
    pub title: String,
    pub sub: String,
    pub tag: String,
    pub action: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SearchPayload {
    pub query: String,
    pub recent: Vec<String>,
    pub apps: Vec<SearchAppJson>,
    pub titles: Vec<SearchTitleJson>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SearchAppJson {
    pub key: String,
    pub pkg: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SearchTitleJson {
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub year: String,
    pub overview: String,
    pub rating: String,
    pub offers: Vec<SearchOfferJson>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SearchOfferJson {
    pub service: String,
    pub pkg: String,
    pub get_pkg: String,
    pub deeplink: String,
    pub web: String,
    pub label: String,
    pub installed: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct WeatherPayload {
    pub unit: String,
    pub place: String,
    pub temp: String,
    pub desc: String,
    pub high_low: String,
    pub hours: Vec<WeatherHourJson>,
    pub days: Vec<WeatherDayJson>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct WeatherHourJson {
    pub time: String,
    pub temp: String,
    pub desc: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct WeatherDayJson {
    pub day: String,
    pub min: String,
    pub max: String,
    pub desc: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct InputJson {
    pub key: String,
    pub id: String,
    pub label: String,
    pub type_label: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub connected: bool,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RecentJson {
    pub pkg: String,
    pub label: String,
    pub key: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ProfileJson {
    pub id: String,
    pub name: String,
    pub emoji: String,
    pub color: String,
    pub active: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct UpdateResultJson {
    pub success: bool,
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub changelog: String,
    pub error: String,
}

pub struct RuntimeState {
    pub sync: StateSyncPayload,
    pub apps: Vec<AppEntryJson>,
    pub icons: HashMap<String, Image>,
    pub wifi_nets: Vec<WifiNetJson>,
    pub bt_devices: Vec<BtDevJson>,
    pub widgets: Vec<WidgetJson>,
    pub detail: DetailPayload,
    pub search: SearchPayload,
    pub weather: WeatherPayload,
    pub inputs: Vec<InputJson>,
    pub recents: Vec<RecentJson>,
    pub profiles: Vec<ProfileJson>,
    pub update_status: String,
    pub synced_once: bool,
    pub ok_down_ms: Option<std::time::Instant>,
    pub back_down_ms: Option<std::time::Instant>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            sync: StateSyncPayload {
                setup_done: true,
                look_mode: "scenes".into(),
                active_scene: "night".into(),
                clock_style: "duo".into(),
                clock_align: "dynamic".into(),
                dock_scale_pct: 100,
                dock_rows: 1,
                dashboard_enabled: true,
                version: String::new(),
                ..Default::default()
            },
            apps: Vec::new(),
            icons: HashMap::new(),
            wifi_nets: Vec::new(),
            bt_devices: Vec::new(),
            widgets: Vec::new(),
            detail: DetailPayload::default(),
            search: SearchPayload::default(),
            weather: WeatherPayload::default(),
            inputs: Vec::new(),
            recents: Vec::new(),
            profiles: Vec::new(),
            update_status: "Press OK to check GitHub Releases".into(),
            synced_once: false,
            ok_down_ms: None,
            back_down_ms: None,
        }
    }
}

pub fn parse_hex_color(hex: &str, default_rgb: u32) -> slint::Color {
    let s = hex.trim().trim_start_matches('#');
    let rgb = u32::from_str_radix(s, 16).unwrap_or(default_rgb);
    slint::Color::from_rgb_u8(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}
