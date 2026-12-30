//! FerroDeck v3.0 — Rust-First GPU-Accelerated Android TV & Low-RAM STB Launcher.
//!
//! Enforces:
//! - P1: Onboarding unmounts Home shell completely + modal FocusScope trap + hard `launch_app` guard.
//! - P2: Event-driven ConnectivityManager Wi-Fi state (zero polling, zero Location-OFF errors).
//! - P3: Zero startup audio/media extractor probing.
//! - Demand-driven 60 Hz Slint tick loop (`0.0%` idle CPU when animations rest).
//! - 900 MB RAM budget: 720p RGB565 heroes, 160px icons, 120 ms swap debounce, LRU cache.

mod adb;
mod anim;
mod debloater;
mod input;
mod jni_bridge;
mod models;
mod net;
mod nav;
mod signage;
mod state;
mod settings_menu;
mod tex_cache;

use crate::input::{PointerKind, RawInputEvent, RawPointerEvent};
use crate::jni_bridge::send_to_java;
use crate::models::{
    AppEntryJson, BtDevJson, CcStateJson, FocusZone, InputJson, Modal, NavTab, RecentJson,
    RuntimeState, StateSyncPayload, UpdateResultJson, WifiNetJson,
};
use crate::nav::{close_modal, complete_onboarding, guarded_launch_app, handle_raw_key, open_modal, switch_tab};
use crate::settings_menu::{execute_settings_row, rebuild_settings_rows};
use crate::state::apps::{apply_input_overrides, apply_overrides, filter_apps_grid, filter_home_rail, AppFilter, HomeCat};
use crate::state::read_system_telemetry;
use crate::tex_cache::{downscale_rgba_icon, procedural_obsidian_hero};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

slint::include_modules!();

pub enum UiEvent {
    OpenTarget(String, String),
    OnPause,
    Key(RawInputEvent),
    Pointer(RawPointerEvent),
    VoiceText { text: String, is_final: bool, listening: bool, level: f32 },
    Apps(Vec<AppEntryJson>),
    StateSync(StateSyncPayload),
    NetworkState { wifi_enabled: bool, wifi_connected: bool, has_ethernet: bool, label: String, bars: i32 },
    VolumeChanged { val: i32, max_val: i32, muted: bool, output: String, show_osd: bool },
    ControlCenter { cc: CcStateJson, wifi: Vec<WifiNetJson>, bt: Vec<BtDevJson> },
    Inputs(Vec<InputJson>),
    Recents(Vec<RecentJson>),
    IconBytes { key: String, bytes: Vec<u8> },
    IconPixels { key: String, w: u32, h: u32, bytes: Vec<u8> },
    TextPromptResult { purpose: String, value: String },
    Toast(String),
    WeatherFetched(net::weather::WeatherCache),
    DashboardFetched(net::dashboard::DashboardSnapshot),
    SearchFetched(String, Vec<models::SearchTitleJson>, Option<(String, String)>),
    UpdateFetched(UpdateResultJson),
    AdbResult(bool, String),
    DebloatResult(Vec<String>, String),
    IcalFetched(Vec<state::calendar_notes::CalEvent>),
}

struct UiContext {
    ui: slint::Weak<MainWindow>,
    state: RuntimeState,
    anim_timer: Timer,
    toast_timer: Timer,
}

thread_local! {
    static UI_CTX: RefCell<Option<UiContext>> = const { RefCell::new(None) };
}

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Debug)
            .with_tag("Ferrodeck"),
    );

    if let Err(e) = slint::android::init(app) {
        log::error!("Failed to initialize Slint Android backend: {e:?}");
        return;
    }

    let ui = match MainWindow::new() {
        Ok(w) => w,
        Err(e) => {
            log::error!("Failed to create MainWindow: {e:?}");
            return;
        }
    };

    init_ui_context(&ui);
    send_to_java("init_sync", "", "");

    if let Err(e) = ui.run() {
        log::error!("Slint run loop exited with error: {e:?}");
    }
}

pub fn init_ui_context(ui: &MainWindow) {
    let weak = ui.as_weak();
    let mut initial = RuntimeState::default();
    let hero = procedural_obsidian_hero(640, 360, 0);
    let hero_img = Image::from_rgba8(hero.to_slint_buffer());
    initial.tex_cache.heroes.insert("obsidian_0".into(), hero);

    UI_CTX.with(|cell| {
        *cell.borrow_mut() = Some(UiContext {
            ui: weak.clone(),
            state: initial,
            anim_timer: Timer::default(),
            toast_timer: Timer::default(),
        });
    });

    ui.global::<Store>().set_bg_image(hero_img);
    ui.global::<Store>().on_dispatch(move |cmd, arg1, arg2| {
        handle_store_dispatch(cmd.as_str(), arg1.as_str(), arg2.as_str());
    });

    UI_CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            if let Some(u) = ctx.ui.upgrade() {
                sync_all_to_store(&u, &ctx.state);
                rebuild_settings_rows(&u, &ctx.state);
            }
        }
    });
}

/// Start the demand-driven 60 Hz Slint Timer only while `anim.is_active()`.
/// Stops completely at rest for 0.0% idle CPU.
fn ensure_anim_loop(ctx: &UiContext) {
    if !ctx.state.anim.is_active() {
        ctx.anim_timer.stop();
        return;
    }
    if ctx.anim_timer.running() {
        return;
    }
    ctx.anim_timer.start(TimerMode::Repeated, Duration::from_millis(16), || {
        UI_CTX.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(ctx) = borrow.as_mut() else { return; };
            let Some(ui) = ctx.ui.upgrade() else {
                ctx.anim_timer.stop();
                return;
            };
            let now = Instant::now();
            let dt = now.duration_since(ctx.state.last_tick).as_secs_f32();
            ctx.state.last_tick = now;

            let (snap, hero_fired) = ctx.state.anim.step(dt);
            let store = ui.global::<Store>();
            store.set_anim_card_scale(snap.card.scale);
            store.set_anim_card_y(snap.card.y_lift);
            store.set_anim_card_rim(snap.card.rim_alpha);
            store.set_anim_card_dot(snap.card.red_dot_alpha);
            store.set_anim_nav_pill_x(snap.nav_pill_x);
            store.set_anim_shelf_x(snap.shelf_scroll_x);
            store.set_anim_drawer_x(snap.drawer.slide_x);
            store.set_anim_drawer_dim(snap.drawer.backdrop_dim);
            store.set_anim_drawer_fade(snap.drawer.inner_fade);
            store.set_anim_search_t(snap.search_t);
            store.set_anim_modal_t(snap.modal_t);
            store.set_anim_vol_osd_t(snap.volume_osd_t);
            store.set_anim_hero_fade(snap.hero_fade_t);
            store.set_voice_phase(snap.voice_phase);

            // Track FPS only when HUD enabled
            if ctx.state.cfg.show_fps_hud {
                ctx.state.fps_frames += 1;
                let elapsed = ctx.state.fps_window_start.elapsed().as_secs_f32();
                if elapsed >= 1.0 {
                    ctx.state.fps = (ctx.state.fps_frames as f32 / elapsed).round() as i32;
                    ctx.state.fps_frames = 0;
                    ctx.state.fps_window_start = now;
                    store.set_fps_value(ctx.state.fps);
                }
            }

            if hero_fired {
                apply_settled_hero(&ui, &mut ctx.state);
            }

            if !snap.still_active {
                ctx.anim_timer.stop();
            }
        });
    });
}

fn handle_store_dispatch(cmd: &str, arg1: &str, arg2: &str) {
    UI_CTX.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(ctx) = borrow.as_mut() else { return; };
        let Some(ui) = ctx.ui.upgrade() else { return; };
        let st = &mut ctx.state;

        match cmd {
            "setup_next" => {
                if st.setup_step < 3 {
                    st.setup_step += 1;
                } else {
                    complete_onboarding(st, &send_to_java);
                }
            }
            "setup_back" => {
                st.setup_step = (st.setup_step - 1).max(0);
            }
            "setup_complete" => complete_onboarding(st, &send_to_java),
            "switch_tab" => {
                if !st.show_onboarding {
                    close_modal(st, &send_to_java);
                    if let Ok(idx) = arg1.parse::<i32>() {
                        switch_tab(st, NavTab::from_i32(idx));
                        if st.active_tab == NavTab::Settings {
                            rebuild_settings_rows(&ui, st);
                        }
                    }
                }
            }
            "set_home_cat" => {
                st.home_cat = HomeCat::from_str(arg1);
                st.focus_idx = 0;
                st.anim.set_shelf_scroll(0.0);
                st.anim.pulse_card_focus();
                st.anim.schedule_hero_swap();
            }
            "set_app_filter" => {
                st.app_filter = AppFilter::from_str(arg1);
                st.focus_idx = 0;
                st.anim.pulse_card_focus();
            }
            "launch_app" => guarded_launch_app(st, arg1, if arg2.is_empty() { "ui_click" } else { arg2 }, &send_to_java),
            "open_app_menu" => {
                if !st.show_onboarding {
                    if let Some(a) = st.apps.iter().find(|x| x.key == arg1 || x.pkg == arg1).cloned() {
                        st.menu_app_key = a.key;
                        st.menu_app_label = a.label;
                        st.menu_app_pkg = a.pkg;
                        st.menu_app_pinned = a.pinned;
                        st.menu_app_hidden = a.hidden;
                        open_modal(st, Modal::AppMenu, &send_to_java);
                    }
                }
            }
            "app_menu_action" => {
                let key = st.menu_app_key.clone();
                let pkg = st.menu_app_pkg.clone();
                match arg1 {
                    "launch" => {
                        close_modal(st, &send_to_java);
                        guarded_launch_app(st, &key, "app_menu_click", &send_to_java);
                    }
                    "pin" => {
                        if !st.cfg.pinned_keys.remove(&key) {
                            st.cfg.pinned_keys.insert(key);
                        }
                        apply_overrides(&mut st.apps, &st.cfg);
                        st.cfg.save(&st.files_dir);
                        close_modal(st, &send_to_java);
                    }
                    "hide" => {
                        if !st.cfg.hidden_keys.remove(&key) {
                            st.cfg.hidden_keys.insert(key);
                        }
                        apply_overrides(&mut st.apps, &st.cfg);
                        st.cfg.save(&st.files_dir);
                        close_modal(st, &send_to_java);
                    }
                    "rename" => send_to_java("prompt_text", "rename_app", &format!("Rename {}|{}|0", st.menu_app_label, st.menu_app_label)),
                    "clear_cache" => send_to_java("app_action", &pkg, "clear_cache"),
                    "force_stop" => send_to_java("app_action", &pkg, "force_stop"),
                    "info" => send_to_java("app_action", &pkg, "info"),
                    _ => {}
                }
            }
            "open_control_center" => {
                if st.active_modal == Modal::ControlCenter {
                    close_modal(st, &send_to_java);
                } else {
                    open_modal(st, Modal::ControlCenter, &send_to_java);
                }
            }
            "cc_toggle_wifi_panel" => {
                st.cc_show_wifi_panel = !st.cc_show_wifi_panel;
                st.cc_show_bt_panel = false;
                if st.cc_show_wifi_panel {
                    // P2: explicit user action only
                    send_to_java("cc_wifi_scan", "", "");
                }
            }
            "cc_toggle_bt_panel" => {
                st.cc_show_bt_panel = !st.cc_show_bt_panel;
                st.cc_show_wifi_panel = false;
                if st.cc_show_bt_panel {
                    send_to_java("cc_bt_scan", "", "");
                }
            }
            "cc_toggle_transparency" => {
                st.cfg.liquid_glass_blur = !st.cfg.liquid_glass_blur;
                st.cfg.save(&st.files_dir);
            }
            "cc_toggle_caffeine" => {
                st.cfg.caffeine_on = !st.cfg.caffeine_on;
                st.cfg.save(&st.files_dir);
                send_to_java("cc_caffeine_toggle", if st.cfg.caffeine_on { "1" } else { "0" }, "");
            }
            "cc_vol_set" => {
                send_to_java("cc_vol_set", arg1, "");
                st.anim.trigger_volume_osd();
            }
            "open_search" => open_modal(st, Modal::Search, &send_to_java),
            "search_submit" => {
                let q = arg1.trim().to_string();
                st.search.query = q.clone();
                if !q.is_empty() {
                    run_search_async(st, q);
                }
            }
            "open_voice" => {
                send_to_java("open_voice", "", "");
                st.anim.set_voice_listening(true);
            }
            "stop_voice" => {
                send_to_java("stop_voice", "", "");
                st.anim.set_voice_listening(false);
            }
            "open_profiles" => open_modal(st, Modal::Profiles, &send_to_java),
            "profile_switch" => {
                st.cfg.active_profile_id = arg1.to_string();
                st.cfg.save(&st.files_dir);
                close_modal(st, &send_to_java);
            }
            "profile_add" => send_to_java("prompt_text", "new_profile", "New Profile Name||0"),
            "dismiss_modal" => close_modal(st, &send_to_java),
            "open_widget" => {
                if arg1 == "cleanup" {
                    send_to_java("cc_clean_ram", "", "");
                } else if arg1 == "weather" {
                    open_modal(st, Modal::Weather, &send_to_java);
                } else {
                    let notes_v: Vec<_> = st.cfg.notes.iter().map(|n| (n.text.clone(), n.done)).collect();
                    let ev_v: Vec<_> = st.cfg.local_events.iter().chain(st.ical_events.iter()).map(|e| (e.title.clone(), e.dt_start.clone())).collect();
                    st.detail = net::dashboard::build_detail_payload(arg1, &st.dash_snap, &notes_v, &ev_v);
                    open_modal(st, Modal::Detail, &send_to_java);
                }
            }
            "settings_select_cat" => {
                if let Ok(idx) = arg1.parse::<i32>() {
                    st.settings_cat_idx = idx.clamp(0, 8);
                    st.settings_in_rows = false;
                    st.settings_row_idx = 0;
                    rebuild_settings_rows(&ui, st);
                }
            }
            "settings_row_click" => {
                if let Ok(ridx) = arg2.parse::<i32>() {
                    st.settings_in_rows = true;
                    st.settings_row_idx = ridx;
                }
                execute_settings_row(arg1, st, &send_to_java);
                rebuild_settings_rows(&ui, st);
            }
            "set_spring_stiffness" => {
                if let Ok(k) = arg1.parse::<f32>() {
                    st.cfg.spring_stiffness = k.clamp(140.0, 420.0);
                    st.anim.set_spring_speed(st.cfg.spring_stiffness);
                    st.cfg.save(&st.files_dir);
                    rebuild_settings_rows(&ui, st);
                }
            }
            "set_clock_style" => {
                st.cfg.clock_style = arg1.to_string();
                st.cfg.save(&st.files_dir);
                rebuild_settings_rows(&ui, st);
            }
            "hover_tile" => {
                if let Ok(idx) = arg1.parse::<i32>() {
                    if st.focus_idx != idx {
                        st.focus_zone = FocusZone::Content;
                        st.focus_idx = idx;
                        st.anim.pulse_card_focus();
                        if st.active_tab == NavTab::Home {
                            st.anim.schedule_hero_swap();
                        }
                    }
                }
            }
            "scroll_shelf" => {
                if let Ok(dx) = arg1.parse::<f32>() {
                    let next = (st.anim.shelf_scroll_x.target + dx).max(0.0);
                    st.anim.set_shelf_scroll(next);
                }
            }
            "input_switch" => send_to_java("input_switch", arg1, ""),
            "input_rename" => send_to_java("prompt_text", "rename_input", &format!("Rename Input|{arg1}|0")),
            _ => send_to_java(cmd, arg1, arg2),
        }

        sync_all_to_store(&ui, st);
        ensure_anim_loop(ctx);
    });
}

pub fn on_ui_event(ev: UiEvent) {
    UI_CTX.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(ctx) = borrow.as_mut() else { return; };
        let Some(ui) = ctx.ui.upgrade() else { return; };
        let st = &mut ctx.state;

        match ev {
            UiEvent::OpenTarget(tgt, _arg) => {
                if !st.show_onboarding {
                    match tgt.as_str() {
                        "control_center" => open_modal(st, Modal::ControlCenter, &send_to_java),
                        "search" => open_modal(st, Modal::Search, &send_to_java),
                        "inputs" => switch_tab(st, NavTab::Inputs),
                        "settings" => {
                            switch_tab(st, NavTab::Settings);
                            rebuild_settings_rows(&ui, st);
                        }
                        "recents" => open_modal(st, Modal::Recents, &send_to_java),
                        "profiles" => open_modal(st, Modal::Profiles, &send_to_java),
                        "widgets" => switch_tab(st, NavTab::Widgets),
                        _ => {}
                    }
                }
            }
            UiEvent::OnPause => {
                st.anim.set_voice_listening(false);
            }
            UiEvent::Key(k) => {
                handle_raw_key(&ui, st, k, &send_to_java);
            }
            UiEvent::Pointer(p) => {
                let mode = input::detect_input_mode(p.source_flags, p.vendor_id, 0, st.input_mode);
                st.input_mode = mode;
                if p.kind == PointerKind::Scroll && st.active_modal == Modal::None && st.active_tab == NavTab::Home {
                    st.anim.set_shelf_scroll((st.anim.shelf_scroll_x.target + p.scroll_delta * 110.0).max(0.0));
                }
            }
            UiEvent::VoiceText { text, is_final, listening, level } => {
                st.anim.set_voice_listening(listening);
                let store = ui.global::<Store>();
                store.set_voice_listening(listening);
                store.set_voice_level(level.clamp(0.0, 1.0));
                store.set_voice_transcript(text.clone().into());
                if is_final && !text.trim().is_empty() {
                    handle_voice_command(st, &text);
                }
            }
            UiEvent::Apps(mut apps) => {
                apply_overrides(&mut apps, &st.cfg);
                st.apps = apps;
                apply_settled_hero(&ui, st);
            }
            UiEvent::StateSync(sync) => {
                let first = !st.synced_once;
                st.synced_once = true;
                if !sync.files_dir.is_empty() && first {
                    st.files_dir = PathBuf::from(&sync.files_dir);
                    st.cfg = state::PersistentConfig::load(&st.files_dir);
                    st.show_onboarding = !st.cfg.setup_done && !sync.setup_done;
                    st.anim.set_spring_speed(st.cfg.spring_stiffness);
                    st.button_mapper.load(&st.cfg.button_mappings, st.cfg.bm_home_fix, st.cfg.bm_vol_fix_mode);
                    send_to_java(
                        "set_input_guard",
                        if st.show_onboarding { "1" } else { "0" },
                        if st.active_modal != Modal::None { "1" } else { "0" },
                    );
                    refresh_weather_async(st);
                    refresh_dashboard_async(st);
                    probe_adb_async(st);
                    if !st.cfg.ical_url.is_empty() {
                        fetch_ical_async(&st.cfg.ical_url);
                    }
                }
                st.sys = sync;
                if st.active_tab == NavTab::Settings {
                    rebuild_settings_rows(&ui, st);
                }
            }
            UiEvent::NetworkState { wifi_enabled, wifi_connected, has_ethernet, label, bars } => {
                // P2: Pure event-driven ConnectivityManager update (zero polling!)
                st.sys.wifi_enabled = wifi_enabled;
                st.sys.wifi_connected = wifi_connected;
                st.sys.has_ethernet = has_ethernet;
                st.sys.wifi_status = label;
                st.sys.wifi_bars = bars;
            }
            UiEvent::VolumeChanged { val, max_val, muted, output, show_osd } => {
                st.sys.volume_val = val;
                st.sys.volume_max = max_val.max(1);
                st.sys.volume_muted = muted;
                if !output.is_empty() {
                    st.sys.audio_output = output;
                }
                if show_osd {
                    st.anim.trigger_volume_osd();
                }
            }
            UiEvent::ControlCenter { cc, wifi, bt } => {
                st.wifi_nets = wifi;
                st.bt_devices = bt;
                st.cc_dnd_on = cc.dnd_on;
                st.cc_bt_discovering = cc.bt_discovering;
                st.cc_notice = cc.notice;
                st.sys.bt_enabled = cc.bt_enabled;
                st.sys.bt_status = cc.bt_status;
                st.sys.sleep_text = cc.sleep_text;
                st.sys.caffeine_on = cc.caffeine_on;
                st.sys.volume_val = cc.volume_val;
                st.sys.volume_max = cc.volume_max.max(1);
                st.sys.volume_muted = cc.volume_muted;
                if !cc.audio_output.is_empty() {
                    st.sys.audio_output = cc.audio_output;
                }
            }
            UiEvent::Inputs(mut inputs) => {
                apply_input_overrides(&mut inputs, &st.cfg);
                st.inputs = inputs;
            }
            UiEvent::Recents(recents) => {
                st.recents = recents;
            }
            UiEvent::IconBytes { key, bytes } => {
                if let Ok(buf) = tex_cache::decode_icon_bytes(&bytes) {
                    st.icon_images.insert(key.clone(), Image::from_rgba8(buf.clone()));
                    st.tex_cache.icons.insert(key, buf);
                    if st.cfg.low_ram_900mb_mode {
                        st.tex_cache.evict_for_low_ram();
                    }
                }
            }
            UiEvent::IconPixels { key, w, h, bytes } => {
                if let Some(buf) = downscale_rgba_icon(&bytes, w, h) {
                    st.icon_images.insert(key.clone(), Image::from_rgba8(buf.clone()));
                    st.tex_cache.icons.insert(key, buf);
                }
            }
            UiEvent::TextPromptResult { purpose, value } => match purpose.as_str() {
                "search" => {
                    st.search.query = value.clone();
                    run_search_async(st, value);
                }
                "weather_city" => {
                    let q = value;
                    net::NET_POOL.spawn(move || {
                        if let Ok(places) = net::weather::search_city(&q) {
                            if let Some(p) = places.first() {
                                if let Ok(wc) = net::weather::fetch_forecast(p.lat, p.lon, &p.name, &p.country_code) {
                                    post_ui(UiEvent::WeatherFetched(wc));
                                }
                            }
                        }
                    });
                }
                "rename_app" => {
                    let k = st.menu_app_key.clone();
                    if !k.is_empty() && !value.trim().is_empty() {
                        st.cfg.renamed_apps.insert(k, value.trim().to_string());
                        apply_overrides(&mut st.apps, &st.cfg);
                        st.cfg.save(&st.files_dir);
                    }
                }
                "rename_input" => {
                    let vis: Vec<_> = st.inputs.iter().filter(|x| !x.hidden).collect();
                    if let Some(inp) = vis.get(st.focus_idx.max(0) as usize) {
                        let k = inp.key.clone();
                        if !value.trim().is_empty() {
                            st.cfg.renamed_inputs.insert(k, value.trim().to_string());
                            apply_input_overrides(&mut st.inputs, &st.cfg);
                            st.cfg.save(&st.files_dir);
                        }
                    }
                }
                "new_profile" => {
                    let _ = state::profiles::add_profile(&mut st.cfg.profiles, &value);
                    st.cfg.save(&st.files_dir);
                }
                _ => {}
            },
            UiEvent::Toast(msg) => {
                show_toast(&ui, &ctx.toast_timer, &msg);
            }
            UiEvent::WeatherFetched(wc) => {
                st.cfg.weather_city = wc.place.clone();
                st.cfg.weather_country = wc.country_code.clone();
                st.cfg.weather_lat = wc.lat;
                st.cfg.weather_lon = wc.lon;
                st.weather_payload = wc.to_payload(st.cfg.weather_fahrenheit);
                st.weather_cache = Some(wc);
                rebuild_widgets(st);
            }
            UiEvent::DashboardFetched(snap) => {
                st.dash_snap = snap;
                rebuild_widgets(st);
            }
            UiEvent::SearchFetched(q, titles, quick) => {
                st.search.query = q.clone();
                let lq = q.to_ascii_lowercase();
                st.search.apps = st
                    .apps
                    .iter()
                    .filter(|a| !a.hidden && a.label.to_ascii_lowercase().contains(&lq))
                    .take(6)
                    .map(|a| models::SearchAppJson {
                        key: a.key.clone(),
                        pkg: a.pkg.clone(),
                        label: a.label.clone(),
                    })
                    .collect();
                if let Some((qt, qb)) = quick {
                    st.search.quick_title = qt;
                    st.search.quick_meta = "QUICK ANSWER".into();
                    st.search.quick_body = qb;
                    st.search.quick_action_label.clear();
                } else if let Some(first) = titles.first() {
                    let off = first.offers.first();
                    st.search.quick_title = if first.year.is_empty() {
                        first.title.clone()
                    } else {
                        format!("{} ({})", first.title, first.year)
                    };
                    st.search.quick_meta = format!("{} · {} ★", first.kind, first.rating);
                    st.search.quick_body = first.overview.clone();
                    st.search.quick_action_label = off.map(|o| format!("Watch on {}", o.service)).unwrap_or_default();
                    st.search.quick_pkg = off.map(|o| o.pkg.clone()).unwrap_or_default();
                    st.search.quick_link = off.map(|o| if !o.deeplink.is_empty() { o.deeplink.clone() } else { o.web.clone() }).unwrap_or_default();
                }
                st.search.titles = titles;
            }
            UiEvent::UpdateFetched(res) => {
                st.latest_update_url = res.download_url.clone();
                st.latest_update_ver = res.latest.clone();
                st.update_status = if !res.success {
                    res.error
                } else if res.available {
                    format!("Update v{} ready", res.latest)
                } else {
                    format!("Up to date (v{})", res.current)
                };
                if st.active_tab == NavTab::Settings {
                    rebuild_settings_rows(&ui, st);
                }
            }
            UiEvent::AdbResult(ok, msg) => {
                st.adb_connected = ok;
                st.adb_status_label = msg;
                if st.active_tab == NavTab::Settings {
                    rebuild_settings_rows(&ui, st);
                }
            }
            UiEvent::DebloatResult(dis, msg) => {
                for p in dis {
                    if !st.cfg.disabled_debloat_pkgs.contains(&p) {
                        st.cfg.disabled_debloat_pkgs.push(p);
                    }
                }
                st.cfg.save(&st.files_dir);
                show_toast(&ui, &ctx.toast_timer, &msg);
                if st.active_tab == NavTab::Settings {
                    rebuild_settings_rows(&ui, st);
                }
            }
            UiEvent::IcalFetched(evs) => {
                st.ical_events = evs;
                rebuild_widgets(st);
            }
        }

        sync_all_to_store(&ui, st);
        ensure_anim_loop(ctx);
    });
}

fn post_ui(ev: UiEvent) {
    let _ = slint::invoke_from_event_loop(move || on_ui_event(ev));
}

fn show_toast(ui: &MainWindow, timer: &Timer, msg: &str) {
    let store = ui.global::<Store>();
    store.set_toast_text(msg.into());
    let weak = ui.as_weak();
    timer.start(TimerMode::SingleShot, Duration::from_secs(3), move || {
        if let Some(u) = weak.upgrade() {
            u.global::<Store>().set_toast_text("".into());
        }
    });
}

fn apply_settled_hero(ui: &MainWindow, st: &mut RuntimeState) {
    let rail = filter_home_rail(&st.apps, st.home_cat, &st.cfg);
    if let Some(app) = rail.get(st.focus_idx.max(0) as usize) {
        st.active_hero_title = app.label.clone();
        st.active_hero_badge = match st.home_cat {
            HomeCat::Pinned => "PINNED APP".into(),
            HomeCat::Media => "MEDIA STREAMING".into(),
            _ => "READY TO LAUNCH".into(),
        };
        st.active_hero_meta = format!("{} · {}", app.category.to_uppercase(), st.sys.resolution_label);
        st.active_hero_desc = format!("Open {} or manage pin, hide, rename, cache, and force stop options.", app.label);
        st.active_hero_is_media = false;
        let seed = (app.pkg.bytes().fold(0u8, |a, b| a.wrapping_add(b))) % 4;
        let cache_key = format!("obsidian_{seed}");
        let hero_img = if let Some(frame) = st.tex_cache.heroes.get(&cache_key) {
            Image::from_rgba8(frame.to_slint_buffer())
        } else {
            let frame = procedural_obsidian_hero(640, 360, seed);
            let img = Image::from_rgba8(frame.to_slint_buffer());
            st.tex_cache.heroes.insert(cache_key, frame);
            img
        };
        ui.global::<Store>().set_bg_image(hero_img);
        st.anim.begin_hero_crossfade();
    }
}

fn rebuild_widgets(st: &mut RuntimeState) {
    let tel = read_system_telemetry();
    let enabled: Vec<String> = st
        .cfg
        .widget_order
        .iter()
        .filter(|id| !st.cfg.disabled_widgets.contains(*id))
        .cloned()
        .collect();
    let next_ev = st
        .cfg
        .local_events
        .first()
        .or_else(|| st.ical_events.first())
        .map(|e| e.title.as_str())
        .unwrap_or("");
    st.widgets = net::dashboard::build_widget_cards(
        &st.dash_snap,
        &st.weather_payload.temp,
        &st.weather_payload.place,
        &st.weather_payload.desc,
        tel.ram_used_mb,
        tel.ram_total_mb,
        tel.cpu_pct,
        tel.temp_c,
        st.fps,
        st.cfg.notes.len(),
        next_ev,
        st.sys.local_hour,
        st.sys.local_min,
        &enabled,
    );
}

fn sync_all_to_store(ui: &MainWindow, st: &RuntimeState) {
    let store = ui.global::<Store>();
    let tel = read_system_telemetry();

    store.set_show_onboarding(st.show_onboarding);
    store.set_setup_step(st.setup_step);
    store.set_active_tab(st.active_tab as i32);
    store.set_active_modal(st.active_modal.as_str().into());
    store.set_focus_zone(st.focus_zone as i32);
    store.set_focus_idx(st.focus_idx);
    store.set_top_nav_idx(st.top_nav_idx);
    store.set_hero_cta_idx(st.hero_cta_idx);
    store.set_home_cat(st.home_cat.as_str().into());
    store.set_app_filter(st.app_filter.as_str().into());
    store.set_modal_focus_idx(st.modal_focus_idx);
    store.set_cc_focus_idx(st.cc_focus_idx);
    store.set_cc_show_wifi(st.cc_show_wifi_panel);
    store.set_cc_show_bt(st.cc_show_bt_panel);

    // Live hardware/state telemetry (ZERO hardcoded values!)
    store.set_time_text(st.sys.time_text.clone().into());
    store.set_date_text(st.sys.date_text.clone().into());
    store.set_resolution_text(st.sys.resolution_label.clone().into());
    store.set_wifi_status(st.sys.wifi_status.clone().into());
    store.set_wifi_enabled(st.sys.wifi_enabled);
    store.set_wifi_connected(st.sys.wifi_connected);
    store.set_has_ethernet(st.sys.has_ethernet);
    store.set_bt_enabled(st.sys.bt_enabled);
    store.set_bt_status(st.sys.bt_status.clone().into());
    store.set_caffeine_on(st.cfg.caffeine_on || st.sys.caffeine_on);
    store.set_glass_blur_on(st.cfg.liquid_glass_blur && !st.cfg.low_ram_900mb_mode);
    store.set_low_ram_mode(st.cfg.low_ram_900mb_mode);
    store.set_show_fps_hud(st.cfg.show_fps_hud);
    store.set_fps_value(st.fps);
    store.set_spring_stiffness(st.cfg.spring_stiffness);
    store.set_clock_style(st.cfg.clock_style.clone().into());
    store.set_ram_used_mb(tel.ram_used_mb as i32);
    store.set_ram_total_mb(tel.ram_total_mb as i32);
    store.set_ram_pct(tel.ram_pct);
    store.set_rss_mb(tel.rss_mb as i32);
    store.set_vol_val(st.sys.volume_val);
    store.set_vol_max(st.sys.volume_max.max(1));
    store.set_vol_muted(st.sys.volume_muted);
    store.set_audio_output(st.sys.audio_output.clone().into());
    store.set_cc_notice(st.cc_notice.clone().into());
    store.set_sleep_text(st.sys.sleep_text.clone().into());
    store.set_version_text(format!("v{}", env!("CARGO_PKG_VERSION")).into());

    // Weather
    store.set_weather_temp(if st.weather_payload.temp.is_empty() { "--°".into() } else { st.weather_payload.temp.clone().into() });
    store.set_weather_city(st.weather_payload.place.clone().into());
    store.set_weather_desc(st.weather_payload.desc.clone().into());
    store.set_wx_high_low(st.weather_payload.high_low.clone().into());

    // Hero editorial block
    store.set_hero_title(st.active_hero_title.clone().into());
    store.set_hero_badge(st.active_hero_badge.clone().into());
    store.set_hero_meta(st.active_hero_meta.clone().into());
    store.set_hero_desc(st.active_hero_desc.clone().into());
    store.set_hero_is_media(st.active_hero_is_media);

    // Adaptive bottom hint bar
    let hints = st.input_mode.hints();
    store.set_hint_nav(hints.nav.into());
    store.set_hint_ok(hints.ok.into());
    store.set_hint_menu(hints.menu.into());
    store.set_hint_back(hints.back.into());
    store.set_hint_control(hints.control.into());
    store.set_adaptive_hints(st.cfg.adaptive_remote_hints);

    // App models
    let to_item = |a: &AppEntryJson| AppItem {
        key: a.key.clone().into(),
        pkg: a.pkg.clone().into(),
        label: a.label.clone().into(),
        category: a.category.clone().into(),
        icon: st.icon_images.get(&a.key).cloned().unwrap_or_default(),
        pinned: a.pinned,
        hidden: a.hidden,
    };
    let rail: Vec<AppItem> = filter_home_rail(&st.apps, st.home_cat, &st.cfg)
        .into_iter()
        .map(to_item)
        .collect();
    store.set_home_rail(ModelRc::from(Rc::new(VecModel::from(rail))));

    let grid: Vec<AppItem> = filter_apps_grid(&st.apps, st.app_filter)
        .into_iter()
        .map(to_item)
        .collect();
    store.set_apps_grid(ModelRc::from(Rc::new(VecModel::from(grid))));

    // Inputs
    let inp_items: Vec<InputDeviceItem> = st
        .inputs
        .iter()
        .filter(|i| !i.hidden)
        .map(|i| InputDeviceItem {
            key: i.key.clone().into(),
            label: i.label.clone().into(),
            kind: i.kind.clone().into(),
            connected: i.connected,
            signal_spec: i.signal_spec.clone().into(),
            cec_enabled: i.cec_enabled,
        })
        .collect();
    store.set_tv_inputs(ModelRc::from(Rc::new(VecModel::from(inp_items))));

    // Widgets
    let w_items: Vec<WidgetCard> = st
        .widgets
        .iter()
        .map(|w| WidgetCard {
            id: w.id.clone().into(),
            header: w.header.clone().into(),
            badge: w.badge.clone().into(),
            title: w.title.clone().into(),
            line1: w.line1.clone().into(),
            line2: w.line2.clone().into(),
            accent: models::parse_hex_color(&w.accent, 0xD71921),
        })
        .collect();
    store.set_widgets(ModelRc::from(Rc::new(VecModel::from(w_items))));

    // Profiles
    let p_items: Vec<ProfileItem> = st
        .cfg
        .profiles
        .iter()
        .map(|p| ProfileItem {
            id: p.id.clone().into(),
            name: p.name.clone().into(),
            glyph: p.glyph.clone().into(),
            locked: p.is_locked(),
            active: st.cfg.active_profile_id == p.id,
        })
        .collect();
    store.set_profiles(ModelRc::from(Rc::new(VecModel::from(p_items))));

    // Control center lists
    let w_nets: Vec<WifiNetItem> = st
        .wifi_nets
        .iter()
        .map(|n| WifiNetItem {
            ssid: n.ssid.clone().into(),
            security: n.security.clone().into(),
            connected: n.connected,
            saved: n.saved,
            secured: n.secured,
            bars: n.bars,
        })
        .collect();
    store.set_wifi_nets(ModelRc::from(Rc::new(VecModel::from(w_nets))));

    let b_devs: Vec<BtDeviceItem> = st
        .bt_devices
        .iter()
        .map(|b| BtDeviceItem {
            address: b.address.clone().into(),
            name: b.name.clone().into(),
            status: b.status.clone().into(),
            kind: b.kind.clone().into(),
            paired: b.paired,
            connected: b.connected,
        })
        .collect();
    store.set_bt_devices(ModelRc::from(Rc::new(VecModel::from(b_devs))));

    // Search
    store.set_search_query(st.search.query.clone().into());
    store.set_search_quick_title(st.search.quick_title.clone().into());
    store.set_search_quick_meta(st.search.quick_meta.clone().into());
    store.set_search_quick_body(st.search.quick_body.clone().into());
    store.set_search_quick_action(st.search.quick_action_label.clone().into());
    let s_titles: Vec<SearchTitleItem> = st
        .search
        .titles
        .iter()
        .map(|t| {
            let off = t.offers.first();
            SearchTitleItem {
                title: t.title.clone().into(),
                kind: t.kind.clone().into(),
                year: t.year.clone().into(),
                rating: t.rating.clone().into(),
                badge: off.map(|o| o.service.to_uppercase()).unwrap_or_default().into(),
                offer_pkg: off.map(|o| o.pkg.clone()).unwrap_or_default().into(),
                offer_link: off.map(|o| o.deeplink.clone()).unwrap_or_default().into(),
            }
        })
        .collect();
    store.set_search_titles(ModelRc::from(Rc::new(VecModel::from(s_titles))));

    // App context menu state
    store.set_menu_app_label(st.menu_app_label.clone().into());
    store.set_menu_app_pinned(st.menu_app_pinned);
    store.set_menu_app_hidden(st.menu_app_hidden);

    // Detail modal
    store.set_detail_title(st.detail.title.clone().into());
    let d_rows: Vec<DetailRow> = st
        .detail
        .rows
        .iter()
        .map(|r| DetailRow {
            title: r.title.clone().into(),
            sub: r.sub.clone().into(),
            tag: r.tag.clone().into(),
            action: r.action.clone().into(),
        })
        .collect();
    store.set_detail_rows(ModelRc::from(Rc::new(VecModel::from(d_rows))));
}

fn handle_voice_command(st: &mut RuntimeState, text: &str) {
    match net::qa::parse_intent(text) {
        net::qa::VoiceIntent::OpenScreen(s) => match s.as_str() {
            "control_center" => open_modal(st, Modal::ControlCenter, &send_to_java),
            "settings" => switch_tab(st, NavTab::Settings),
            "inputs" => switch_tab(st, NavTab::Inputs),
            "widgets" => switch_tab(st, NavTab::Widgets),
            _ => {}
        },
        net::qa::VoiceIntent::LaunchQuery(q) => {
            if let Some(a) = st.apps.iter().find(|a| a.label.to_ascii_lowercase().contains(&q)).cloned() {
                guarded_launch_app(st, &a.key, "voice_command", &send_to_java);
            }
        }
        net::qa::VoiceIntent::SearchMedia(q) => {
            open_modal(st, Modal::Search, &send_to_java);
            run_search_async(st, q);
        }
        net::qa::VoiceIntent::CleanRam => send_to_java("cc_clean_ram", "", ""),
        net::qa::VoiceIntent::Mute => send_to_java("cc_vol_mute", "", ""),
        net::qa::VoiceIntent::VolumeUp => {
            send_to_java("cc_vol_set", &(st.sys.volume_val + 1).to_string(), "");
            st.anim.trigger_volume_osd();
        }
        net::qa::VoiceIntent::VolumeDown => {
            send_to_java("cc_vol_set", &(st.sys.volume_val - 1).max(0).to_string(), "");
            st.anim.trigger_volume_osd();
        }
        net::qa::VoiceIntent::ToggleWifi => send_to_java("cc_wifi_toggle", "", ""),
        net::qa::VoiceIntent::ToggleBluetooth => send_to_java("cc_bt_toggle", "", ""),
        net::qa::VoiceIntent::SleepTv => send_to_java("cc_power_off", "", ""),
        net::qa::VoiceIntent::AnswerText(ans) => {
            send_to_java("tts_speak", &ans, "");
            st.search.quick_title = text.into();
            st.search.quick_body = ans;
            open_modal(st, Modal::Search, &send_to_java);
        }
        net::qa::VoiceIntent::AskWeb(q) => {
            open_modal(st, Modal::Search, &send_to_java);
            run_search_async(st, q);
        }
    }
}

pub fn refresh_weather_async(st: &RuntimeState) {
    let manual = st.cfg.weather_manual;
    let lat = st.cfg.weather_lat;
    let lon = st.cfg.weather_lon;
    let city = st.cfg.weather_city.clone();
    let cc = st.cfg.weather_country.clone();
    net::NET_POOL.spawn(move || {
        let res = if manual && (lat != 0.0 || lon != 0.0) {
            net::weather::fetch_forecast(lat, lon, &city, &cc)
        } else {
            net::weather::geolocate_ip().and_then(|p| net::weather::fetch_forecast(p.lat, p.lon, &p.name, &p.country_code))
        };
        if let Ok(wc) = res {
            post_ui(UiEvent::WeatherFetched(wc));
        }
    });
}

pub fn refresh_dashboard_async(st: &RuntimeState) {
    let lat = if st.cfg.weather_lat != 0.0 { st.cfg.weather_lat } else { 19.076 };
    let lon = if st.cfg.weather_lon != 0.0 { st.cfg.weather_lon } else { 72.8777 };
    let city = st.cfg.weather_city.clone();
    let method = st.cfg.prayer_method;
    let league = st.cfg.football_league.clone();
    let news_cc = st.cfg.news_country.clone();
    net::NET_POOL.spawn(move || {
        let snap = net::dashboard::DashboardSnapshot {
            prayer: net::dashboard::fetch_prayer_times(lat, lon, method, &city).unwrap_or_default(),
            football: net::dashboard::fetch_football(&league),
            cricket: net::dashboard::fetch_cricket(),
            news: net::dashboard::fetch_news_rss(&news_cc),
            top_media: net::dashboard::fetch_top_media(),
            releases: Vec::new(),
            cinemas: Vec::new(),
        };
        post_ui(UiEvent::DashboardFetched(snap));
    });
}

pub fn run_search_async(st: &RuntimeState, query: String) {
    let cc = st.cfg.news_country.clone();
    let lang = st.cfg.language.clone();
    net::NET_POOL.spawn(move || {
        let titles = net::search::search_titles(&query, &cc, &lang);
        let quick = net::qa::answer_question(&query);
        post_ui(UiEvent::SearchFetched(query, titles, quick));
    });
}

pub fn probe_adb_async(_st: &RuntimeState) {
    net::NET_POOL.spawn(|| {
        let s = adb::status(adb::DEFAULT_ADB_PORT);
        post_ui(UiEvent::AdbResult(s.connected, s.label));
    });
}

pub fn run_adb_grant_perms(st: &RuntimeState) {
    let dir = st.files_dir.clone();
    let pkg = if st.sys.package_name.is_empty() {
        "com.eadxmz.ferrodeck".into()
    } else {
        st.sys.package_name.clone()
    };
    net::NET_POOL.spawn(move || match adb::grant_launcher_permissions(&dir, &pkg) {
        Ok(m) => post_ui(UiEvent::Toast(m)),
        Err(e) => post_ui(UiEvent::Toast(e)),
    });
}

pub fn run_adb_set_default_home(st: &RuntimeState, send_java: &dyn Fn(&str, &str, &str)) {
    if st.adb_connected {
        let dir = st.files_dir.clone();
        let pkg = if st.sys.package_name.is_empty() {
            "com.eadxmz.ferrodeck".into()
        } else {
            st.sys.package_name.clone()
        };
        net::NET_POOL.spawn(move || match adb::set_default_home(&dir, &pkg) {
            Ok(m) => post_ui(UiEvent::Toast(m)),
            Err(e) => post_ui(UiEvent::Toast(e)),
        });
    } else {
        send_java("open_home_picker", "", "");
    }
}

pub fn run_debloat_async(st: &RuntimeState) {
    let dir = st.files_dir.clone();
    net::NET_POOL.spawn(move || match debloater::run_safe_debloat(&dir) {
        Ok((dis, msg)) => post_ui(UiEvent::DebloatResult(dis, msg)),
        Err(e) => post_ui(UiEvent::Toast(e)),
    });
}

pub fn toggle_debloat_pkg_async(st: &RuntimeState, pkg: String, disable: bool) {
    let dir = st.files_dir.clone();
    net::NET_POOL.spawn(move || match debloater::toggle_package(&dir, &pkg, disable) {
        Ok(_) => post_ui(UiEvent::Toast(format!("{} {pkg}", if disable { "Disabled" } else { "Enabled" }))),
        Err(e) => post_ui(UiEvent::Toast(e)),
    });
}

pub fn run_adguard_async(st: &RuntimeState, enable: bool) {
    let dir = st.files_dir.clone();
    net::NET_POOL.spawn(move || match debloater::set_adguard_dns(&dir, enable) {
        Ok(m) => post_ui(UiEvent::Toast(m)),
        Err(e) => post_ui(UiEvent::Toast(e)),
    });
}

pub fn check_updates_async(_st: &RuntimeState) {
    let cur = env!("CARGO_PKG_VERSION").to_string();
    net::NET_POOL.spawn(move || {
        post_ui(UiEvent::UpdateFetched(net::updater::check_latest(&cur)));
    });
}

pub fn install_update_async(st: &RuntimeState) {
    if st.latest_update_url.is_empty() {
        check_updates_async(st);
        return;
    }
    let url = st.latest_update_url.clone();
    let ver = st.latest_update_ver.clone();
    let dest = st.files_dir.join("updates");
    net::NET_POOL.spawn(move || match net::updater::download_apk(&url, &dest, &ver) {
        Ok(path) => send_to_java("install_apk", &path.to_string_lossy(), ""),
        Err(e) => post_ui(UiEvent::Toast(e)),
    });
}

fn fetch_ical_async(url: &str) {
    let u = url.to_string();
    net::NET_POOL.spawn(move || {
        if let Ok(raw) = net::http_get_text(&u) {
            let evs = state::calendar_notes::parse_ics(&raw, 20);
            post_ui(UiEvent::IcalFetched(evs));
        }
    });
}
