use crate::models::RuntimeState;
use crate::{MainWindow, SettingRowItem, Store};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::rc::Rc;

fn row(key: &str, title: &str, subtitle: &str, value: &str, kind: &str) -> SettingRowItem {
    SettingRowItem {
        key: key.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        value: value.into(),
        kind: kind.into(),
    }
}

pub fn rebuild_settings_rows(ui: &MainWindow, st: &RuntimeState) {
    let store = ui.global::<Store>();
    let cat = store.get_settings_cat_idx();
    let s = &st.sync;
    let mut rows: Vec<SettingRowItem> = Vec::new();

    match cat {
        // 0: Appearance & Scenes
        0 => {
            rows.push(row(
                "look_toggle",
                "Appearance Mode",
                "Night Scenes with Depth Clock OR Classic Grid",
                if s.look_mode == "scenes" { "Night Scenes" } else { "Classic" },
                "toggle",
            ));
            for (id, name) in [
                ("night", "Scene: Night Silhouette"),
                ("golden", "Scene: Golden Hour"),
                ("water", "Scene: Waterline Reflection"),
                ("fog", "Scene: Misty Fog"),
                ("dawn", "Scene: Rainforest Dawn"),
                ("grad:aurora", "Classic: Aurora Gradient"),
                ("grad:midnight", "Classic: Midnight Gradient"),
                ("grad:ocean", "Classic: Deep Ocean"),
                ("grad:sunset", "Classic: Sunset Glow"),
                ("photo:albury-storm.jpg", "Photo: Albury Storm"),
                ("photo:aresquiers-beach.jpg", "Photo: Aresquiers Beach"),
                ("photo:grose-valley.jpg", "Photo: Grose Valley"),
            ] {
                rows.push(row(
                    &format!("scene:{id}"),
                    name,
                    "",
                    if s.active_scene == id { "Active" } else { "" },
                    "action",
                ));
            }
            rows.push(row("clock_style", "Clock Style", "Duo / Rounded / Tall", &s.clock_style, "action"));
            rows.push(row("clock_align", "Clock Alignment", "Dynamic / Left / Center / Right", &s.clock_align, "action"));
            rows.push(row("clock_24h", "24-Hour Clock", "", if s.clock_24h { "24h" } else { "12h" }, "toggle"));
            rows.push(row("pick_wall", "Pick Custom Wallpaper Image...", "From TV Storage / USB", "Choose", "action"));
            rows.push(row("pick_fg", "Pick Foreground Depth PNG...", "Overlaps lower digits of Clock", "Choose", "action"));
        }
        // 1: Weather & Location
        1 => {
            rows.push(row("wx_open", "Open 5-Day Apple Weather", &st.weather.place, &st.weather.temp, "action"));
            rows.push(row("wx_unit", "Temperature Unit", "Switch between C and F", &st.weather.unit, "toggle"));
            rows.push(row("wx_city", "Set City Manually...", "Search worldwide via Open-Meteo", "Search", "action"));
            rows.push(row("wx_auto", "Use Automatic IP Location", "Detect city & timezone automatically", "Apply", "action"));
            rows.push(row("wx_refresh", "Refresh Forecast Now", "", "Refresh", "action"));
        }
        // 2: Apps & Dock
        2 => {
            rows.push(row("dock_scale", "Dock Size", "Scale tiles between 60% and 140%", &format!("{}%", s.dock_scale_pct), "action"));
            rows.push(row("dock_rows", "Dock Rows on Home", "Compact single floating dock pill", &format!("{} Row(s)", s.dock_rows), "action"));
            rows.push(row("toggle_dash", "Dashboard Widgets", "Show 11 glass cards in Widgets overlay", if s.dashboard_enabled { "On" } else { "Off" }, "toggle"));
            rows.push(row("toggle_inputs", "Show Inputs App Card on Dock", "", "Toggle", "toggle"));
            rows.push(row("reset_dock", "Reset Dock Order", "Restore all apps alphabetically", "Reset", "action"));
            for w in &s.widgets_cfg {
                rows.push(row(
                    &format!("wid_toggle:{}", w.id),
                    &format!("Widget: {}", w.title),
                    "Tap to Show / Hide on Dashboard",
                    if w.enabled { "Shown" } else { "Hidden" },
                    "toggle",
                ));
            }
            for h in st.apps.iter().filter(|a| a.hidden) {
                rows.push(row(
                    &format!("unhide:{}", h.key),
                    &format!("Restore Hidden: {}", h.label),
                    &h.pkg,
                    "Unhide",
                    "action",
                ));
            }
        }
        // 3: People & Profiles
        3 => {
            rows.push(row("profiles_open", "Switch or Create Profile...", "Up to 3 household profiles", &s.profile_name, "action"));
            rows.push(row("ask_wake", "Show \"Who's Watching?\" on Wake", "", if s.ask_on_wake { "On" } else { "Off" }, "toggle"));
            for p in &st.profiles {
                rows.push(row(
                    &format!("profile_sw:{}", p.id),
                    &format!("{}  {}", p.emoji, p.name),
                    "Tap to switch profile",
                    if p.active { "Active" } else { "Switch" },
                    "action",
                ));
            }
        }
        // 4: Control Center
        4 => {
            rows.push(row("cc_open", "Open Control Center", "Inline Wi-Fi, Bluetooth, Audio, Power", "Open", "action"));
            rows.push(row("cc_style", "Control Center Glass Style", "Frosted Blur or Transparent Clear", if store.get_cc_transparent() { "Clear" } else { "Frosted" }, "toggle"));
            rows.push(row("cc_caffeine", "Caffeine Mode", "Block screensaver / automatic standby", if s.caffeine_on { "On" } else { "Off" }, "toggle"));
        }
        // 5: Button Mapper
        5 => {
            rows.push(row("open_acc", "Accessibility Service (FerroDeck Services)", "Required for system-wide remapping & Home Fix", if s.accessibility_on { "Active" } else { "Enable" }, "action"));
            rows.push(row("bm_capture", "Add / Remap Remote Button...", "Supports 1x, 2x, 3x taps & ScanCode", "Capture", "action"));
            rows.push(row("bm_home_fix", "Fix Home Button (Launch FerroDeck)", "Intercepts OEM stock launcher on Home key", if s.home_fix_on { "On" } else { "Off" }, "toggle"));
            rows.push(row("bm_vol_fix", "Long-Press Volume Fix", "For projectors/STBs that drop volume repeat", if s.vol_fix_on { "On" } else { "Off" }, "toggle"));
            rows.push(row("bm_reset", "Reset All Button Mappings", "", "Reset", "action"));
        }
        // 6: Quick Settings
        6 => {
            rows.push(row("nav_sounds", "Apple TV Navigation Sounds", "Clicks / Navigate / Back feedback", if s.nav_sounds { "On" } else { "Off" }, "toggle"));
            rows.push(row("open_notif", "Notification Access (Continue Watching / DND)", "Allows media session & DND toggles", "Configure", "action"));
            rows.push(row("open_pres", "Open Presentation Mode", "Port 8080 Signage & QR Pairing", "Launch", "action"));
            rows.push(row("nuvio_conn", "Continue Watching / Nuvio & Stremio", "", "Configure", "action"));
        }
        // 7: Language
        7 => {
            for (code, label) in [
                ("en", "English"), ("hi", "हिन्दी (Hindi)"), ("tr", "Türkçe"), ("ar", "العربية (RTL)"),
                ("he", "עברית (RTL)"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch"),
                ("it", "Italiano"), ("pt", "Português"), ("pt-BR", "Português (Brasil)"),
                ("ru", "Русский"), ("uk", "Українська"), ("pl", "Polski"), ("sv", "Svenska"),
                ("az", "Azərbaycan"), ("ja", "日本語"), ("zh", "中文"), ("ko", "한국어"), ("vi", "Tiếng Việt"),
            ] {
                rows.push(row(
                    &format!("lang:{code}"),
                    label,
                    code,
                    if s.language == code { "Active" } else { "" },
                    "action",
                ));
            }
        }
        // 8: Advanced & ADB
        8 => {
            rows.push(row("set_default_home", "Set FerroDeck as Default Home", "Via Local ADB or Android Home Picker", "Apply", "action"));
            rows.push(row("adb_pair_wifi", "Pair ADB Wi-Fi (Wireless Debugging)", "6-digit pairing overlay for Android 11-14", &s.adb_status, "action"));
            rows.push(row("adb_port", "Enable Local ADB (Port 5555)", "For Jio STB & rooted/USB-debugged TVs", if s.adb_paired { "Connected" } else { "Connect" }, "action"));
            rows.push(row("adb_perms", "Auto-Grant Launcher Permissions via ADB", "Accessibility, Notification Listener, Secure", "Grant", "action"));
            rows.push(row("cyt_debloat", "CleanYourTv Smart Debloater", &s.debloat_status, "Open", "action"));
            rows.push(row("cyt_launchers", "Disable Stock OEM Launchers", "Stops Jio/Google/Xiaomi launcher overrides", "Manage", "action"));
            rows.push(row("cyt_adguard", "AdGuard Private DNS", "Block system TV ads over DNS-over-TLS", if s.adguard_dns { "On" } else { "Off" }, "toggle"));
            rows.push(row("run_setup", "Re-run Welcome Setup Wizard", "", "Launch", "action"));
        }
        // 9: Updates
        9 => {
            rows.push(row("check_upd", "Check for Updates on GitHub", "github.com/Ferro-Foundry/FerroDeck", &st.update_status, "action"));
            rows.push(row("install_upd", "Download & Install Latest APK", "Uses ADB auto-install or PackageInstaller", "Install", "action"));
        }
        // 10: About
        _ => {
            let ver = if s.version.is_empty() { "Installed".into() } else { format!("v{}", s.version) };
            rows.push(row("noop", "FerroDeck", "Rust + Slint GPU-Accelerated Android TV Launcher", &ver, "info"));
            rows.push(row("noop", "Architecture", "Pure OpenGL ES Slint UI - 0% Idle CPU", "arm64 / armv7", "info"));
            rows.push(row("noop", "Control Center", "Inline iOS-Style Wi-Fi, Bluetooth & Audio", "Active", "info"));
            rows.push(row("noop", "Voice Assistant", "RecognitionService + RecognizerIntent + TTS", "Ready", "info"));
        }
    }

    let model = Rc::new(VecModel::from(rows));
    store.set_settings_rows(ModelRc::from(model));
}

pub fn execute_settings_row(key: &str, st: &RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    if key == "noop" {
        return;
    } else if key == "look_toggle" {
        let next = if st.sync.look_mode == "scenes" { "classic" } else { "scenes" };
        send_java("settings_action", "look_mode", next);
    } else if let Some(id) = key.strip_prefix("scene:") {
        send_java("settings_action", "select_scene", id);
    } else if key == "clock_style" {
        let next = match st.sync.clock_style.as_str() {
            "duo" => "rounded",
            "rounded" => "tall",
            _ => "duo",
        };
        send_java("settings_action", "clock_style", next);
    } else if key == "clock_align" {
        let next = match st.sync.clock_align.as_str() {
            "dynamic" => "left",
            "left" => "center",
            "center" => "right",
            _ => "dynamic",
        };
        send_java("settings_action", "clock_align", next);
    } else if key == "clock_24h" {
        send_java("settings_action", "clock_24h", "");
    } else if key == "pick_wall" {
        send_java("settings_action", "pick_wallpaper_custom", "");
    } else if key == "pick_fg" {
        send_java("settings_action", "pick_wallpaper_fg", "");
    } else if key == "wx_open" {
        send_java("open_weather_local", "", "");
    } else if key == "wx_unit" {
        send_java("weather_toggle_unit", "", "");
    } else if key == "wx_city" {
        send_java("prompt_text", "weather_city", "Enter City Name||0");
    } else if key == "wx_auto" {
        send_java("weather_set_auto", "", "");
    } else if key == "wx_refresh" {
        send_java("weather_refresh", "", "");
    } else if key == "dock_scale" {
        let cur = st.sync.dock_scale_pct;
        let next = if cur >= 140 { 60 } else { cur + 15 };
        send_java("settings_action", "dock_scale", &next.to_string());
    } else if key == "dock_rows" {
        let next = (st.sync.dock_rows % 3) + 1;
        send_java("settings_action", "dock_rows", &next.to_string());
    } else if key == "toggle_dash" {
        send_java("settings_action", "toggle_dashboard", "");
    } else if key == "toggle_inputs" {
        send_java("settings_action", "toggle_inputs_dock", "");
    } else if key == "reset_dock" {
        send_java("settings_action", "reset_dock", "");
    } else if let Some(wid) = key.strip_prefix("wid_toggle:") {
        send_java("dash_toggle", wid, "");
    } else if let Some(akey) = key.strip_prefix("unhide:") {
        send_java("app_action", akey, "unhide");
    } else if key == "profiles_open" {
        send_java("open_profiles_local", "", "");
    } else if key == "ask_wake" {
        send_java("settings_action", "toggle_ask_profile", "");
    } else if let Some(pid) = key.strip_prefix("profile_sw:") {
        send_java("profile_switch", pid, "");
    } else if key == "cc_open" {
        send_java("open_cc_local", "", "");
    } else if key == "cc_style" {
        send_java("cc_style_toggle", "", "");
    } else if key == "cc_caffeine" {
        send_java("cc_caffeine_toggle", "", "");
    } else if key == "open_acc" {
        send_java("settings_action", "open_acc", "");
    } else if key == "bm_capture" {
        send_java("settings_action", "bm_capture", "");
    } else if key == "bm_home_fix" {
        send_java("settings_action", "bm_home_fix", "");
    } else if key == "bm_vol_fix" {
        send_java("settings_action", "bm_vol_fix", "");
    } else if key == "bm_reset" {
        send_java("settings_action", "bm_reset", "");
    } else if key == "nav_sounds" {
        send_java("settings_action", "toggle_nav_sounds", "");
    } else if key == "open_notif" {
        send_java("settings_action", "open_notif_access", "");
    } else if key == "open_pres" {
        send_java("settings_action", "open_presentation", "");
    } else if key == "nuvio_conn" {
        send_java("settings_action", "nuvio_connect", "");
    } else if let Some(lang) = key.strip_prefix("lang:") {
        send_java("settings_action", "set_lang", lang);
    } else if key == "set_default_home" {
        send_java("settings_action", "set_default_home", "");
    } else if key == "adb_pair_wifi" {
        send_java("settings_action", "adb_pair_wifi", "");
    } else if key == "adb_port" {
        send_java("settings_action", "adb_enable_port", "");
    } else if key == "adb_perms" {
        send_java("settings_action", "adb_grant_perms", "");
    } else if key == "cyt_debloat" {
        send_java("settings_action", "cyt_debloat", "");
    } else if key == "cyt_launchers" {
        send_java("settings_action", "cyt_launchers", "");
    } else if key == "cyt_adguard" {
        send_java("settings_action", "cyt_adguard", "");
    } else if key == "run_setup" {
        send_java("open_setup_local", "", "");
    } else if key == "check_upd" {
        send_java("settings_action", "check_updates", "");
    } else if key == "install_upd" {
        send_java("settings_action", "install_update", "");
    }
}
