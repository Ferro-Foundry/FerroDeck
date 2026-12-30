//! Pure-Rust Settings menu builder & action dispatcher (9 Industrial Obsidian categories).

use crate::models::{NavTab, RuntimeState};
use crate::state::i18n::LANGUAGES;
use crate::{MainWindow, SettingRowItem, Store};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::rc::Rc;

pub const SETTINGS_CATS: &[&str] = &[
    "Display & Glass",
    "Home & Dock",
    "Widgets",
    "Button Mapper",
    "Network & ADB",
    "Debloater",
    "Voice Assistant",
    "Profiles",
    "Updates",
];

fn row(key: &str, title: &str, subtitle: &str, value: &str, kind: &str, toggled: bool) -> SettingRowItem {
    SettingRowItem {
        key: key.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        value: value.into(),
        kind: kind.into(),
        toggled,
    }
}

pub fn rebuild_settings_rows(ui: &MainWindow, st: &RuntimeState) {
    let store = ui.global::<Store>();
    let cat = st.settings_cat_idx.clamp(0, (SETTINGS_CATS.len() as i32) - 1);
    let c = &st.cfg;
    let mut rows = Vec::new();

    match cat {
        // 0: Display & Glass (matches mockup exactly!)
        0 => {
            rows.push(row(
                "toggle_glass_blur",
                "Liquid Glass Blur",
                "1/8th-res pre-blurred backdrop behind glass panels (zero per-frame shaders)",
                if c.liquid_glass_blur && !c.low_ram_900mb_mode { "ON" } else { "OFF" },
                "toggle",
                c.liquid_glass_blur && !c.low_ram_900mb_mode,
            ));
            rows.push(row(
                "toggle_low_ram",
                "Low-RAM 900MB Mode",
                "Optimize texture caches & bypass blur for MediaTek / Jio STBs",
                if c.low_ram_900mb_mode { "ON" } else { "OFF" },
                "toggle",
                c.low_ram_900mb_mode,
            ));
            rows.push(row(
                "toggle_fps_hud",
                "Show FPS HUD",
                "Display live frame rate & RSS telemetry badge",
                if c.show_fps_hud { "ON" } else { "OFF" },
                "toggle",
                c.show_fps_hud,
            ));
            rows.push(row(
                "toggle_adaptive_hints",
                "Adaptive Remote Hints",
                "Auto-swap bottom hint glyphs for Remote, Xbox, PlayStation & Mouse",
                if c.adaptive_remote_hints { "ON" } else { "OFF" },
                "toggle",
                c.adaptive_remote_hints,
            ));
            rows.push(row(
                "spring_speed",
                "Spring Animation Speed",
                "Tune D-pad & pill inertia stiffness (140 – 420 Hz)",
                &format!("{} Hz", c.spring_stiffness.round() as i32),
                "slider",
                false,
            ));
            rows.push(row(
                "clock_style",
                "Clock Style",
                "Top-bar & ambient clock appearance",
                &c.clock_style,
                "segmented",
                false,
            ));
            rows.push(row(
                "toggle_24h",
                "24-Hour Clock",
                "Use 24-hour time formatting across shell",
                if c.clock_24h { "24h" } else { "12h" },
                "toggle",
                c.clock_24h,
            ));
            rows.push(row(
                "cycle_lang",
                "Language & RTL",
                "20 languages including Arabic & Hebrew RTL",
                &c.language.to_uppercase(),
                "action",
                false,
            ));
        }
        // 1: Home & Dock
        1 => {
            rows.push(row("open_wizard", "Re-run Welcome Setup", "Launch SetupWizard onboarding flow", "Open", "action", false));
            rows.push(row("reset_dock", "Reset Dock Order", "Restore default app arrangement", "Reset", "action", false));
            rows.push(row(
                "toggle_nav_sounds",
                "Navigation Click Sounds",
                "Disabled at startup to avoid vendor HAL/extractor probing",
                if c.nav_sounds { "ON" } else { "OFF" },
                "toggle",
                c.nav_sounds,
            ));
            rows.push(row("open_signage", "Presentation Signage Server", "Pure-Rust HTTP server on port 8080", if st.signage.is_some() { "Running" } else { "Start" }, "action", st.signage.is_some()));
            for h in st.apps.iter().filter(|a| a.hidden) {
                rows.push(row(&format!("unhide:{}", h.key), &format!("Unhide {}", h.label), &h.pkg, "Restore", "action", false));
            }
        }
        // 2: Widgets
        2 => {
            rows.push(row("refresh_widgets", "Refresh All 11 Widgets", "Weather, Prayer, Sports, News, Media, Calendar", "Sync", "action", false));
            rows.push(row("wx_unit", "Temperature Unit", "Toggle Celsius / Fahrenheit", if c.weather_fahrenheit { "°F" } else { "°C" }, "toggle", c.weather_fahrenheit));
            rows.push(row("wx_city", "Set Weather City...", "Search worldwide via Open-Meteo Geocoding", if c.weather_city.is_empty() { "Auto" } else { &c.weather_city }, "action", false));
            for (wid, title) in crate::net::dashboard::ALL_WIDGET_IDS {
                let on = !c.disabled_widgets.contains(*wid);
                rows.push(row(&format!("wid_toggle:{wid}"), title, "Show or hide in Widgets bento grid", if on { "Shown" } else { "Hidden" }, "toggle", on));
            }
        }
        // 3: Button Mapper
        3 => {
            rows.push(row("open_acc", "Accessibility Service", "Required for system-wide key remapping & Home Fix", if st.sys.accessibility_on { "Active" } else { "Enable" }, "action", st.sys.accessibility_on));
            rows.push(row("bm_capture", "Capture Remote Button", "Press any key to assign 1x / 2x / 3x tap actions", if st.button_mapper.capturing { "Listening..." } else { "Capture" }, "action", false));
            rows.push(row("bm_home_fix", "Fix Home Button", "Intercept OEM launcher override on Home key", if c.bm_home_fix { "ON" } else { "OFF" }, "toggle", c.bm_home_fix));
            rows.push(row("bm_vol_fix", "Volume Hold Repeat Fix", "Mode 1 Standard / Mode 2 Projector / Mode 3 Fast", &format!("Mode {}", c.bm_vol_fix_mode), "action", false));
            rows.push(row("bm_reset", "Reset All Mappings", "Clear saved 1x/2x/3x remote rules", "Reset", "action", false));
        }
        // 4: Network & ADB
        4 => {
            rows.push(row("adb_probe", "Local ADB (127.0.0.1:5555)", "Pure-Rust loopback ADB with persistent RSA-2048 key", &st.adb_status_label, "action", st.adb_connected));
            rows.push(row("adb_perms", "Auto-Grant Launcher Permissions", "WRITE_SECURE_SETTINGS, UsageStats, Accessibility, NLS", "Grant", "action", false));
            rows.push(row("set_default_home", "Set FerroDeck as Default Home", "Via Local ADB or Android Home Picker", "Apply", "action", false));
            rows.push(row("open_cc_wifi", "Open Inline Wi-Fi Panel", "Requires Location ON for saved network list", &st.sys.wifi_status, "action", st.sys.wifi_connected));
            rows.push(row("open_sys_wifi", "System Wi-Fi Settings", "Fallback Android TV network settings", "Open", "action", false));
        }
        // 5: Debloater
        5 => {
            rows.push(row(
                "debloat_safe",
                "Run Safe TV Debloat",
                "Disable telemetry, ads & OEM manual packages via Local ADB",
                &crate::debloater::summary(c.disabled_debloat_pkgs.len()),
                "action",
                false,
            ));
            rows.push(row(
                "toggle_adguard",
                "AdGuard Private DNS",
                "dns.adguard-dns.com over DNS-over-TLS",
                if c.adguard_dns { "ON" } else { "OFF" },
                "toggle",
                c.adguard_dns,
            ));
            for (pkg, label) in crate::debloater::STOCK_LAUNCHERS {
                let dis = c.disabled_debloat_pkgs.iter().any(|d| d == pkg);
                rows.push(row(
                    &format!("launcher_toggle:{pkg}"),
                    label,
                    pkg,
                    if dis { "Disabled" } else { "Enabled" },
                    "toggle",
                    dis,
                ));
            }
        }
        // 6: Voice Assistant
        6 => {
            rows.push(row("voice_start", "Test Voice Assistant", "SpeechRecognizer + BT SCO + VoiceCapture fallback", "Listen", "action", false));
            rows.push(row("open_search", "Universal Search & Quick Answer", "DuckDuckGo, Wikipedia, Math, JustWatch & Cinemeta", "Open", "action", false));
            rows.push(row("tts_test", "Test Text-to-Speech", "Verify TV audio output via Android TTS shim", "Speak", "action", false));
        }
        // 7: Profiles
        7 => {
            rows.push(row("open_profiles", "Open Who's Watching?", "Switch, add, or PIN-lock household profiles", "Open", "action", false));
            rows.push(row("toggle_ask_wake", "Ask Profile on Wake", "Show profile picker when returning from sleep", if c.ask_profile_on_wake { "ON" } else { "OFF" }, "toggle", c.ask_profile_on_wake));
            for p in &c.profiles {
                rows.push(row(
                    &format!("profile_sw:{}", p.id),
                    &p.name,
                    if p.is_locked() { "PIN Protected" } else { "Unlocked" },
                    if c.active_profile_id == p.id { "Active" } else { "Switch" },
                    "action",
                    c.active_profile_id == p.id,
                ));
            }
        }
        // 8: Updates
        _ => {
            rows.push(row("check_upd", "Check GitHub Releases", "ferro-foundry/ferrodeck (pure-Rust ureq + rustls)", &st.update_status, "action", false));
            rows.push(row("install_upd", "Download & Install Latest APK", "Saves to cache & opens PackageInstaller", if st.latest_update_url.is_empty() { "Check First" } else { "Install" }, "action", false));
            rows.push(row("noop", "FerroDeck Version", "Rust + Slint Industrial Obsidian Build", &format!("v{}", env!("CARGO_PKG_VERSION")), "info", false));
            rows.push(row("noop", "Memory Budget", "720p RGB565 Heroes · 160px Icons · LRU Cache", "Low-RAM Ready", "info", false));
        }
    }

    store.set_settings_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    store.set_settings_cat_idx(cat);
    store.set_settings_in_rows(st.settings_in_rows);
    store.set_settings_row_idx(st.settings_row_idx);
}

pub fn execute_settings_row(key: &str, st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) -> bool {
    let mut dirty_cfg = false;
    match key {
        "noop" => {}
        "toggle_glass_blur" => {
            st.cfg.liquid_glass_blur = !st.cfg.liquid_glass_blur;
            dirty_cfg = true;
        }
        "toggle_low_ram" => {
            st.cfg.low_ram_900mb_mode = !st.cfg.low_ram_900mb_mode;
            if st.cfg.low_ram_900mb_mode {
                st.tex_cache.evict_for_low_ram();
            }
            dirty_cfg = true;
        }
        "toggle_fps_hud" => {
            st.cfg.show_fps_hud = !st.cfg.show_fps_hud;
            dirty_cfg = true;
        }
        "toggle_adaptive_hints" => {
            st.cfg.adaptive_remote_hints = !st.cfg.adaptive_remote_hints;
            dirty_cfg = true;
        }
        "spring_speed" => {
            let next = if st.cfg.spring_stiffness >= 400.0 {
                160.0
            } else {
                (st.cfg.spring_stiffness + 60.0).min(420.0)
            };
            st.cfg.spring_stiffness = next;
            st.anim.set_spring_speed(next);
            dirty_cfg = true;
        }
        "clock_style" => {
            st.cfg.clock_style = match st.cfg.clock_style.as_str() {
                "dot-matrix" => "minimal".into(),
                "minimal" => "compact".into(),
                _ => "dot-matrix".into(),
            };
            dirty_cfg = true;
        }
        "toggle_24h" => {
            st.cfg.clock_24h = !st.cfg.clock_24h;
            dirty_cfg = true;
        }
        "cycle_lang" => {
            let cur = LANGUAGES.iter().position(|(c, _, _, _)| *c == st.cfg.language).unwrap_or(0);
            let next = LANGUAGES[(cur + 1) % LANGUAGES.len()].0;
            st.cfg.language = next.into();
            st.cfg.clock_24h = crate::state::i18n::default_24h(next);
            dirty_cfg = true;
        }
        "open_wizard" => {
            st.show_onboarding = true;
            st.setup_step = 0;
            st.active_modal = crate::models::Modal::None;
            send_java("set_input_guard", "1", "0");
        }
        "reset_dock" => {
            st.cfg.dock_order.clear();
            dirty_cfg = true;
        }
        "toggle_nav_sounds" => {
            st.cfg.nav_sounds = !st.cfg.nav_sounds;
            send_java("set_nav_sounds", if st.cfg.nav_sounds { "1" } else { "0" }, "");
            dirty_cfg = true;
        }
        "open_signage" => {
            if st.signage.is_none() {
                let data_dir = st.files_dir.join("signage");
                let static_dir = st.files_dir.join("present");
                if let Ok(srv) = crate::signage::SignageServer::start(
                    data_dir,
                    static_dir,
                    "FerroDeck TV".into(),
                    crate::signage::SIGNAGE_PORT,
                ) {
                    let pin = srv.current_pin();
                    st.signage = Some(srv);
                    send_java("open_presentation", &pin, "");
                }
            } else if let Some(s) = &st.signage {
                send_java("open_presentation", &s.current_pin(), "");
            }
        }
        "refresh_widgets" => crate::refresh_dashboard_async(st),
        "wx_unit" => {
            st.cfg.weather_fahrenheit = !st.cfg.weather_fahrenheit;
            if let Some(wc) = &st.weather_cache {
                st.weather_payload = wc.to_payload(st.cfg.weather_fahrenheit);
            }
            dirty_cfg = true;
        }
        "wx_city" => send_java("prompt_text", "weather_city", "Enter City Name||0"),
        "open_acc" => send_java("open_acc", "", ""),
        "bm_capture" => {
            st.button_mapper.capturing = true;
        }
        "bm_home_fix" => {
            st.cfg.bm_home_fix = !st.cfg.bm_home_fix;
            st.button_mapper.home_fix_enabled = st.cfg.bm_home_fix;
            dirty_cfg = true;
        }
        "bm_vol_fix" => {
            st.cfg.bm_vol_fix_mode = (st.cfg.bm_vol_fix_mode % 3) + 1;
            st.button_mapper.vol_fix_mode = st.cfg.bm_vol_fix_mode;
            dirty_cfg = true;
        }
        "bm_reset" => {
            st.cfg.button_mappings.clear();
            st.button_mapper.clear();
            dirty_cfg = true;
        }
        "adb_probe" => crate::probe_adb_async(st),
        "adb_perms" => crate::run_adb_grant_perms(st),
        "set_default_home" => crate::run_adb_set_default_home(st, send_java),
        "open_cc_wifi" => {
            st.active_modal = crate::models::Modal::ControlCenter;
            st.cc_show_wifi_panel = true;
            st.cc_show_bt_panel = false;
            st.anim.set_drawer_open(true);
            send_java("set_input_guard", "0", "1");
            // P2: explicit user open triggers guarded Wi-Fi scan
            send_java("cc_wifi_scan", "", "");
        }
        "open_sys_wifi" => send_java("cc_wifi_system", "", ""),
        "debloat_safe" => crate::run_debloat_async(st),
        "toggle_adguard" => {
            let next = !st.cfg.adguard_dns;
            st.cfg.adguard_dns = next;
            crate::run_adguard_async(st, next);
            dirty_cfg = true;
        }
        "voice_start" => send_java("open_voice", "", ""),
        "open_search" => {
            st.active_modal = crate::models::Modal::Search;
            st.anim.set_search_open(true);
            send_java("set_input_guard", "0", "1");
        }
        "tts_test" => send_java("tts_speak", "FerroDeck voice assistant ready.", ""),
        "open_profiles" => {
            st.active_modal = crate::models::Modal::Profiles;
            st.anim.set_modal_open(true);
            send_java("set_input_guard", "0", "1");
        }
        "toggle_ask_wake" => {
            st.cfg.ask_profile_on_wake = !st.cfg.ask_profile_on_wake;
            dirty_cfg = true;
        }
        "check_upd" => crate::check_updates_async(st),
        "install_upd" => crate::install_update_async(st),
        _ => {
            if let Some(akey) = key.strip_prefix("unhide:") {
                st.cfg.hidden_keys.remove(akey);
                crate::state::apps::apply_overrides(&mut st.apps, &st.cfg);
                dirty_cfg = true;
            } else if let Some(wid) = key.strip_prefix("wid_toggle:") {
                if !st.cfg.disabled_widgets.remove(wid) {
                    st.cfg.disabled_widgets.insert(wid.to_string());
                }
                dirty_cfg = true;
            } else if let Some(pkg) = key.strip_prefix("launcher_toggle:") {
                let disable = !st.cfg.disabled_debloat_pkgs.iter().any(|d| d == pkg);
                crate::toggle_debloat_pkg_async(st, pkg.to_string(), disable);
            } else if let Some(pid) = key.strip_prefix("profile_sw:") {
                st.cfg.active_profile_id = pid.to_string();
                st.active_tab = NavTab::Home;
                dirty_cfg = true;
            }
        }
    }
    if dirty_cfg {
        st.cfg.save(&st.files_dir);
    }
    dirty_cfg
}
