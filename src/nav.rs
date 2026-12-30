//! Deterministic, zero-trap TV navigation & P1 modal/onboarding isolation.
//!
//! Enforces:
//! - While `show_onboarding == true`, ONLY SetupWizard keys are handled; underlying Home never exists.
//! - While `active_modal != Modal::None`, keys are strictly trapped inside that overlay and NEVER
//!   leak to the underlying tab or launch apps.
//! - Unified Top Nav Focus Ring: `HOME | APPS | INPUTS | WIDGETS | SETTINGS | Search | Mic | Profile`
//!   all share one horizontal row (`top_nav_idx` 0..=7).
//! - Hero CTA Row has max 2 pills (NO inline volume bar on Home hero).

use crate::input::{detect_input_mode, map_key_to_action, LogicalAction, RawInputEvent, ACTION_DOWN, ACTION_UP};
use crate::models::{FocusZone, Modal, NavTab, RuntimeState};
use crate::settings_menu::{execute_settings_row, rebuild_settings_rows, SETTINGS_CATS};
use crate::state::apps::{filter_apps_grid, filter_home_rail, AppFilter, HomeCat};
use crate::state::button_mapper::TapOutcome;
use crate::{MainWindow, Store};
use slint::{ComponentHandle, Model};
use std::time::{Duration, Instant};

pub fn handle_raw_key(
    ui: &MainWindow,
    st: &mut RuntimeState,
    ev: RawInputEvent,
    send_java: &dyn Fn(&str, &str, &str),
) {
    // Update active InputMode within 1 frame
    let next_mode = detect_input_mode(ev.source_flags, ev.vendor_id, ev.key_code, st.input_mode);
    if next_mode != st.input_mode {
        st.input_mode = next_mode;
    }

    // Button mapper capture / multi-tap handling on key-down (only outside onboarding)
    if !st.show_onboarding && ev.action == ACTION_DOWN && ev.repeat == 0 {
        match st.button_mapper.on_key_down(ev.key_code, ev.timestamp_ms) {
            TapOutcome::Capture(code, label) => {
                ui.global::<Store>().set_settings_status_msg(format!("Captured: {label} ({code})").into());
                rebuild_settings_rows(ui, st);
                return;
            }
            TapOutcome::Fire(cmd) => {
                if cmd == "control_center" {
                    open_modal(st, Modal::ControlCenter, send_java);
                } else if cmd == "search" {
                    open_modal(st, Modal::Search, send_java);
                } else if cmd == "inputs" {
                    st.active_modal = Modal::None;
                    st.active_tab = NavTab::Inputs;
                    st.anim.set_nav_tab(2);
                }
                return;
            }
            TapOutcome::WaitMore | TapOutcome::PassThrough => {}
        }
    }

    let action = map_key_to_action(ev.key_code, ev.meta_state, st.active_modal == Modal::Search);

    // Volume rockers always trigger the 2.0s floating top-right OSD
    if ev.action == ACTION_DOWN && matches!(action, LogicalAction::VolumeUp | LogicalAction::VolumeDown | LogicalAction::VolumeMute) {
        match action {
            LogicalAction::VolumeUp => send_java("cc_vol_set", &(st.sys.volume_val + 1).min(st.sys.volume_max.max(1)).to_string(), ""),
            LogicalAction::VolumeDown => send_java("cc_vol_set", &(st.sys.volume_val - 1).max(0).to_string(), ""),
            LogicalAction::VolumeMute => send_java("cc_vol_mute", "", ""),
            _ => {}
        }
        st.anim.trigger_volume_osd();
        return;
    }

    // Long-press OK (>= 480ms) opens context menu ONLY on Home/Apps when no modal & no onboarding
    if action == LogicalAction::Select {
        if ev.action == ACTION_DOWN {
            if ev.repeat == 0 {
                st.ok_down_at = Some(Instant::now());
            } else if let Some(t) = st.ok_down_at {
                if t.elapsed() >= Duration::from_millis(480) {
                    st.ok_down_at = None;
                    if !st.show_onboarding && st.active_modal == Modal::None {
                        handle_context_menu(st, send_java);
                    }
                }
            }
            return;
        } else if ev.action == ACTION_UP {
            if let Some(t) = st.ok_down_at.take() {
                if t.elapsed() >= Duration::from_millis(480) {
                    if !st.show_onboarding && st.active_modal == Modal::None {
                        handle_context_menu(st, send_java);
                    }
                } else {
                    handle_select(ui, st, send_java);
                }
            }
            return;
        }
    }

    if action == LogicalAction::Back {
        if ev.action == ACTION_DOWN {
            if ev.repeat == 0 {
                st.back_down_at = Some(Instant::now());
            } else if let Some(t) = st.back_down_at {
                if t.elapsed() >= Duration::from_millis(850) && !st.show_onboarding && st.active_modal == Modal::None {
                    st.back_down_at = None;
                    open_modal(st, Modal::Recents, send_java);
                    send_java("recents_refresh", "", "");
                }
            }
            return;
        } else if ev.action == ACTION_UP {
            if st.back_down_at.take().is_some() {
                handle_back(st, send_java);
            }
            return;
        }
    }

    if ev.action != ACTION_DOWN {
        return;
    }

    // P1: STRICT ONBOARDING ISOLATION — background shell is unmounted & unreachable.
    if st.show_onboarding {
        match action {
            LogicalAction::Left => st.setup_step = (st.setup_step - 1).max(0),
            LogicalAction::Right => st.setup_step = (st.setup_step + 1).min(3),
            LogicalAction::Select => handle_setup_select(st, send_java),
            _ => {}
        }
        return;
    }

    // Global overlay hotkeys
    match action {
        LogicalAction::Voice => {
            send_java("open_voice", "", "");
            st.anim.set_voice_listening(true);
            return;
        }
        LogicalAction::Search if st.active_modal != Modal::Search => {
            open_modal(st, Modal::Search, send_java);
            return;
        }
        LogicalAction::ControlCenter => {
            if st.active_modal == Modal::ControlCenter {
                close_modal(st, send_java);
            } else {
                open_modal(st, Modal::ControlCenter, send_java);
            }
            return;
        }
        LogicalAction::Settings => {
            close_modal(st, send_java);
            switch_tab(st, NavTab::Settings);
            rebuild_settings_rows(ui, st);
            return;
        }
        LogicalAction::ContextMenu if st.active_modal == Modal::None => {
            handle_context_menu(st, send_java);
            return;
        }
        LogicalAction::TabPrev if st.active_modal == Modal::None => {
            let next = ((st.active_tab as i32) + 4) % 5;
            switch_tab(st, NavTab::from_i32(next));
            if st.active_tab == NavTab::Settings {
                rebuild_settings_rows(ui, st);
            }
            return;
        }
        LogicalAction::TabNext if st.active_modal == Modal::None => {
            let next = ((st.active_tab as i32) + 1) % 5;
            switch_tab(st, NavTab::from_i32(next));
            if st.active_tab == NavTab::Settings {
                rebuild_settings_rows(ui, st);
            }
            return;
        }
        _ => {}
    }

    // P1: STRICT MODAL ISOLATION — when any overlay is open, NEVER route keys to the underlying tab.
    if st.active_modal != Modal::None {
        nav_modal(st, action);
        return;
    }

    nav_active_tab(ui, st, action);
}

pub fn handle_setup_select(st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    if st.setup_step < 3 {
        st.setup_step += 1;
    } else {
        complete_onboarding(st, send_java);
    }
}

pub fn complete_onboarding(st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    st.show_onboarding = false;
    st.cfg.setup_done = true;
    st.cfg.save(&st.files_dir);
    st.active_modal = Modal::None;
    st.active_tab = NavTab::Home;
    st.focus_zone = FocusZone::Content;
    st.focus_idx = 0; // Explicitly transfer initial focus to tile #0
    st.top_nav_idx = 0;
    st.anim.set_nav_tab(0);
    st.anim.pulse_card_focus();
    send_java("set_input_guard", "0", "0");
    send_java("setup_complete", "", "");
    log::info!("Ferrodeck: onboarding completed -> mounted Home, focus transferred to tile #0");
}

pub fn open_modal(st: &mut RuntimeState, modal: Modal, send_java: &dyn Fn(&str, &str, &str)) {
    if st.show_onboarding {
        return;
    }
    if st.active_modal == Modal::None {
        st.prev_focus_zone = st.focus_zone;
        st.prev_focus_idx = st.focus_idx;
    }
    st.active_modal = modal;
    st.modal_focus_idx = 0;
    st.cc_focus_idx = 0;
    match modal {
        Modal::ControlCenter => {
            st.cc_show_wifi_panel = false;
            st.cc_show_bt_panel = false;
            st.anim.set_drawer_open(true);
            send_java("cc_refresh", "", "");
        }
        Modal::Search => st.anim.set_search_open(true),
        _ => st.anim.set_modal_open(true),
    }
    send_java("set_input_guard", "0", "1");
}

pub fn close_modal(st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    let prev = st.active_modal;
    st.active_modal = Modal::None;
    st.cc_show_wifi_panel = false;
    st.cc_show_bt_panel = false;
    st.focus_zone = st.prev_focus_zone;
    st.focus_idx = st.prev_focus_idx;
    match prev {
        Modal::ControlCenter => st.anim.set_drawer_open(false),
        Modal::Search => st.anim.set_search_open(false),
        _ => st.anim.set_modal_open(false),
    }
    send_java("set_input_guard", if st.show_onboarding { "1" } else { "0" }, "0");
}

pub fn switch_tab(st: &mut RuntimeState, tab: NavTab) {
    st.active_tab = tab;
    st.top_nav_idx = tab as i32;
    st.focus_zone = FocusZone::Content;
    st.focus_idx = 0;
    st.hero_cta_idx = 0;
    st.anim.set_nav_tab(tab as i32);
    st.anim.set_shelf_scroll(0.0);
    st.anim.pulse_card_focus();
}

/// P1 Non-bypassable launch guard + explicit `Ferrodeck: launchApp caller=<src> pkg=<pkg>` trace log.
pub fn guarded_launch_app(
    st: &mut RuntimeState,
    key_or_pkg: &str,
    caller: &str,
    send_java: &dyn Fn(&str, &str, &str),
) {
    if st.show_onboarding || st.active_modal != Modal::None {
        log::warn!(
            "Ferrodeck: BLOCKED launchApp caller={caller} pkg={key_or_pkg} (onboarding={} modal={})",
            st.show_onboarding,
            st.active_modal.as_str()
        );
        return;
    }
    if key_or_pkg.is_empty() {
        return;
    }
    let pkg = st
        .apps
        .iter()
        .find(|a| a.key == key_or_pkg || a.pkg == key_or_pkg)
        .map(|a| a.pkg.clone())
        .unwrap_or_else(|| key_or_pkg.to_string());
    st.cfg.recent_pkgs.retain(|p| p != &pkg);
    st.cfg.recent_pkgs.insert(0, pkg.clone());
    st.cfg.recent_pkgs.truncate(20);
    st.cfg.save(&st.files_dir);

    log::debug!("Ferrodeck: launchApp caller={caller} pkg={pkg}");
    send_java("launch_app", key_or_pkg, caller);
}

fn handle_back(st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    if st.show_onboarding {
        if st.setup_step > 0 {
            st.setup_step -= 1;
        }
        return;
    }
    if st.active_modal != Modal::None {
        if st.active_modal == Modal::ControlCenter && (st.cc_show_wifi_panel || st.cc_show_bt_panel) {
            st.cc_show_wifi_panel = false;
            st.cc_show_bt_panel = false;
            st.cc_focus_idx = 0;
            return;
        }
        close_modal(st, send_java);
        return;
    }
    if st.active_tab == NavTab::Settings && st.settings_in_rows {
        st.settings_in_rows = false;
        return;
    }
    if st.active_tab != NavTab::Home {
        switch_tab(st, NavTab::Home);
    } else {
        st.focus_zone = FocusZone::Content;
        st.focus_idx = 0;
    }
}

fn handle_context_menu(st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    if st.focus_zone != FocusZone::Content {
        open_modal(st, Modal::ControlCenter, send_java);
        return;
    }
    let app_opt = match st.active_tab {
        NavTab::Home => filter_home_rail(&st.apps, st.home_cat, &st.cfg)
            .get(st.focus_idx.max(0) as usize)
            .copied(),
        NavTab::Apps => filter_apps_grid(&st.apps, st.app_filter)
            .get(st.focus_idx.max(0) as usize)
            .copied(),
        _ => None,
    };
    if let Some(app) = app_opt {
        st.menu_app_key = app.key.clone();
        st.menu_app_label = app.label.clone();
        st.menu_app_pkg = app.pkg.clone();
        st.menu_app_pinned = app.pinned;
        st.menu_app_hidden = app.hidden;
        open_modal(st, Modal::AppMenu, send_java);
    } else {
        open_modal(st, Modal::ControlCenter, send_java);
    }
}

fn nav_active_tab(ui: &MainWindow, st: &mut RuntimeState, action: LogicalAction) {
    // Unified Top Navigation Focus Ring (0..=4 tabs, 5=Search, 6=Voice, 7=Profile)
    if st.focus_zone == FocusZone::TopNav {
        match action {
            LogicalAction::Left => {
                st.top_nav_idx = if st.top_nav_idx == 0 { 7 } else { st.top_nav_idx - 1 };
            }
            LogicalAction::Right => {
                st.top_nav_idx = (st.top_nav_idx + 1) % 8;
            }
            LogicalAction::Down => {
                st.focus_zone = match st.active_tab {
                    NavTab::Home => FocusZone::HeroCta,
                    NavTab::Apps => FocusZone::SubTabs,
                    _ => FocusZone::Content,
                };
                st.focus_idx = 0;
            }
            _ => {}
        }
        return;
    }

    match st.active_tab {
        NavTab::Home => nav_home(st, action),
        NavTab::Apps => nav_apps(st, action),
        NavTab::Inputs => nav_inputs(st, action),
        NavTab::Widgets => nav_widgets(st, action),
        NavTab::Settings => nav_settings(ui, st, action),
    }
}

fn nav_home(st: &mut RuntimeState, action: LogicalAction) {
    let rail_len = filter_home_rail(&st.apps, st.home_cat, &st.cfg).len() as i32;
    match st.focus_zone {
        FocusZone::HeroCta => match action {
            LogicalAction::Up => st.focus_zone = FocusZone::TopNav,
            LogicalAction::Down => {
                st.focus_zone = FocusZone::SubTabs;
                st.focus_idx = st.home_cat as i32;
            }
            LogicalAction::Left => st.hero_cta_idx = 0,
            LogicalAction::Right => st.hero_cta_idx = 1,
            _ => {}
        },
        FocusZone::SubTabs => match action {
            LogicalAction::Up => st.focus_zone = FocusZone::HeroCta,
            LogicalAction::Down => {
                st.focus_zone = FocusZone::Content;
                st.focus_idx = 0;
            }
            LogicalAction::Left => {
                let next = (st.home_cat as i32 - 1).max(0);
                st.home_cat = match next { 1 => HomeCat::Pinned, 2 => HomeCat::Media, 3 => HomeCat::AllApps, _ => HomeCat::Recent };
                st.focus_idx = 0;
            }
            LogicalAction::Right => {
                let next = (st.home_cat as i32 + 1).min(3);
                st.home_cat = match next { 1 => HomeCat::Pinned, 2 => HomeCat::Media, 3 => HomeCat::AllApps, _ => HomeCat::Recent };
                st.focus_idx = 0;
            }
            _ => {}
        },
        _ => match action {
            LogicalAction::Up => st.focus_zone = FocusZone::SubTabs,
            LogicalAction::Left if st.focus_idx > 0 => {
                st.focus_idx -= 1;
                st.anim.pulse_card_focus();
                st.anim.set_shelf_scroll(((st.focus_idx - 2).max(0) as f32) * 184.0);
                st.anim.schedule_hero_swap();
            }
            LogicalAction::Right if st.focus_idx + 1 < rail_len => {
                st.focus_idx += 1;
                st.anim.pulse_card_focus();
                st.anim.set_shelf_scroll(((st.focus_idx - 2).max(0) as f32) * 184.0);
                st.anim.schedule_hero_swap();
            }
            _ => {}
        },
    }
}

fn nav_apps(st: &mut RuntimeState, action: LogicalAction) {
    let total = filter_apps_grid(&st.apps, st.app_filter).len() as i32;
    let cols = 5;
    match st.focus_zone {
        FocusZone::SubTabs => match action {
            LogicalAction::Up => st.focus_zone = FocusZone::TopNav,
            LogicalAction::Down => {
                st.focus_zone = FocusZone::Content;
                st.focus_idx = 0;
            }
            LogicalAction::Left => {
                let idx = (st.app_filter as i32 - 1).max(0);
                st.app_filter = filter_from_i32(idx);
            }
            LogicalAction::Right => {
                let idx = (st.app_filter as i32 + 1).min(4);
                st.app_filter = filter_from_i32(idx);
            }
            _ => {}
        },
        _ => match action {
            LogicalAction::Left if st.focus_idx > 0 => {
                st.focus_idx -= 1;
                st.anim.pulse_card_focus();
            }
            LogicalAction::Right if st.focus_idx + 1 < total => {
                st.focus_idx += 1;
                st.anim.pulse_card_focus();
            }
            LogicalAction::Up => {
                if st.focus_idx >= cols {
                    st.focus_idx -= cols;
                    st.anim.pulse_card_focus();
                } else {
                    st.focus_zone = FocusZone::SubTabs;
                }
            }
            LogicalAction::Down if st.focus_idx + cols < total => {
                st.focus_idx += cols;
                st.anim.pulse_card_focus();
            }
            _ => {}
        },
    }
}

fn filter_from_i32(i: i32) -> AppFilter {
    match i {
        1 => AppFilter::Streaming,
        2 => AppFilter::Gaming,
        3 => AppFilter::Utilities,
        4 => AppFilter::Hidden,
        _ => AppFilter::All,
    }
}

fn nav_inputs(st: &mut RuntimeState, action: LogicalAction) {
    let total = st.inputs.iter().filter(|x| !x.hidden).count() as i32;
    match st.focus_zone {
        FocusZone::Actions => match action {
            LogicalAction::Up => st.focus_zone = FocusZone::Content,
            LogicalAction::Left => st.hero_cta_idx = 0,
            LogicalAction::Right => st.hero_cta_idx = 1,
            _ => {}
        },
        _ => match action {
            LogicalAction::Up => st.focus_zone = FocusZone::TopNav,
            LogicalAction::Down => {
                st.focus_zone = FocusZone::Actions;
                st.hero_cta_idx = 0;
            }
            LogicalAction::Left if st.focus_idx > 0 => {
                st.focus_idx -= 1;
                st.anim.pulse_card_focus();
            }
            LogicalAction::Right if st.focus_idx + 1 < total => {
                st.focus_idx += 1;
                st.anim.pulse_card_focus();
            }
            _ => {}
        },
    }
}

fn nav_widgets(st: &mut RuntimeState, action: LogicalAction) {
    let total = st.widgets.len() as i32;
    let cols = 3;
    match action {
        LogicalAction::Left if st.focus_idx > 0 => {
            st.focus_idx -= 1;
            st.anim.pulse_card_focus();
        }
        LogicalAction::Right if st.focus_idx + 1 < total => {
            st.focus_idx += 1;
            st.anim.pulse_card_focus();
        }
        LogicalAction::Up => {
            if st.focus_idx >= cols {
                st.focus_idx -= cols;
            } else {
                st.focus_zone = FocusZone::TopNav;
            }
        }
        LogicalAction::Down if st.focus_idx + cols < total => {
            st.focus_idx += cols;
        }
        _ => {}
    }
}

fn nav_settings(ui: &MainWindow, st: &mut RuntimeState, action: LogicalAction) {
    if !st.settings_in_rows {
        let max_cat = (SETTINGS_CATS.len() as i32) - 1;
        match action {
            LogicalAction::Up => {
                if st.settings_cat_idx > 0 {
                    st.settings_cat_idx -= 1;
                    rebuild_settings_rows(ui, st);
                } else {
                    st.focus_zone = FocusZone::TopNav;
                }
            }
            LogicalAction::Down if st.settings_cat_idx < max_cat => {
                st.settings_cat_idx += 1;
                rebuild_settings_rows(ui, st);
            }
            LogicalAction::Right => {
                st.settings_in_rows = true;
                st.settings_row_idx = 0;
            }
            _ => {}
        }
    } else {
        let rows_len = ui.global::<Store>().get_settings_rows().row_count() as i32;
        match action {
            LogicalAction::Up if st.settings_row_idx > 0 => st.settings_row_idx -= 1,
            LogicalAction::Down if st.settings_row_idx + 1 < rows_len => st.settings_row_idx += 1,
            LogicalAction::Left => st.settings_in_rows = false,
            _ => {}
        }
    }
}

fn nav_modal(st: &mut RuntimeState, action: LogicalAction) {
    match st.active_modal {
        Modal::ControlCenter => {
            let max_i = if st.cc_show_wifi_panel {
                3 + st.wifi_nets.len() as i32
            } else if st.cc_show_bt_panel {
                2 + st.bt_devices.len() as i32
            } else {
                9
            };
            match action {
                LogicalAction::Left | LogicalAction::Up if st.cc_focus_idx > 0 => st.cc_focus_idx -= 1,
                LogicalAction::Right | LogicalAction::Down if st.cc_focus_idx + 1 < max_i => st.cc_focus_idx += 1,
                _ => {}
            }
        }
        Modal::AppMenu => match action {
            LogicalAction::Up | LogicalAction::Left if st.modal_focus_idx > 0 => st.modal_focus_idx -= 1,
            LogicalAction::Down | LogicalAction::Right if st.modal_focus_idx < 6 => st.modal_focus_idx += 1,
            _ => {}
        },
        Modal::Profiles => {
            let max_p = (st.cfg.profiles.len() as i32) + 1; // + ADD PROFILE card
            match action {
                LogicalAction::Left if st.modal_focus_idx > 0 => st.modal_focus_idx -= 1,
                LogicalAction::Right if st.modal_focus_idx + 1 < max_p => st.modal_focus_idx += 1,
                _ => {}
            }
        }
        Modal::Search => {
            let max_s = 2 + st.search.apps.len() as i32 + st.search.titles.len() as i32;
            match action {
                LogicalAction::Up | LogicalAction::Left if st.modal_focus_idx > 0 => st.modal_focus_idx -= 1,
                LogicalAction::Down | LogicalAction::Right if st.modal_focus_idx + 1 < max_s => st.modal_focus_idx += 1,
                _ => {}
            }
        }
        _ => match action {
            LogicalAction::Up | LogicalAction::Left if st.modal_focus_idx > 0 => st.modal_focus_idx -= 1,
            LogicalAction::Down | LogicalAction::Right => st.modal_focus_idx += 1,
            _ => {}
        },
    }
}

fn handle_select(ui: &MainWindow, st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    // Modal actions first (never leak to shell!)
    match st.active_modal {
        Modal::ControlCenter => {
            activate_control_center(st, send_java);
            return;
        }
        Modal::AppMenu => {
            let key = st.menu_app_key.clone();
            let pkg = st.menu_app_pkg.clone();
            match st.modal_focus_idx {
                0 => {
                    close_modal(st, send_java);
                    guarded_launch_app(st, &key, "app_menu", send_java);
                }
                1 => {
                    if !st.cfg.pinned_keys.remove(&key) {
                        st.cfg.pinned_keys.insert(key.clone());
                    }
                    crate::state::apps::apply_overrides(&mut st.apps, &st.cfg);
                    st.cfg.save(&st.files_dir);
                    close_modal(st, send_java);
                }
                2 => {
                    if !st.cfg.hidden_keys.remove(&key) {
                        st.cfg.hidden_keys.insert(key.clone());
                    }
                    crate::state::apps::apply_overrides(&mut st.apps, &st.cfg);
                    st.cfg.save(&st.files_dir);
                    close_modal(st, send_java);
                }
                3 => send_java("prompt_text", "rename_app", &format!("Rename {}|{}|0", st.menu_app_label, st.menu_app_label)),
                4 => send_java("app_action", &pkg, "clear_cache"),
                5 => send_java("app_action", &pkg, "force_stop"),
                _ => send_java("app_action", &pkg, "info"),
            }
            return;
        }
        Modal::Profiles => {
            let idx = st.modal_focus_idx as usize;
            if let Some(p) = st.cfg.profiles.get(idx) {
                st.cfg.active_profile_id = p.id.clone();
                st.cfg.save(&st.files_dir);
                close_modal(st, send_java);
            } else {
                send_java("prompt_text", "new_profile", "New Profile Name||0");
            }
            return;
        }
        Modal::Search => {
            if st.modal_focus_idx == 0 {
                send_java("prompt_text", "search", &format!("Search FerroDeck|{}|0", st.search.query));
            } else if st.modal_focus_idx == 1 {
                send_java("open_voice", "", "");
                st.anim.set_voice_listening(true);
            }
            return;
        }
        Modal::Detail => {
            let act_opt = st
                .detail
                .rows
                .get(st.modal_focus_idx as usize)
                .map(|r| r.action.clone());
            if let Some(act) = act_opt {
                if let Some(q) = act.strip_prefix("search:") {
                    let q_str = q.to_string();
                    st.search.query = q_str.clone();
                    open_modal(st, Modal::Search, send_java);
                    crate::run_search_async(st, q_str);
                } else if let Some(idx_s) = act.strip_prefix("note_toggle:") {
                    if let Ok(i) = idx_s.parse::<usize>() {
                        if let Some(n) = st.cfg.notes.get_mut(i) {
                            n.done = !n.done;
                            st.cfg.save(&st.files_dir);
                        }
                    }
                }
            }
            return;
        }
        Modal::Recents => {
            if let Some(r) = st.recents.get(st.modal_focus_idx as usize).cloned() {
                close_modal(st, send_java);
                guarded_launch_app(st, &r.key, "recents", send_java);
            }
            return;
        }
        Modal::Weather => {
            st.cfg.weather_fahrenheit = !st.cfg.weather_fahrenheit;
            if let Some(wc) = &st.weather_cache {
                st.weather_payload = wc.to_payload(st.cfg.weather_fahrenheit);
            }
            st.cfg.save(&st.files_dir);
            return;
        }
        Modal::None => {}
    }

    // Unified Top Nav Row activate
    if st.focus_zone == FocusZone::TopNav {
        match st.top_nav_idx {
            0..=4 => {
                switch_tab(st, NavTab::from_i32(st.top_nav_idx));
                if st.active_tab == NavTab::Settings {
                    rebuild_settings_rows(ui, st);
                }
            }
            5 => open_modal(st, Modal::Search, send_java),
            6 => {
                send_java("open_voice", "", "");
                st.anim.set_voice_listening(true);
            }
            _ => open_modal(st, Modal::Profiles, send_java),
        }
        return;
    }

    match st.active_tab {
        NavTab::Home => {
            let rail = filter_home_rail(&st.apps, st.home_cat, &st.cfg);
            if st.focus_zone == FocusZone::HeroCta {
                if st.hero_cta_idx == 0 {
                    if let Some(app) = rail.get(st.focus_idx.max(0) as usize).cloned() {
                        let k = app.key.clone();
                        guarded_launch_app(st, &k, "home_hero_cta", send_java);
                    }
                } else {
                    handle_context_menu(st, send_java);
                }
            } else if st.focus_zone == FocusZone::Content {
                if let Some(app) = rail.get(st.focus_idx.max(0) as usize).cloned() {
                    let k = app.key.clone();
                    guarded_launch_app(st, &k, "home_dock_tile", send_java);
                }
            }
        }
        NavTab::Apps => {
            if st.focus_zone == FocusZone::Content {
                let grid = filter_apps_grid(&st.apps, st.app_filter);
                if let Some(app) = grid.get(st.focus_idx.max(0) as usize).cloned() {
                    let k = app.key.clone();
                    guarded_launch_app(st, &k, "apps_grid_tile", send_java);
                }
            }
        }
        NavTab::Inputs => {
            let vis: Vec<_> = st.inputs.iter().filter(|x| !x.hidden).collect();
            if let Some(inp) = vis.get(st.focus_idx.max(0) as usize) {
                if st.focus_zone == FocusZone::Actions && st.hero_cta_idx == 1 {
                    send_java("prompt_text", "rename_input", &format!("Rename {}|{}|0", inp.label, inp.label));
                } else {
                    send_java("input_switch", &inp.key, "");
                }
            }
        }
        NavTab::Widgets => {
            if let Some(w) = st.widgets.get(st.focus_idx.max(0) as usize).cloned() {
                if w.id == "cleanup" {
                    send_java("cc_clean_ram", "", "");
                } else if w.id == "weather" {
                    open_modal(st, Modal::Weather, send_java);
                } else {
                    let notes_vec: Vec<_> = st.cfg.notes.iter().map(|n| (n.text.clone(), n.done)).collect();
                    let ev_vec: Vec<_> = st.cfg.local_events.iter().chain(st.ical_events.iter()).map(|e| (e.title.clone(), e.dt_start.clone())).collect();
                    st.detail = crate::net::dashboard::build_detail_payload(&w.id, &st.dash_snap, &notes_vec, &ev_vec);
                    open_modal(st, Modal::Detail, send_java);
                }
            }
        }
        NavTab::Settings => {
            if !st.settings_in_rows {
                st.settings_in_rows = true;
                st.settings_row_idx = 0;
            } else {
                let r_idx = st.settings_row_idx as usize;
                let key = ui.global::<Store>().get_settings_rows().row_data(r_idx).map(|r| r.key.to_string());
                if let Some(k) = key {
                    execute_settings_row(&k, st, send_java);
                    rebuild_settings_rows(ui, st);
                }
            }
        }
    }
}

fn activate_control_center(st: &mut RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    match st.cc_focus_idx {
        0 => {
            st.cc_show_wifi_panel = !st.cc_show_wifi_panel;
            st.cc_show_bt_panel = false;
            if st.cc_show_wifi_panel {
                // P2: ONLY triggered on explicit user tap inside Control Center!
                send_java("cc_wifi_scan", "", "");
            }
        }
        1 => {
            st.cc_show_bt_panel = !st.cc_show_bt_panel;
            st.cc_show_wifi_panel = false;
            if st.cc_show_bt_panel {
                send_java("cc_bt_scan", "", "");
            }
        }
        2 => {
            st.cfg.caffeine_on = !st.cfg.caffeine_on;
            st.cfg.save(&st.files_dir);
            send_java("cc_caffeine_toggle", if st.cfg.caffeine_on { "1" } else { "0" }, "");
        }
        3 => send_java("cc_clean_ram", "", ""),
        4 => {
            st.cfg.liquid_glass_blur = !st.cfg.liquid_glass_blur;
            st.cfg.save(&st.files_dir);
        }
        5 => {
            close_modal(st, send_java);
            switch_tab(st, NavTab::Inputs);
        }
        _ => send_java("cc_power_off", "", ""),
    }
}
