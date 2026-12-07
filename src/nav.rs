use crate::models::RuntimeState;
use crate::settings_menu::{execute_settings_row, rebuild_settings_rows};
use crate::{MainWindow, Store};
use slint::{ComponentHandle, Model};
use std::time::{Duration, Instant};

// Android KeyEvent constants
const ACTION_DOWN: i32 = 0;
const ACTION_UP: i32 = 1;
const KEY_BACK: i32 = 4;
const KEY_DPAD_UP: i32 = 19;
const KEY_DPAD_DOWN: i32 = 20;
const KEY_DPAD_LEFT: i32 = 21;
const KEY_DPAD_RIGHT: i32 = 22;
const KEY_DPAD_CENTER: i32 = 23;
const KEY_ENTER: i32 = 66;
const KEY_NUMPAD_ENTER: i32 = 160;
const KEY_MENU: i32 = 82;
const KEY_SEARCH: i32 = 84;
const KEY_ESCAPE: i32 = 111;
const KEY_SETTINGS: i32 = 176;

pub fn handle_key_event(
    ui: &MainWindow,
    st: &mut RuntimeState,
    key_code: i32,
    action: i32,
    repeat: i32,
    send_java: &dyn Fn(&str, &str, &str),
) {
    let store = ui.global::<Store>();

    // Exit Ambient Mode on any key press
    if store.get_ambient_mode() {
        if action == ACTION_UP {
            store.set_ambient_mode(false);
        }
        return;
    }

    // Track Long-Press OK (>= 480ms) and Long-Press Back (>= 850ms)
    if key_code == KEY_DPAD_CENTER || key_code == KEY_ENTER || key_code == KEY_NUMPAD_ENTER {
        if action == ACTION_DOWN {
            if repeat == 0 {
                st.ok_down_ms = Some(Instant::now());
            } else if let Some(t) = st.ok_down_ms {
                if t.elapsed() >= Duration::from_millis(480) {
                    st.ok_down_ms = None;
                    handle_long_ok(ui, st, send_java);
                }
            }
            return;
        } else if action == ACTION_UP {
            if let Some(t) = st.ok_down_ms.take() {
                if t.elapsed() >= Duration::from_millis(480) {
                    handle_long_ok(ui, st, send_java);
                } else {
                    handle_ok(ui, st, send_java);
                }
            }
            return;
        }
    }

    if key_code == KEY_BACK || key_code == KEY_ESCAPE {
        if store.get_voice_visible() {
            if action == ACTION_UP {
                st.back_down_ms = None;
                store.set_voice_visible(false);
                store.set_voice_listening(false);
                send_java("stop_voice", "", "");
            }
            return;
        }
        if action == ACTION_DOWN {
            if repeat == 0 {
                st.back_down_ms = Some(Instant::now());
            } else if let Some(t) = st.back_down_ms {
                if t.elapsed() >= Duration::from_millis(850) && store.get_screen() == "home" {
                    st.back_down_ms = None;
                    store.set_screen("recents".into());
                    store.set_modal_focus_idx(0);
                    send_java("recents_refresh", "", "");
                }
            }
            return;
        } else if action == ACTION_UP {
            if st.back_down_ms.take().is_some() {
                handle_back(ui, send_java);
            }
            return;
        }
    }

    if action != ACTION_DOWN {
        return;
    }

    if key_code == KEY_MENU {
        handle_long_ok(ui, st, send_java);
        return;
    }
    if key_code == KEY_SEARCH {
        store.set_screen("search".into());
        store.set_modal_focus_idx(0);
        send_java("search_query", &store.get_search_query(), "all");
        return;
    }
    if key_code == KEY_SETTINGS {
        store.set_screen("settings".into());
        rebuild_settings_rows(ui, st);
        return;
    }

    let screen = store.get_screen().to_string();
    match screen.as_str() {
        "home" => nav_home(&store, st, key_code),
        "control_center" => nav_control_center(&store, st, key_code),
        "other_apps" => nav_grid(&store, all_drawer_apps(st).len(), 5, key_code),
        "dashboard" => nav_grid(&store, st.widgets.len(), 3, key_code),
        "app_menu" => nav_linear(&store, 9, key_code),
        "search" => nav_linear(&store, 18, key_code),
        "weather" => nav_linear(&store, 3, key_code),
        "detail" => nav_linear(&store, store.get_detail_rows().row_count(), key_code),
        "recents" => nav_linear(&store, st.recents.len(), key_code),
        "inputs" => nav_linear(&store, st.inputs.iter().filter(|x| !x.hidden).count(), key_code),
        "profiles" => nav_horizontal(&store, st.profiles.len(), key_code),
        "settings" => nav_settings(ui, st, key_code),
        "setup" => {
            let step = store.get_setup_step();
            if key_code == KEY_DPAD_RIGHT && step < 4 {
                store.set_setup_step(step + 1);
            } else if key_code == KEY_DPAD_LEFT && step > 0 {
                store.set_setup_step(step - 1);
            }
        }
        _ => {}
    }
}

fn handle_back(ui: &MainWindow, send_java: &dyn Fn(&str, &str, &str)) {
    let store = ui.global::<Store>();
    let screen = store.get_screen().to_string();
    match screen.as_str() {
        "home" => {
            let dock_len = store.get_dock_row0().row_count() as i32;
            if store.get_home_section() == 3 || (store.get_home_section() == 2 && store.get_focus_idx() == 902) {
                store.set_home_section(2);
                store.set_focus_idx(if dock_len > 0 { dock_len - 1 } else { 901 });
            } else {
                store.set_home_section(2);
                store.set_focus_idx(0);
            }
        }
        "control_center" => {
            if store.get_cc_view() != "grid" {
                store.set_cc_view("grid".into());
                store.set_cc_wifi_pwd_ssid("".into());
                store.set_cc_focus_idx(0);
            } else {
                store.set_screen("home".into());
                send_java("cc_dismiss", "", "");
            }
        }
        "settings" => {
            if store.get_settings_in_rows() {
                store.set_settings_in_rows(false);
            } else {
                store.set_screen("home".into());
                send_java("back_to_external", "", "");
            }
        }
        _ => {
            store.set_screen("home".into());
            send_java("back_to_external", "", "");
        }
    }
}

fn handle_long_ok(ui: &MainWindow, st: &RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    let store = ui.global::<Store>();
    let screen = store.get_screen().to_string();
    if screen == "home" {
        match store.get_home_section() {
            2 => {
                let dock = visible_dock_apps(st);
                let idx = store.get_focus_idx() as usize;
                if let Some(app) = dock.get(idx) {
                    store.set_menu_app_key(app.key.clone().into());
                    store.set_menu_app_label(app.label.clone().into());
                    store.set_menu_app_in_other(false);
                    store.set_modal_focus_idx(0);
                    store.set_screen("app_menu".into());
                }
            }
            3 => {
                let idx = store.get_focus_idx() as usize;
                if let Some(w) = st.widgets.get(idx) {
                    // Move widget forward cyclically or hide
                    send_java("dash_move", &w.id, "1");
                }
            }
            _ => {
                store.set_screen("control_center".into());
                store.set_cc_view("grid".into());
                store.set_cc_focus_idx(0);
                send_java("cc_refresh", "", "");
            }
        }
    } else if screen == "other_apps" {
        let all = all_drawer_apps(st);
        if let Some(app) = all.get(store.get_modal_focus_idx() as usize) {
            store.set_menu_app_key(app.key.clone().into());
            store.set_menu_app_label(app.label.clone().into());
            store.set_menu_app_in_other(app.other);
            store.set_modal_focus_idx(0);
            store.set_screen("app_menu".into());
        }
    } else if screen == "dashboard" {
        let idx = store.get_modal_focus_idx() as usize;
        if let Some(w) = st.widgets.get(idx) {
            send_java("dash_move", &w.id, "1");
        }
    }
}

fn handle_ok(ui: &MainWindow, st: &RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    let store = ui.global::<Store>();
    let screen = store.get_screen().to_string();
    match screen.as_str() {
        "home" => {
            let sec = store.get_home_section();
            let idx = store.get_focus_idx();
            match sec {
                0 => match idx {
                    0 => { store.set_screen("profiles".into()); store.set_modal_focus_idx(0); }
                    1 => {
                        store.set_screen("control_center".into());
                        store.set_cc_view("wifi".into());
                        store.set_cc_focus_idx(0);
                        send_java("cc_wifi_scan", "", "");
                    }
                    2 => {
                        store.set_refreshing(true);
                        send_java("refresh_home", "", "");
                    }
                    3 => {
                        if store.get_voice_visible() {
                            store.set_voice_visible(false);
                            store.set_voice_listening(false);
                            send_java("stop_voice", "", "");
                        } else {
                            send_java("open_voice", "", "");
                        }
                    }
                    4 => {
                        store.set_screen("search".into());
                        store.set_modal_focus_idx(0);
                        send_java("search_query", &store.get_search_query(), "all");
                    }
                    5 => { store.set_screen("weather".into()); store.set_modal_focus_idx(0); }
                    6 => {
                        store.set_screen("control_center".into());
                        store.set_cc_view("grid".into());
                        store.set_cc_focus_idx(0);
                        send_java("cc_refresh", "", "");
                    }
                    _ => {
                        store.set_screen("settings".into());
                        store.set_settings_in_rows(false);
                        rebuild_settings_rows(ui, st);
                    }
                },
                1 => {
                    if let Some(cw) = st.sync.continue_watching.get(idx as usize) {
                        send_java("open_cw_item", &cw.key, "");
                    }
                }
                2 => {
                    if idx == 900 {
                        store.set_screen("other_apps".into());
                        store.set_modal_focus_idx(0);
                    } else if idx == 901 {
                        store.set_screen("recents".into());
                        store.set_modal_focus_idx(0);
                        send_java("recents_refresh", "", "");
                    } else if idx == 902 {
                        if !st.widgets.is_empty() {
                            store.set_home_section(3);
                            store.set_focus_idx(0);
                        }
                    } else {
                        let dock = visible_dock_apps(st);
                        if let Some(app) = dock.get(idx as usize) {
                            send_java("launch_app", &app.key, "");
                        }
                    }
                }
                3 => {
                    if let Some(w) = st.widgets.get(idx as usize) {
                        send_java("dash_open_detail", &w.id, "");
                    }
                }
                _ => {}
            }
        }
        "other_apps" => {
            let all = all_drawer_apps(st);
            if let Some(app) = all.get(store.get_modal_focus_idx() as usize) {
                send_java("launch_app", &app.key, "");
            }
        }
        "dashboard" => {
            if let Some(w) = st.widgets.get(store.get_modal_focus_idx() as usize) {
                send_java("dash_open_detail", &w.id, "");
            }
        }
        "app_menu" => {
            let key = store.get_menu_app_key().to_string();
            let in_other = store.get_menu_app_in_other();
            match store.get_modal_focus_idx() {
                0 => { send_java("launch_app", &key, ""); store.set_screen("home".into()); }
                1 => { send_java("app_action", &key, if in_other { "move_dock" } else { "move_other" }); store.set_screen("home".into()); }
                2 => send_java("app_action", &key, "reorder:-1"),
                3 => send_java("app_action", &key, "reorder:1"),
                4 => send_java("app_action", &key, "pick_icon_gallery"),
                5 => send_java("app_action", &key, "reset_icon"),
                6 => { send_java("app_action", &key, "hide"); store.set_screen("home".into()); }
                7 => send_java("app_action", &key, "info"),
                _ => send_java("app_action", &key, "uninstall"),
            }
        }
        "control_center" => activate_control_center(ui, st, send_java),
        "search" => {
            let idx = store.get_modal_focus_idx();
            if idx == 0 {
                send_java("prompt_text", "search", &format!("Search FerroDeck|{}|0", store.get_search_query()));
            } else if idx == 1 {
                send_java("open_voice", "", "");
            } else if idx < 10 {
                if let Some(a) = st.search.apps.get((idx - 2) as usize) {
                    send_java("launch_app", &a.key, "");
                }
            } else if let Some(t) = st.search.titles.get((idx - 10) as usize) {
                if let Some(off) = t.offers.first() {
                    let link = if !off.deeplink.is_empty() { &off.deeplink } else { &off.web };
                    send_java("search_open_offer", &off.pkg, link);
                }
            }
        }
        "weather" => match store.get_modal_focus_idx() {
            0 => send_java("weather_toggle_unit", "", ""),
            1 => send_java("prompt_text", "weather_city", "Enter City Name||0"),
            _ => store.set_screen("home".into()),
        },
        "detail" => {
            let idx = store.get_modal_focus_idx() as usize;
            if let Some(r) = st.detail.rows.get(idx) {
                if !r.action.is_empty() {
                    send_java("dash_detail_action", &r.action, "");
                }
            }
        }
        "recents" => {
            if let Some(r) = st.recents.get(store.get_modal_focus_idx() as usize) {
                send_java("launch_app", &r.key, "");
                store.set_screen("home".into());
            }
        }
        "inputs" => {
            let vis: Vec<_> = st.inputs.iter().filter(|x| !x.hidden).collect();
            if let Some(inp) = vis.get(store.get_modal_focus_idx() as usize) {
                send_java("input_switch", &inp.key, "");
            }
        }
        "profiles" => {
            if let Some(pr) = st.profiles.get(store.get_modal_focus_idx() as usize) {
                send_java("profile_switch", &pr.id, "");
                store.set_screen("home".into());
            }
        }
        "settings" => {
            if !store.get_settings_in_rows() {
                store.set_settings_in_rows(true);
                store.set_settings_row_idx(0);
            } else {
                let row_idx = store.get_settings_row_idx() as usize;
                let rows = store.get_settings_rows();
                if let Some(item) = rows.row_data(row_idx) {
                    execute_settings_row(&item.key, st, send_java);
                }
            }
        }
        "setup" => {
            let step = store.get_setup_step();
            if step < 4 {
                store.set_setup_step(step + 1);
            } else {
                store.set_screen("home".into());
                store.set_setup_done(true);
                send_java("setup_complete", "", "");
            }
        }
        _ => {}
    }
}

fn activate_control_center(ui: &MainWindow, st: &RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    let store = ui.global::<Store>();
    let idx = store.get_cc_focus_idx();
    match store.get_cc_view().as_str() {
        "wifi" => {
            if idx == 0 {
                send_java("cc_wifi_toggle", "", "");
            } else if idx == 1 {
                send_java("cc_wifi_scan", "", "");
            } else if idx == 2 && !store.get_cc_wifi_pwd_ssid().is_empty() {
                let ssid = store.get_cc_wifi_pwd_ssid().to_string();
                send_java("prompt_text", "wifi_pwd", &format!("Password for {ssid}||1"));
            } else if idx == 99 {
                send_java("cc_wifi_system", "", "");
            } else if let Some(net) = st.wifi_nets.get((idx - 3) as usize) {
                if net.connected || !net.secured || net.saved {
                    send_java("cc_wifi_connect", &net.ssid, if net.secured { "1|" } else { "0|" });
                } else {
                    store.set_cc_wifi_pwd_ssid(net.ssid.clone().into());
                    store.set_cc_wifi_pwd_input("".into());
                    send_java("prompt_text", "wifi_pwd", &format!("Password for {}||1", net.ssid));
                }
            }
        }
        "bluetooth" => {
            if idx == 0 {
                send_java("cc_bt_toggle", "", "");
            } else if idx == 1 {
                send_java("cc_bt_scan", "", "");
            } else if idx == 99 {
                send_java("cc_bt_system", "", "");
            } else if let Some(dev) = st.bt_devices.get((idx - 2) as usize) {
                send_java("cc_bt_connect", &dev.address, "");
            }
        }
        "audio" => match idx {
            0 => send_java("cc_vol_set", &(store.get_cc_vol_val() - 1).to_string(), ""),
            1 => send_java("cc_vol_mute", "", ""),
            2 => send_java("cc_vol_set", &(store.get_cc_vol_val() + 1).to_string(), ""),
            _ => send_java("cc_sound_system", "", ""),
        },
        _ => match idx {
            0 => {
                store.set_cc_view("wifi".into());
                store.set_cc_focus_idx(0);
                send_java("cc_wifi_scan", "", "");
            }
            1 => {
                store.set_cc_view("bluetooth".into());
                store.set_cc_focus_idx(0);
                send_java("cc_bt_scan", "", "");
            }
            2 => send_java("cc_clean_ram", "", ""),
            3 => send_java("cc_dnd_toggle", "", ""),
            4 => {
                store.set_cc_view("audio".into());
                store.set_cc_focus_idx(0);
            }
            5 => send_java("cc_sleep_cycle", "", ""),
            6 => {
                store.set_screen("home".into());
                store.set_ambient_mode(true);
                send_java("cc_ambient", "", "");
            }
            7 => send_java("cc_power_off", "", ""),
            8 => { store.set_screen("inputs".into()); store.set_modal_focus_idx(0); send_java("inputs_refresh", "", ""); }
            9 => {
                store.set_screen("settings".into());
                store.set_settings_cat_idx(5);
                store.set_settings_in_rows(true);
                store.set_settings_row_idx(0);
                rebuild_settings_rows(ui, st);
            }
            10 => {
                store.set_screen("settings".into());
                store.set_settings_cat_idx(0);
                store.set_settings_in_rows(false);
                rebuild_settings_rows(ui, st);
            }
            11 => {
                store.set_screen("search".into());
                store.set_modal_focus_idx(0);
                send_java("search_query", &store.get_search_query(), "all");
            }
            12 => { store.set_screen("weather".into()); store.set_modal_focus_idx(0); }
            _ => send_java("cc_style_toggle", "", ""),
        },
    }
}

fn nav_home(store: &Store, st: &RuntimeState, key_code: i32) {
    let sec = store.get_home_section();
    let idx = store.get_focus_idx();
    let has_cw = !st.sync.continue_watching.is_empty();
    let dock_len = visible_dock_apps(st).len() as i32;
    let widgets_len = st.widgets.len() as i32;
    let dash_enabled = st.sync.dashboard_enabled && widgets_len > 0;

    match key_code {
        KEY_DPAD_LEFT => {
            if sec == 0 && idx > 0 {
                store.set_focus_idx(idx - 1);
            } else if sec == 1 && idx > 0 {
                store.set_focus_idx(idx - 1);
            } else if sec == 3 && idx > 0 {
                store.set_focus_idx(idx - 1);
            } else if sec == 2 {
                if idx == 900 {
                    store.set_focus_idx(901);
                } else if idx == 901 {
                    store.set_focus_idx(if dash_enabled { 902 } else if dock_len > 0 { dock_len - 1 } else { 901 });
                } else if idx == 902 {
                    if dock_len > 0 {
                        store.set_focus_idx(dock_len - 1);
                    }
                } else if idx > 0 && idx < 900 {
                    store.set_focus_idx(idx - 1);
                }
            }
        }
        KEY_DPAD_RIGHT => {
            if sec == 0 && idx < 7 {
                store.set_focus_idx(idx + 1);
            } else if sec == 1 && idx + 1 < st.sync.continue_watching.len() as i32 {
                store.set_focus_idx(idx + 1);
            } else if sec == 3 && idx + 1 < widgets_len {
                store.set_focus_idx(idx + 1);
            } else if sec == 2 {
                if idx == 902 {
                    store.set_focus_idx(901);
                } else if idx == 901 {
                    store.set_focus_idx(900);
                } else if idx + 1 < dock_len {
                    store.set_focus_idx(idx + 1);
                } else if idx < 900 {
                    store.set_focus_idx(if dash_enabled { 902 } else { 901 });
                }
            }
        }
        KEY_DPAD_UP => {
            if sec == 3 {
                if has_cw {
                    store.set_home_section(1);
                    store.set_focus_idx(0);
                } else {
                    store.set_home_section(0);
                    store.set_focus_idx(0);
                }
            } else if sec == 2 {
                if idx == 902 && dash_enabled {
                    store.set_home_section(3);
                    store.set_focus_idx(0);
                } else if idx >= 900 && dock_len > 0 {
                    store.set_focus_idx(0);
                } else if has_cw {
                    store.set_home_section(1);
                    store.set_focus_idx(0);
                } else {
                    store.set_home_section(0);
                    store.set_focus_idx(0);
                }
            } else if sec == 1 {
                store.set_home_section(0);
                store.set_focus_idx(0);
            }
        }
        KEY_DPAD_DOWN => {
            if sec == 0 {
                if has_cw {
                    store.set_home_section(1);
                    store.set_focus_idx(0);
                } else {
                    store.set_home_section(2);
                    store.set_focus_idx(if dock_len > 0 { 0 } else if dash_enabled { 902 } else { 900 });
                }
            } else if sec == 1 {
                store.set_home_section(2);
                store.set_focus_idx(if dock_len > 0 { 0 } else if dash_enabled { 902 } else { 900 });
            } else if sec == 3 {
                store.set_home_section(2);
                store.set_focus_idx(if dash_enabled { 902 } else if dock_len > 0 { 0 } else { 901 });
            } else if sec == 2 {
                // D-Pad Down from floating dock opens full-screen frosted All Apps drawer
                store.set_screen("other_apps".into());
                store.set_modal_focus_idx(0);
            }
        }
        _ => {}
    }
}

fn nav_control_center(store: &Store, st: &RuntimeState, key_code: i32) {
    let idx = store.get_cc_focus_idx();
    match store.get_cc_view().as_str() {
        "wifi" => {
            let total = 3 + st.wifi_nets.len() as i32;
            match key_code {
                KEY_DPAD_LEFT => if idx == 1 { store.set_cc_focus_idx(0); },
                KEY_DPAD_RIGHT => if idx == 0 { store.set_cc_focus_idx(1); },
                KEY_DPAD_UP => {
                    if idx == 99 { store.set_cc_focus_idx((total - 1).max(1)); }
                    else if idx > 0 { store.set_cc_focus_idx(idx - 1); }
                }
                KEY_DPAD_DOWN => {
                    if idx + 1 < total { store.set_cc_focus_idx(idx + 1); }
                    else { store.set_cc_focus_idx(99); }
                }
                _ => {}
            }
        }
        "bluetooth" => {
            let total = 2 + st.bt_devices.len() as i32;
            match key_code {
                KEY_DPAD_LEFT => if idx == 1 { store.set_cc_focus_idx(0); },
                KEY_DPAD_RIGHT => if idx == 0 { store.set_cc_focus_idx(1); },
                KEY_DPAD_UP => {
                    if idx == 99 { store.set_cc_focus_idx((total - 1).max(1)); }
                    else if idx > 0 { store.set_cc_focus_idx(idx - 1); }
                }
                KEY_DPAD_DOWN => {
                    if idx + 1 < total { store.set_cc_focus_idx(idx + 1); }
                    else { store.set_cc_focus_idx(99); }
                }
                _ => {}
            }
        }
        "audio" => match key_code {
            KEY_DPAD_LEFT => if idx > 0 && idx < 3 { store.set_cc_focus_idx(idx - 1); },
            KEY_DPAD_RIGHT => if idx < 2 { store.set_cc_focus_idx(idx + 1); },
            KEY_DPAD_DOWN => store.set_cc_focus_idx(3),
            KEY_DPAD_UP => if idx == 3 { store.set_cc_focus_idx(1); },
            _ => {}
        },
        _ => match key_code {
            KEY_DPAD_LEFT => if idx > 0 { store.set_cc_focus_idx(idx - 1); },
            KEY_DPAD_RIGHT => if idx < 13 { store.set_cc_focus_idx(idx + 1); },
            KEY_DPAD_UP => {
                if idx >= 8 && idx <= 11 { store.set_cc_focus_idx(6 + (idx - 8) / 2); }
                else if idx >= 12 { store.set_cc_focus_idx(8); }
                else if idx >= 2 { store.set_cc_focus_idx(idx - 2); }
            }
            KEY_DPAD_DOWN => {
                if idx <= 5 { store.set_cc_focus_idx(idx + 2); }
                else if idx <= 7 { store.set_cc_focus_idx(if idx == 6 { 8 } else { 10 }); }
                else if idx <= 11 { store.set_cc_focus_idx(12); }
            }
            _ => {}
        },
    }
}

fn nav_settings(ui: &MainWindow, st: &RuntimeState, key_code: i32) {
    let store = ui.global::<Store>();
    let in_rows = store.get_settings_in_rows();
    if !in_rows {
        let cat = store.get_settings_cat_idx();
        let cats_len = store.get_settings_cats().row_count() as i32;
        match key_code {
            KEY_DPAD_UP => if cat > 0 {
                store.set_settings_cat_idx(cat - 1);
                rebuild_settings_rows(ui, st);
            },
            KEY_DPAD_DOWN => if cat + 1 < cats_len {
                store.set_settings_cat_idx(cat + 1);
                rebuild_settings_rows(ui, st);
            },
            KEY_DPAD_RIGHT => {
                store.set_settings_in_rows(true);
                store.set_settings_row_idx(0);
            }
            _ => {}
        }
    } else {
        let r = store.get_settings_row_idx();
        let max_r = store.get_settings_rows().row_count() as i32;
        match key_code {
            KEY_DPAD_UP => if r > 0 { store.set_settings_row_idx(r - 1); },
            KEY_DPAD_DOWN => if r + 1 < max_r { store.set_settings_row_idx(r + 1); },
            KEY_DPAD_LEFT => store.set_settings_in_rows(false),
            _ => {}
        }
    }
}

fn nav_linear(store: &Store, total: usize, key_code: i32) {
    if total == 0 { return; }
    let idx = store.get_modal_focus_idx();
    if (key_code == KEY_DPAD_UP || key_code == KEY_DPAD_LEFT) && idx > 0 {
        store.set_modal_focus_idx(idx - 1);
    } else if (key_code == KEY_DPAD_DOWN || key_code == KEY_DPAD_RIGHT) && idx + 1 < total as i32 {
        store.set_modal_focus_idx(idx + 1);
    }
}

fn nav_horizontal(store: &Store, total: usize, key_code: i32) {
    if total == 0 { return; }
    let idx = store.get_modal_focus_idx();
    if key_code == KEY_DPAD_LEFT && idx > 0 {
        store.set_modal_focus_idx(idx - 1);
    } else if key_code == KEY_DPAD_RIGHT && idx + 1 < total as i32 {
        store.set_modal_focus_idx(idx + 1);
    }
}

fn nav_grid(store: &Store, total: usize, cols: i32, key_code: i32) {
    if total == 0 { return; }
    let idx = store.get_modal_focus_idx();
    let max_i = total as i32 - 1;
    match key_code {
        KEY_DPAD_LEFT => if idx > 0 { store.set_modal_focus_idx(idx - 1); },
        KEY_DPAD_RIGHT => if idx < max_i { store.set_modal_focus_idx(idx + 1); },
        KEY_DPAD_UP => if idx >= cols { store.set_modal_focus_idx(idx - cols); },
        KEY_DPAD_DOWN => if idx + cols <= max_i { store.set_modal_focus_idx(idx + cols); },
        _ => {}
    }
}

pub fn visible_dock_apps(st: &RuntimeState) -> Vec<&crate::models::AppEntryJson> {
    let mut v: Vec<&crate::models::AppEntryJson> = st
        .apps
        .iter()
        .filter(|a| !a.hidden && !a.other && !a.plumbing)
        .collect();
    v.sort_by_key(|a| a.row);
    v.truncate(7);
    v
}

pub fn all_drawer_apps(st: &RuntimeState) -> Vec<&crate::models::AppEntryJson> {
    let mut dock_real: Vec<&crate::models::AppEntryJson> = st
        .apps
        .iter()
        .filter(|a| !a.hidden && !a.plumbing && !a.other)
        .collect();
    dock_real.sort_by_key(|a| a.row);

    let other_real = st
        .apps
        .iter()
        .filter(|a| !a.hidden && !a.plumbing && a.other);
    let plumbing = st.apps.iter().filter(|a| !a.hidden && a.plumbing);

    let mut out = Vec::with_capacity(st.apps.len());
    out.extend(dock_real);
    out.extend(other_real);
    out.extend(plumbing);
    out
}
