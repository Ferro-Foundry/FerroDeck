mod jni_bridge;
mod models;
mod nav;
mod settings_menu;

use crate::jni_bridge::send_to_java;
use crate::models::{
    parse_hex_color, AppEntryJson, BtDevJson, CcStateJson, DetailPayload, InputJson, ProfileJson,
    RecentJson, RuntimeState, SearchPayload, StateSyncPayload, UpdateResultJson, WeatherPayload,
    WidgetJson, WifiNetJson,
};
use crate::nav::handle_key_event;
use crate::settings_menu::{execute_settings_row, rebuild_settings_rows};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel, Weak};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

slint::include_modules!();

pub enum UiEvent {
    OpenTarget(String, String),
    Key { key_code: i32, action: i32, repeat: i32 },
    VoiceHud { visible: bool, listening: bool, level: f32, title: String, body: String },
    Apps(Vec<AppEntryJson>),
    StateSync(StateSyncPayload),
    ControlCenter { cc: CcStateJson, wifi: Vec<WifiNetJson>, bt: Vec<BtDevJson> },
    Dashboard(Vec<WidgetJson>),
    DashboardDetail(DetailPayload),
    Search(SearchPayload),
    Weather(WeatherPayload),
    Inputs(Vec<InputJson>),
    Recents(Vec<RecentJson>),
    Profiles(Vec<ProfileJson>),
    ButtonCaptured { key_id: i32, label: String },
    TextPromptResult { purpose: String, value: String },
    BackdropPixels { target_id: i32, buf: SharedPixelBuffer<Rgba8Pixel> },
    IconPixels { key: String, buf: SharedPixelBuffer<Rgba8Pixel> },
    Toast(String),
    UpdateResult(UpdateResultJson),
    SetAmbient(bool),
    DismissTarget(String),
}

struct UiContext {
    ui: Weak<MainWindow>,
    state: RuntimeState,
    toast_timer: Timer,
    refresh_timer: Timer,
    sync_timer: Timer,
}

thread_local! {
    static UI_CTX: RefCell<Option<UiContext>> = const { RefCell::new(None) };
}

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("FerroDeck"),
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

    let weak = ui.as_weak();
    UI_CTX.with(|cell| {
        *cell.borrow_mut() = Some(UiContext {
            ui: weak.clone(),
            state: RuntimeState::default(),
            toast_timer: Timer::default(),
            refresh_timer: Timer::default(),
            sync_timer: Timer::default(),
        });
    });

    ui.global::<Store>().on_dispatch(move |cmd, arg1, arg2| {
        handle_store_dispatch(cmd.as_str(), arg1.as_str(), arg2.as_str());
    });

    send_to_java("init_sync", "", "");

    // Ensure startup state sync retries smoothly until Java/Slint event loop handshake completes
    UI_CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            let mut ticks = 0u32;
            ctx.sync_timer.start(TimerMode::Repeated, Duration::from_millis(250), move || {
                ticks += 1;
                let done = UI_CTX.with(|c| {
                    let b = c.borrow();
                    match b.as_ref() {
                        Some(st) => {
                            if !st.state.synced_once && ticks <= 24 {
                                send_to_java("init_sync", "", "");
                            }
                            st.state.synced_once || ticks >= 24
                        }
                        None => true,
                    }
                });
                if done {
                    UI_CTX.with(|c| {
                        if let Some(st) = c.borrow().as_ref() {
                            st.sync_timer.stop();
                        }
                    });
                }
            });
        }
    });

    if let Err(e) = ui.run() {
        log::error!("Slint run loop exited with error: {e:?}");
    }
}

fn handle_store_dispatch(cmd: &str, arg1: &str, arg2: &str) {
    UI_CTX.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(ctx) = borrow.as_mut() else { return; };
        let Some(ui) = ctx.ui.upgrade() else { return; };
        let store = ui.global::<Store>();

        match cmd {
            "dismiss_modal" => {
                store.set_screen("home".into());
                send_to_java("back_to_external", "", "");
            }
            "open_dashboard" => {
                store.set_screen("home".into());
                if store.get_home_section() == 3 {
                    let dock_len = crate::nav::visible_dock_apps(&ctx.state).len() as i32;
                    store.set_home_section(2);
                    store.set_focus_idx(if dock_len > 0 { dock_len - 1 } else { 901 });
                } else {
                    store.set_home_section(3);
                    store.set_focus_idx(0);
                }
            }
            "open_voice" => {
                if store.get_voice_visible() {
                    store.set_voice_visible(false);
                    store.set_voice_listening(false);
                    send_to_java("stop_voice", "", "");
                } else {
                    send_to_java("open_voice", "", "");
                }
            }
            "stop_voice" => {
                store.set_voice_visible(false);
                store.set_voice_listening(false);
                send_to_java("stop_voice", "", "");
            }
            "refresh_home" => {
                store.set_refreshing(true);
                send_to_java("refresh_home", "", "");
                let w = ctx.ui.clone();
                ctx.refresh_timer.start(TimerMode::SingleShot, Duration::from_millis(1200), move || {
                    if let Some(u) = w.upgrade() {
                        u.global::<Store>().set_refreshing(false);
                    }
                });
            }
            "open_other_apps" => {
                store.set_screen("other_apps".into());
                store.set_modal_focus_idx(0);
            }
            "open_control_center" => {
                store.set_screen("control_center".into());
                store.set_cc_view(if arg1.is_empty() { "grid".into() } else { arg1.into() });
                store.set_cc_focus_idx(0);
                send_to_java("cc_refresh", "", "");
                if arg1 == "wifi" {
                    send_to_java("cc_wifi_scan", "", "");
                } else if arg1 == "bluetooth" {
                    send_to_java("cc_bt_scan", "", "");
                }
            }
            "open_search" => {
                store.set_screen("search".into());
                store.set_modal_focus_idx(0);
                send_to_java("search_query", &store.get_search_query(), "all");
            }
            "open_weather" => {
                store.set_screen("weather".into());
                store.set_modal_focus_idx(0);
            }
            "open_recents" => {
                store.set_screen("recents".into());
                store.set_modal_focus_idx(0);
                send_to_java("recents_refresh", "", "");
            }
            "open_inputs" => {
                store.set_screen("inputs".into());
                store.set_modal_focus_idx(0);
                send_to_java("inputs_refresh", "", "");
            }
            "open_profiles" => {
                store.set_screen("profiles".into());
                store.set_modal_focus_idx(0);
            }
            "open_settings" => {
                store.set_screen("settings".into());
                let cat = match arg1 {
                    "weather" => 1,
                    "apps" => 2,
                    "profiles" => 3,
                    "control_panel" => 4,
                    "button_mapper" => 5,
                    "quick" => 6,
                    "language" => 7,
                    "advanced" | "default_home" | "cyt_launchers" => 8,
                    "updates" => 9,
                    "about" => 10,
                    _ => 0,
                };
                store.set_settings_cat_idx(cat);
                store.set_settings_in_rows(cat != 0);
                store.set_settings_row_idx(0);
                rebuild_settings_rows(&ui, &ctx.state);
            }
            "settings_select_cat" => {
                if let Ok(idx) = arg1.parse::<i32>() {
                    store.set_settings_cat_idx(idx.clamp(0, 10));
                    store.set_settings_in_rows(false);
                    rebuild_settings_rows(&ui, &ctx.state);
                }
            }
            "settings_row_click" => {
                if let Ok(ridx) = arg2.parse::<i32>() {
                    store.set_settings_in_rows(true);
                    store.set_settings_row_idx(ridx);
                }
                execute_settings_row(arg1, &ctx.state, &|c, a1, a2| {
                    if c == "open_weather_local" {
                        store.set_screen("weather".into());
                        store.set_modal_focus_idx(0);
                    } else if c == "open_profiles_local" {
                        store.set_screen("profiles".into());
                        store.set_modal_focus_idx(0);
                    } else if c == "open_cc_local" {
                        store.set_screen("control_center".into());
                        store.set_cc_view("grid".into());
                        store.set_cc_focus_idx(0);
                        send_to_java("cc_refresh", "", "");
                    } else if c == "open_setup_local" {
                        store.set_setup_step(0);
                        store.set_screen("setup".into());
                        send_to_java("setup_enter", "", "");
                    } else {
                        send_to_java(c, a1, a2);
                    }
                });
            }
            "setup_complete" => {
                store.set_screen("home".into());
                store.set_setup_done(true);
                send_to_java("setup_complete", "", "");
            }
            _ => send_to_java(cmd, arg1, arg2),
        }
    });
}

pub fn on_ui_event(ev: UiEvent) {
    UI_CTX.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(ctx) = borrow.as_mut() else { return; };
        let Some(ui) = ctx.ui.upgrade() else { return; };
        let store = ui.global::<Store>();

        match ev {
            UiEvent::OpenTarget(target, arg) => {
                if target == "settings" {
                    handle_store_dispatch("open_settings", &arg, "");
                } else if target == "setup" {
                    store.set_setup_step(0);
                    store.set_screen("setup".into());
                    send_to_java("setup_enter", "", "");
                } else if target == "search" {
                    if !arg.is_empty() {
                        store.set_search_query(arg.clone().into());
                    }
                    store.set_screen("search".into());
                    store.set_modal_focus_idx(0);
                    send_to_java("search_query", &arg, "all");
                } else if target == "control_center" {
                    handle_store_dispatch("open_control_center", &arg, "");
                } else if target == "recents" {
                    handle_store_dispatch("open_recents", "", "");
                } else if target == "inputs" {
                    handle_store_dispatch("open_inputs", "", "");
                } else if target == "weather" {
                    handle_store_dispatch("open_weather", "", "");
                } else if target == "ambient" {
                    store.set_ambient_mode(true);
                }
            }
            UiEvent::Key { key_code, action, repeat } => {
                handle_key_event(&ui, &mut ctx.state, key_code, action, repeat, &|c, a1, a2| {
                    send_to_java(c, a1, a2);
                });
            }
            UiEvent::VoiceHud { visible, listening, level, title, body } => {
                store.set_voice_visible(visible);
                store.set_voice_listening(listening);
                store.set_voice_level(level);
                store.set_voice_title(title.into());
                store.set_voice_body(body.into());
            }
            UiEvent::Apps(apps) => {
                ctx.state.apps = apps;
                sync_apps_to_store(&ui, &ctx.state);
                if store.get_screen() == "settings" {
                    rebuild_settings_rows(&ui, &ctx.state);
                }
            }
            UiEvent::StateSync(sync) => {
                ctx.state.synced_once = true;
                ctx.state.sync = sync.clone();
                store.set_setup_done(sync.setup_done);
                store.set_look_mode(sync.look_mode.into());
                store.set_active_scene(sync.active_scene.into());
                store.set_clock_style(sync.clock_style.into());
                store.set_clock_align(sync.clock_align.into());
                store.set_clock_24h(sync.clock_24h);
                store.set_time_text(sync.time_text.into());
                store.set_date_text(sync.date_text.into());
                store.set_dock_scale_pct(sync.dock_scale_pct);
                store.set_dock_rows(sync.dock_rows);
                store.set_dashboard_enabled(sync.dashboard_enabled);
                store.set_version_text(sync.version.into());
                store.set_wifi_status(sync.wifi_status.into());
                store.set_has_ethernet(sync.has_ethernet);
                let wtemp = if sync.weather_temp.is_empty() { "--°".to_string() } else { sync.weather_temp };
                store.set_weather_temp(wtemp.into());
                store.set_weather_city(sync.weather_city.into());
                store.set_weather_desc(sync.weather_desc.into());
                store.set_profile_name(sync.profile_name.into());
                store.set_profile_emoji(sync.profile_emoji.into());

                let cw: Vec<CwItem> = sync
                    .continue_watching
                    .into_iter()
                    .map(|c| CwItem {
                        key: c.key.into(),
                        title: c.title.into(),
                        sub: c.sub.into(),
                        badge: c.badge.into(),
                    })
                    .collect();
                store.set_cw_items(ModelRc::from(Rc::new(VecModel::from(cw))));
                if store.get_screen() == "settings" {
                    rebuild_settings_rows(&ui, &ctx.state);
                }
            }
            UiEvent::ControlCenter { cc, wifi, bt } => {
                ctx.state.wifi_nets = wifi.clone();
                ctx.state.bt_devices = bt.clone();
                store.set_cc_wifi_enabled(cc.wifi_enabled);
                store.set_cc_wifi_status(cc.wifi_status.into());
                store.set_cc_wifi_bars(cc.wifi_bars);
                store.set_cc_bt_enabled(cc.bt_enabled);
                store.set_cc_bt_status(cc.bt_status.into());
                store.set_cc_bt_discovering(cc.bt_discovering);
                store.set_cc_mem_text(cc.memory_text.into());
                store.set_cc_mem_pct(cc.memory_pct);
                store.set_cc_dnd_on(cc.dnd_on);
                store.set_cc_vol_val(cc.volume_val);
                store.set_cc_vol_max(cc.volume_max.max(1));
                store.set_cc_vol_muted(cc.volume_muted);
                store.set_cc_audio_output(cc.audio_output.into());
                store.set_cc_sleep_text(cc.sleep_text.into());
                store.set_cc_caffeine_on(cc.caffeine_on);
                store.set_cc_transparent(cc.transparent_style);
                store.set_cc_notice(cc.notice.into());

                let w_items: Vec<WifiNetItem> = wifi
                    .into_iter()
                    .map(|n| WifiNetItem {
                        ssid: n.ssid.into(),
                        security: n.security.into(),
                        connected: n.connected,
                        saved: n.saved,
                        secured: n.secured,
                        bars: n.bars,
                    })
                    .collect();
                store.set_cc_wifi_nets(ModelRc::from(Rc::new(VecModel::from(w_items))));

                let b_items: Vec<BtDeviceItem> = bt
                    .into_iter()
                    .map(|b| BtDeviceItem {
                        address: b.address.into(),
                        name: b.name.into(),
                        status: b.status.into(),
                        kind: b.kind.into(),
                        paired: b.paired,
                        connected: b.connected,
                    })
                    .collect();
                store.set_cc_bt_devices(ModelRc::from(Rc::new(VecModel::from(b_items))));
            }
            UiEvent::Dashboard(widgets) => {
                ctx.state.widgets = widgets.clone();
                let w_items: Vec<WidgetCard> = widgets
                    .into_iter()
                    .map(|w| WidgetCard {
                        id: w.id.into(),
                        header: w.header.into(),
                        badge: w.badge.into(),
                        title: w.title.into(),
                        line1: w.line1.into(),
                        line2: w.line2.into(),
                        accent: parse_hex_color(&w.accent, 0x38BDF8),
                    })
                    .collect();
                store.set_widgets(ModelRc::from(Rc::new(VecModel::from(w_items))));
            }
            UiEvent::DashboardDetail(detail) => {
                ctx.state.detail = detail.clone();
                store.set_detail_id(detail.id.into());
                store.set_detail_title(detail.title.into());
                let rows: Vec<DetailRow> = detail
                    .rows
                    .into_iter()
                    .map(|r| DetailRow {
                        title: r.title.into(),
                        sub: r.sub.into(),
                        tag: r.tag.into(),
                        action: r.action.into(),
                    })
                    .collect();
                store.set_detail_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
                store.set_modal_focus_idx(0);
                store.set_screen("detail".into());
            }
            UiEvent::Search(search) => {
                ctx.state.search = search.clone();
                store.set_search_query(search.query.into());
                let recs: Vec<slint::SharedString> = search.recent.into_iter().map(Into::into).collect();
                store.set_search_recent(ModelRc::from(Rc::new(VecModel::from(recs))));

                let apps: Vec<AppItem> = search
                    .apps
                    .into_iter()
                    .map(|a| AppItem {
                        icon: ctx.state.icons.get(&a.key).cloned().unwrap_or_default(),
                        key: a.key.into(),
                        pkg: a.pkg.into(),
                        label: a.label.into(),
                        row: 0,
                        other: false,
                        hidden: false,
                        special: false,
                    })
                    .collect();
                store.set_search_apps(ModelRc::from(Rc::new(VecModel::from(apps))));

                let titles: Vec<SearchTitleItem> = search
                    .titles
                    .into_iter()
                    .map(|t| {
                        let first = t.offers.first();
                        let offer_label = first
                            .map(|o| {
                                if o.installed {
                                    format!("Open in {}", o.service)
                                } else {
                                    format!("{} - {}", o.service, o.label)
                                }
                            })
                            .unwrap_or_default();
                        let offer_pkg = first.map(|o| o.pkg.clone()).unwrap_or_default();
                        let offer_link = first
                            .map(|o| if !o.deeplink.is_empty() { o.deeplink.clone() } else { o.web.clone() })
                            .unwrap_or_default();
                        SearchTitleItem {
                            title: t.title.into(),
                            kind: t.kind.into(),
                            year: t.year.into(),
                            rating: t.rating.into(),
                            overview: t.overview.into(),
                            offer_label: offer_label.into(),
                            offer_pkg: offer_pkg.into(),
                            offer_link: offer_link.into(),
                        }
                    })
                    .collect();
                store.set_search_titles(ModelRc::from(Rc::new(VecModel::from(titles))));
            }
            UiEvent::Weather(wx) => {
                ctx.state.weather = wx.clone();
                ctx.state.sync.weather_temp = wx.temp.clone();
                ctx.state.sync.weather_city = wx.place.clone();
                ctx.state.sync.weather_desc = wx.desc.clone();
                store.set_wx_place(wx.place.clone().into());
                store.set_wx_temp(wx.temp.clone().into());
                store.set_wx_desc(wx.desc.clone().into());
                store.set_wx_high_low(wx.high_low.into());
                store.set_wx_unit(wx.unit.into());
                store.set_weather_temp(wx.temp.into());
                store.set_weather_city(wx.place.into());
                store.set_weather_desc(wx.desc.into());
                let hrs: Vec<WeatherHourItem> = wx
                    .hours
                    .into_iter()
                    .map(|h| WeatherHourItem {
                        time: h.time.into(),
                        temp: h.temp.into(),
                        desc: h.desc.into(),
                    })
                    .collect();
                store.set_wx_hours(ModelRc::from(Rc::new(VecModel::from(hrs))));
                let days: Vec<WeatherDayItem> = wx
                    .days
                    .into_iter()
                    .map(|d| WeatherDayItem {
                        day: d.day.into(),
                        min_temp: d.min.into(),
                        max_temp: d.max.into(),
                        desc: d.desc.into(),
                    })
                    .collect();
                store.set_wx_days(ModelRc::from(Rc::new(VecModel::from(days))));
                if store.get_screen() == "settings" {
                    rebuild_settings_rows(&ui, &ctx.state);
                }
            }
            UiEvent::Inputs(inputs) => {
                ctx.state.inputs = inputs.clone();
                let list: Vec<InputDeviceItem> = inputs
                    .into_iter()
                    .filter(|i| !i.hidden)
                    .map(|i| InputDeviceItem {
                        key: i.key.into(),
                        id: i.id.into(),
                        label: i.label.into(),
                        kind: i.kind.into(),
                        connected: i.connected,
                        hidden: i.hidden,
                    })
                    .collect();
                store.set_tv_inputs(ModelRc::from(Rc::new(VecModel::from(list))));
            }
            UiEvent::Recents(recents) => {
                ctx.state.recents = recents.clone();
                let list: Vec<AppItem> = recents
                    .into_iter()
                    .map(|r| AppItem {
                        icon: ctx.state.icons.get(&r.key).cloned().unwrap_or_default(),
                        key: r.key.into(),
                        pkg: r.pkg.into(),
                        label: r.label.into(),
                        row: 0,
                        other: false,
                        hidden: false,
                        special: false,
                    })
                    .collect();
                store.set_recent_apps(ModelRc::from(Rc::new(VecModel::from(list))));
            }
            UiEvent::Profiles(profiles) => {
                ctx.state.profiles = profiles.clone();
                let list: Vec<ProfileItem> = profiles
                    .into_iter()
                    .map(|p| ProfileItem {
                        id: p.id.into(),
                        name: p.name.into(),
                        emoji: p.emoji.into(),
                        accent: parse_hex_color(&p.color, 0x38BDF8),
                        active: p.active,
                    })
                    .collect();
                store.set_profiles(ModelRc::from(Rc::new(VecModel::from(list))));
            }
            UiEvent::ButtonCaptured { key_id, label } => {
                store.set_settings_status_msg(format!("Captured: {label} ({key_id})").into());
            }
            UiEvent::TextPromptResult { purpose, value } => match purpose.as_str() {
                "wifi_pwd" => {
                    let ssid = store.get_cc_wifi_pwd_ssid().to_string();
                    store.set_cc_wifi_pwd_input(value.clone().into());
                    if !ssid.is_empty() && !value.is_empty() {
                        send_to_java("cc_wifi_connect", &ssid, &format!("1|{value}"));
                        store.set_cc_wifi_pwd_ssid("".into());
                    }
                }
                "search" => {
                    store.set_search_query(value.clone().into());
                    send_to_java("search_query", &value, "all");
                }
                "weather_city" => {
                    send_to_java("weather_search_city", &value, "");
                }
                "weather_cities" => {
                    // Auto-pick top city returned from Open-Meteo geocoding search
                    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&value) {
                        if let Some(first) = arr.first() {
                            send_to_java("weather_select_city", &first.to_string(), "");
                        }
                    }
                }
                "add_note" => {
                    if !value.trim().is_empty() {
                        send_to_java("settings_action", "add_note", &value);
                    }
                }
                "add_cal" => {
                    if !value.trim().is_empty() {
                        send_to_java("settings_action", "add_cal_event", &value);
                    }
                }
                "new_profile" => {
                    if !value.trim().is_empty() {
                        send_to_java("profile_create", &value, "");
                    }
                }
                _ => {}
            },
            UiEvent::BackdropPixels { target_id, buf } => {
                let img = Image::from_rgba8(buf);
                match target_id {
                    0 => store.set_bg_image(img),
                    1 => store.set_fg_image(img),
                    _ => store.set_glass_backdrop(img),
                }
            }
            UiEvent::IconPixels { key, buf } => {
                let img = Image::from_rgba8(buf);
                ctx.state.icons.insert(key, img);
                sync_apps_to_store(&ui, &ctx.state);
            }
            UiEvent::Toast(msg) => {
                store.set_toast_text(msg.into());
                let w = ctx.ui.clone();
                ctx.toast_timer.start(TimerMode::SingleShot, Duration::from_secs(3), move || {
                    if let Some(u) = w.upgrade() {
                        u.global::<Store>().set_toast_text("".into());
                    }
                });
            }
            UiEvent::UpdateResult(res) => {
                ctx.state.update_status = if !res.success {
                    if res.error.is_empty() { "Check failed".into() } else { res.error }
                } else if !res.error.is_empty() && res.latest.is_empty() {
                    res.error
                } else if res.available {
                    format!("Update Ready: v{}", res.latest)
                } else if !res.current.is_empty() {
                    format!("Up to date (v{})", res.current)
                } else {
                    "Up to date".into()
                };
                if store.get_screen() == "settings" {
                    rebuild_settings_rows(&ui, &ctx.state);
                }
            }
            UiEvent::SetAmbient(active) => {
                store.set_ambient_mode(active);
                if active {
                    store.set_screen("home".into());
                }
            }
            UiEvent::DismissTarget(which) => {
                if store.get_screen().as_str() == which {
                    store.set_screen("home".into());
                }
            }
        }
    });
}

fn sync_apps_to_store(ui: &MainWindow, st: &RuntimeState) {
    let store = ui.global::<Store>();
    let to_item = |a: &AppEntryJson| AppItem {
        icon: st.icons.get(&a.key).cloned().unwrap_or_default(),
        key: a.key.clone().into(),
        pkg: a.pkg.clone().into(),
        label: a.label.clone().into(),
        row: a.row,
        other: a.other,
        hidden: a.hidden,
        special: a.special,
    };

    let dock_apps: Vec<AppItem> = nav::visible_dock_apps(st).into_iter().map(to_item).collect();
    let all_drawer: Vec<AppItem> = nav::all_drawer_apps(st).into_iter().map(to_item).collect();
    let other: Vec<AppItem> = st.apps.iter().filter(|a| !a.hidden && a.other).map(to_item).collect();
    let hidden: Vec<AppItem> = st.apps.iter().filter(|a| a.hidden).map(to_item).collect();

    store.set_dock_row0(ModelRc::from(Rc::new(VecModel::from(dock_apps))));
    store.set_dock_row1(ModelRc::from(Rc::new(VecModel::from(Vec::new()))));
    store.set_dock_row2(ModelRc::from(Rc::new(VecModel::from(Vec::new()))));
    store.set_all_drawer_apps(ModelRc::from(Rc::new(VecModel::from(all_drawer))));
    store.set_other_apps(ModelRc::from(Rc::new(VecModel::from(other))));
    store.set_hidden_apps(ModelRc::from(Rc::new(VecModel::from(hidden))));
}
