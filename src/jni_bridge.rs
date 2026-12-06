use crate::models::{
    AppEntryJson, BtDevJson, CcStateJson, DetailPayload, InputJson, ProfileJson, RecentJson,
    SearchPayload, StateSyncPayload, UpdateResultJson, WeatherPayload, WidgetJson, WifiNetJson,
};
use crate::{on_ui_event, UiEvent};
use jni::objects::{GlobalRef, JByteArray, JClass, JString, JValue};
use jni::sys::{jboolean, jfloat, jint};
use jni::{JNIEnv, JavaVM};
use once_cell::sync::OnceCell;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::sync::mpsc::{self, Sender};

static DISPATCH_TX: OnceCell<Sender<(String, String, String)>> = OnceCell::new();
static MAIN_CLS_REF: OnceCell<GlobalRef> = OnceCell::new();
static JVM_REF: OnceCell<JavaVM> = OnceCell::new();

pub fn init_java_bridge(env: &mut JNIEnv, class: &JClass) {
    if JVM_REF.get().is_none() {
        if let Ok(vm) = env.get_java_vm() {
            let _ = JVM_REF.set(vm);
        }
    }
    if MAIN_CLS_REF.get().is_none() {
        if let Ok(gref) = env.new_global_ref(class) {
            let _ = MAIN_CLS_REF.set(gref);
        }
    }
    DISPATCH_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(String, String, String)>();
        std::thread::Builder::new()
            .name("java-dispatch".into())
            .spawn(move || {
                while let Ok((cmd, a1, a2)) = rx.recv() {
                    invoke_java_dispatch(&cmd, &a1, &a2);
                }
            })
            .expect("spawn java-dispatch thread");
        tx
    });
}

pub fn send_to_java(cmd: &str, arg1: &str, arg2: &str) {
    if let Some(tx) = DISPATCH_TX.get() {
        let _ = tx.send((cmd.to_string(), arg1.to_string(), arg2.to_string()));
    } else {
        invoke_java_dispatch(cmd, arg1, arg2);
    }
}

fn invoke_java_dispatch(cmd: &str, arg1: &str, arg2: &str) {
    let Some(vm) = JVM_REF.get() else { return; };
    let Some(cls_gref) = MAIN_CLS_REF.get() else { return; };
    let Ok(mut env) = vm.attach_current_thread() else { return; };

    let _ = env.with_local_frame(16, |env| -> jni::errors::Result<()> {
        let jc = env.new_string(cmd)?;
        let ja1 = env.new_string(arg1)?;
        let ja2 = env.new_string(arg2)?;
        env.call_static_method(
            cls_gref,
            "dispatchFromRust",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&jc),
                JValue::Object(&ja1),
                JValue::Object(&ja2),
            ],
        )?;
        Ok(())
    });
}

fn jstr(env: &mut JNIEnv, s: JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(&s).map(String::from).unwrap_or_default()
}

fn post(ev: UiEvent) {
    let _ = slint::invoke_from_event_loop(move || on_ui_event(ev));
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnResume(
    mut env: JNIEnv,
    class: JClass,
    _from_overlay: jboolean,
    target: JString,
    arg: JString,
) {
    init_java_bridge(&mut env, &class);
    let tgt = jstr(&mut env, target);
    let a = jstr(&mut env, arg);
    if !tgt.is_empty() {
        post(UiEvent::OpenTarget(tgt, a));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnPause(
    _env: JNIEnv,
    _class: JClass,
) {
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnKey(
    _env: JNIEnv,
    _class: JClass,
    key_code: jint,
    _scan_code: jint,
    action: jint,
    repeat_count: jint,
    _unicode_char: jint,
) {
    post(UiEvent::Key {
        key_code,
        action,
        repeat: repeat_count,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnVoiceHud(
    mut env: JNIEnv,
    _class: JClass,
    visible: jboolean,
    listening: jboolean,
    level: jfloat,
    title: JString,
    body: JString,
) {
    post(UiEvent::VoiceHud {
        visible: visible != 0,
        listening: listening != 0,
        level,
        title: jstr(&mut env, title),
        body: jstr(&mut env, body),
    });
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnAppsUpdated(
    mut env: JNIEnv,
    _class: JClass,
    apps_json: JString,
) {
    let raw = jstr(&mut env, apps_json);
    if let Ok(apps) = serde_json::from_str::<Vec<AppEntryJson>>(&raw) {
        post(UiEvent::Apps(apps));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnStateSync(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
) {
    let raw = jstr(&mut env, state_json);
    if let Ok(sync) = serde_json::from_str::<StateSyncPayload>(&raw) {
        post(UiEvent::StateSync(sync));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnControlCenterUpdated(
    mut env: JNIEnv,
    _class: JClass,
    cc_json: JString,
    wifi_json: JString,
    bt_json: JString,
) {
    let cc_raw = jstr(&mut env, cc_json);
    let wifi_raw = jstr(&mut env, wifi_json);
    let bt_raw = jstr(&mut env, bt_json);
    let cc = serde_json::from_str::<CcStateJson>(&cc_raw).unwrap_or_default();
    let wifi = serde_json::from_str::<Vec<WifiNetJson>>(&wifi_raw).unwrap_or_default();
    let bt = serde_json::from_str::<Vec<BtDevJson>>(&bt_raw).unwrap_or_default();
    post(UiEvent::ControlCenter { cc, wifi, bt });
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnDashboardUpdated(
    mut env: JNIEnv,
    _class: JClass,
    dash_json: JString,
) {
    let raw = jstr(&mut env, dash_json);
    if let Ok(widgets) = serde_json::from_str::<Vec<WidgetJson>>(&raw) {
        post(UiEvent::Dashboard(widgets));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnDashboardDetail(
    mut env: JNIEnv,
    _class: JClass,
    detail_json: JString,
) {
    let raw = jstr(&mut env, detail_json);
    if let Ok(detail) = serde_json::from_str::<DetailPayload>(&raw) {
        post(UiEvent::DashboardDetail(detail));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnSearchResults(
    mut env: JNIEnv,
    _class: JClass,
    search_json: JString,
) {
    let raw = jstr(&mut env, search_json);
    if let Ok(search) = serde_json::from_str::<SearchPayload>(&raw) {
        post(UiEvent::Search(search));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnWeatherUpdated(
    mut env: JNIEnv,
    _class: JClass,
    weather_json: JString,
) {
    let raw = jstr(&mut env, weather_json);
    if let Ok(wx) = serde_json::from_str::<WeatherPayload>(&raw) {
        post(UiEvent::Weather(wx));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnInputsUpdated(
    mut env: JNIEnv,
    _class: JClass,
    inputs_json: JString,
) {
    let raw = jstr(&mut env, inputs_json);
    if let Ok(inputs) = serde_json::from_str::<Vec<InputJson>>(&raw) {
        post(UiEvent::Inputs(inputs));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnRecentsUpdated(
    mut env: JNIEnv,
    _class: JClass,
    recents_json: JString,
) {
    let raw = jstr(&mut env, recents_json);
    if let Ok(recents) = serde_json::from_str::<Vec<RecentJson>>(&raw) {
        post(UiEvent::Recents(recents));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnProfilesUpdated(
    mut env: JNIEnv,
    _class: JClass,
    profiles_json: JString,
) {
    let raw = jstr(&mut env, profiles_json);
    if let Ok(profiles) = serde_json::from_str::<Vec<ProfileJson>>(&raw) {
        post(UiEvent::Profiles(profiles));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnButtonCaptured(
    mut env: JNIEnv,
    _class: JClass,
    key_id: jint,
    key_label: JString,
) {
    post(UiEvent::ButtonCaptured {
        key_id,
        label: jstr(&mut env, key_label),
    });
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnTextPromptResult(
    mut env: JNIEnv,
    _class: JClass,
    purpose: JString,
    value: JString,
) {
    post(UiEvent::TextPromptResult {
        purpose: jstr(&mut env, purpose),
        value: jstr(&mut env, value),
    });
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnBackdropPixels(
    env: JNIEnv,
    _class: JClass,
    target_id: jint,
    w: jint,
    h: jint,
    rgba: JByteArray,
) {
    if w <= 0 || h <= 0 || rgba.is_null() {
        return;
    }
    if let Ok(bytes) = env.convert_byte_array(&rgba) {
        let need = (w as usize) * (h as usize) * 4;
        if bytes.len() >= need {
            let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &bytes[..need],
                w as u32,
                h as u32,
            );
            post(UiEvent::BackdropPixels { target_id, buf });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnIconPixels(
    mut env: JNIEnv,
    _class: JClass,
    key: JString,
    w: jint,
    h: jint,
    rgba: JByteArray,
) {
    let k = jstr(&mut env, key);
    if w <= 0 || h <= 0 || rgba.is_null() || k.is_empty() {
        return;
    }
    if let Ok(bytes) = env.convert_byte_array(&rgba) {
        let need = (w as usize) * (h as usize) * 4;
        if bytes.len() >= need {
            let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &bytes[..need],
                w as u32,
                h as u32,
            );
            post(UiEvent::IconPixels { key: k, buf });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnToast(
    mut env: JNIEnv,
    _class: JClass,
    msg: JString,
) {
    post(UiEvent::Toast(jstr(&mut env, msg)));
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnUpdateResult(
    mut env: JNIEnv,
    _class: JClass,
    update_json: JString,
) {
    let raw = jstr(&mut env, update_json);
    if let Ok(res) = serde_json::from_str::<UpdateResultJson>(&raw) {
        post(UiEvent::UpdateResult(res));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeSetAmbient(
    _env: JNIEnv,
    _class: JClass,
    active: jboolean,
) {
    post(UiEvent::SetAmbient(active != 0));
}

#[no_mangle]
pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeDismissTarget(
    mut env: JNIEnv,
    _class: JClass,
    overlay_name: JString,
) {
    post(UiEvent::DismissTarget(jstr(&mut env, overlay_name)));
}
