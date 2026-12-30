//! Core data models and runtime state for FerroDeck v3.0.

#![allow(dead_code)]

use crate::anim::AnimEngine;
use crate::input::InputMode;
use crate::net::dashboard::DashboardSnapshot;
use crate::net::weather::WeatherCache;
use crate::signage::SignageServer;
use crate::state::apps::{AppFilter, HomeCat};
use crate::state::button_mapper::ButtonMapperState;
use crate::state::calendar_notes::CalEvent;
use crate::state::PersistentConfig;
use crate::tex_cache::TextureCache;
use serde::{Deserialize, Serialize};
use slint::Image;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NavTab {
    #[default]
    Home = 0,
    Apps = 1,
    Inputs = 2,
    Widgets = 3,
    Settings = 4,
}

impl NavTab {
    pub fn as_str(self) -> &'static str {
        match self {
            NavTab::Home => "home",
            NavTab::Apps => "apps",
            NavTab::Inputs => "inputs",
            NavTab::Widgets => "widgets",
            NavTab::Settings => "settings",
        }
    }

    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => NavTab::Apps,
            2 => NavTab::Inputs,
            3 => NavTab::Widgets,
            4 => NavTab::Settings,
            _ => NavTab::Home,
        }
    }
}

/// Active overlay modal drawn over the shell. While `!= Modal::None`, `launch_app()` is hard-blocked
/// and D-pad/pointer events are trapped exclusively inside the modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Modal {
    #[default]
    None,
    ControlCenter,
    Search,
    Profiles,
    AppMenu,
    Detail,
    Recents,
    Weather,
}

impl Modal {
    pub fn as_str(self) -> &'static str {
        match self {
            Modal::None => "none",
            Modal::ControlCenter => "control_center",
            Modal::Search => "search",
            Modal::Profiles => "profiles",
            Modal::AppMenu => "app_menu",
            Modal::Detail => "detail",
            Modal::Recents => "recents",
            Modal::Weather => "weather",
        }
    }
}

/// Unified focus region on the active tab so D-pad glides cleanly with zero traps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FocusZone {
    TopNav,   // 0..=4 nav tabs, 5=Search, 6=Voice Mic, 7=Profile (same horizontal row!)
    HeroCta,  // 0=Primary pill, 1=Secondary pill (max 2 rounded pills)
    SubTabs,  // Home category tabs (0..=3) or Apps filter pills (0..=4)
    #[default]
    Content,  // Home dock rail, Apps 5x3 grid, Inputs cards, Widgets bento, Settings panes
    Actions,  // Inputs action pills (Switch Input / Rename & CEC)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StateSyncPayload {
    pub setup_done: bool,
    pub time_text: String,
    pub date_text: String,
    pub resolution_label: String, // e.g. "4K" / "1080P" / "720P"
    pub wifi_status: String,
    pub wifi_connected: bool,
    pub has_ethernet: bool,
    pub battery_text: String,
    pub version: String,
    pub files_dir: String,
    pub package_name: String,
    pub accessibility_on: bool,
    pub caffeine_on: bool,
    pub local_hour: u32,
    pub local_min: u32,
    pub volume_val: i32,
    pub volume_max: i32,
    pub volume_muted: bool,
    pub audio_output: String,
    pub bt_enabled: bool,
    pub bt_status: String,
    pub wifi_enabled: bool,
    pub wifi_bars: i32,
    pub sleep_text: String,
    pub now_playing_title: String,
    pub now_playing_sub: String,
    pub now_playing_pkg: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CwJson {
    pub key: String,
    pub title: String,
    pub sub: String,
    pub badge: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppEntryJson {
    pub key: String,
    pub pkg: String,
    pub label: String,
    pub hidden: bool,
    pub pinned: bool,
    pub category: String, // "streaming" | "gaming" | "utilities"
    pub special: bool,
    pub plumbing: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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
    pub sleep_text: String,
    pub caffeine_on: bool,
    pub notice: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WifiNetJson {
    pub ssid: String,
    pub security: String,
    pub connected: bool,
    pub saved: bool,
    pub secured: bool,
    pub bars: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BtDevJson {
    pub address: String,
    pub name: String,
    pub status: String,
    pub kind: String,
    pub paired: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailPayload {
    pub id: String,
    pub title: String,
    pub rows: Vec<DetailRowJson>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailRowJson {
    pub title: String,
    pub sub: String,
    pub tag: String,
    pub action: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchPayload {
    pub query: String,
    pub recent: Vec<String>,
    pub apps: Vec<SearchAppJson>,
    pub titles: Vec<SearchTitleJson>,
    pub quick_title: String,
    pub quick_meta: String,
    pub quick_body: String,
    pub quick_action_label: String,
    pub quick_pkg: String,
    pub quick_link: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchAppJson {
    pub key: String,
    pub pkg: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherHourJson {
    pub time: String,
    pub temp: String,
    pub desc: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherDayJson {
    pub day: String,
    pub min: String,
    pub max: String,
    pub desc: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct InputJson {
    pub key: String,
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub connected: bool,
    pub hidden: bool,
    pub signal_spec: String,
    pub cec_enabled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentJson {
    pub pkg: String,
    pub label: String,
    pub key: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateResultJson {
    pub success: bool,
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub changelog: String,
    pub download_url: String,
    pub error: String,
}

pub struct RuntimeState {
    pub files_dir: PathBuf,
    pub cfg: PersistentConfig,
    pub sys: StateSyncPayload,
    pub show_onboarding: bool,
    pub setup_step: i32,
    pub active_tab: NavTab,
    pub active_modal: Modal,
    pub prev_focus_zone: FocusZone,
    pub prev_focus_idx: i32,
    pub focus_zone: FocusZone,
    pub focus_idx: i32,
    pub top_nav_idx: i32,
    pub hero_cta_idx: i32,
    pub home_cat: HomeCat,
    pub app_filter: AppFilter,
    pub modal_focus_idx: i32,
    pub cc_focus_idx: i32,
    pub cc_show_wifi_panel: bool,
    pub cc_show_bt_panel: bool,
    pub settings_cat_idx: i32,
    pub settings_in_rows: bool,
    pub settings_row_idx: i32,
    pub input_mode: InputMode,
    pub anim: AnimEngine,
    pub tex_cache: TextureCache,
    pub button_mapper: ButtonMapperState,
    pub signage: Option<SignageServer>,
    pub apps: Vec<AppEntryJson>,
    pub icon_images: HashMap<String, Image>,
    pub wifi_nets: Vec<WifiNetJson>,
    pub bt_devices: Vec<BtDevJson>,
    pub cc_notice: String,
    pub cc_dnd_on: bool,
    pub cc_bt_discovering: bool,
    pub dash_snap: DashboardSnapshot,
    pub widgets: Vec<WidgetJson>,
    pub detail: DetailPayload,
    pub search: SearchPayload,
    pub weather_cache: Option<WeatherCache>,
    pub weather_payload: WeatherPayload,
    pub cw_items: Vec<CwJson>,
    pub inputs: Vec<InputJson>,
    pub recents: Vec<RecentJson>,
    pub ical_events: Vec<CalEvent>,
    pub update_status: String,
    pub latest_update_url: String,
    pub latest_update_ver: String,
    pub adb_status_label: String,
    pub adb_connected: bool,
    pub pending_hero_key: String,
    pub active_hero_title: String,
    pub active_hero_badge: String,
    pub active_hero_meta: String,
    pub active_hero_desc: String,
    pub active_hero_is_media: bool,
    pub menu_app_key: String,
    pub menu_app_label: String,
    pub menu_app_pkg: String,
    pub menu_app_pinned: bool,
    pub menu_app_hidden: bool,
    pub fps: i32,
    pub fps_frames: u32,
    pub fps_window_start: Instant,
    pub last_tick: Instant,
    pub ok_down_at: Option<Instant>,
    pub back_down_at: Option<Instant>,
    pub synced_once: bool,
}

impl Default for RuntimeState {
    fn default() -> Self {
        let cfg = PersistentConfig::default();
        let now = Instant::now();
        Self {
            files_dir: PathBuf::from("."),
            show_onboarding: true,
            setup_step: 0,
            active_tab: NavTab::Home,
            active_modal: Modal::None,
            prev_focus_zone: FocusZone::Content,
            prev_focus_idx: 0,
            focus_zone: FocusZone::Content,
            focus_idx: 0,
            top_nav_idx: 0,
            hero_cta_idx: 0,
            home_cat: HomeCat::Recent,
            app_filter: AppFilter::All,
            modal_focus_idx: 0,
            cc_focus_idx: 0,
            cc_show_wifi_panel: false,
            cc_show_bt_panel: false,
            settings_cat_idx: 0,
            settings_in_rows: false,
            settings_row_idx: 0,
            input_mode: InputMode::Remote,
            anim: AnimEngine::new(cfg.spring_stiffness),
            tex_cache: TextureCache::default(),
            button_mapper: ButtonMapperState::default(),
            signage: None,
            apps: Vec::new(),
            icon_images: HashMap::new(),
            wifi_nets: Vec::new(),
            bt_devices: Vec::new(),
            cc_notice: String::new(),
            cc_dnd_on: false,
            cc_bt_discovering: false,
            dash_snap: DashboardSnapshot::default(),
            widgets: Vec::new(),
            detail: DetailPayload::default(),
            search: SearchPayload::default(),
            weather_cache: None,
            weather_payload: WeatherPayload::default(),
            cw_items: Vec::new(),
            inputs: Vec::new(),
            recents: Vec::new(),
            ical_events: Vec::new(),
            update_status: "Check GitHub Releases".into(),
            latest_update_url: String::new(),
            latest_update_ver: String::new(),
            adb_status_label: "Not connected".into(),
            adb_connected: false,
            pending_hero_key: String::new(),
            active_hero_title: "FerroDeck".into(),
            active_hero_badge: "LAUNCHER READY".into(),
            active_hero_meta: "RUST + SLINT · 60 FPS".into(),
            active_hero_desc: "Select an app or media item below to launch instantly.".into(),
            active_hero_is_media: false,
            menu_app_key: String::new(),
            menu_app_label: String::new(),
            menu_app_pkg: String::new(),
            menu_app_pinned: false,
            menu_app_hidden: false,
            fps: 60,
            fps_frames: 0,
            fps_window_start: now,
            last_tick: now,
            ok_down_at: None,
            back_down_at: None,
            synced_once: false,
            cfg,
            sys: StateSyncPayload {
                version: env!("CARGO_PKG_VERSION").into(),
                resolution_label: "HD".into(),
                wifi_status: "Offline".into(),
                volume_max: 15,
                audio_output: "TV Speakers".into(),
                sleep_text: "Off".into(),
                ..Default::default()
            },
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
