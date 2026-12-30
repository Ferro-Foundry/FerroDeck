//! Thin JNI bridge matching `com.eadxmz.ferrodeck.MainActivity` 1-to-1.
//!
//! Includes P1 defense-in-depth launch guard logging and raw `InputDevice` forwarding.
//! Compiles cleanly on both Android NDK targets and desktop host `cargo check` / `cargo test`.

#![allow(dead_code)]

#[cfg(target_os = "android")]
mod android_impl {
    use crate::input::{PointerKind, RawInputEvent, RawPointerEvent};
    use crate::models::{
        AppEntryJson, BtDevJson, CcStateJson, InputJson, RecentJson, StateSyncPayload, WifiNetJson,
    };
    use crate::{on_ui_event, UiEvent};
    use jni::objects::{GlobalRef, JByteArray, JClass, JString, JValue};
    use jni::sys::{jboolean, jfloat, jint, jlong};
    use jni::{JNIEnv, JavaVM};
    use once_cell::sync::OnceCell;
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
                .name("fd-java-tx".into())
                .spawn(move || {
                    while let Ok((cmd, a1, a2)) = rx.recv() {
                        invoke_java_dispatch(&cmd, &a1, &a2);
                    }
                })
                .expect("spawn fd-java-tx");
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
        post(UiEvent::OnPause);
    }

    #[no_mangle]
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnKey(
        _env: JNIEnv,
        _class: JClass,
        key_code: jint,
        scan_code: jint,
        action: jint,
        repeat_count: jint,
        source_flags: jint,
        vendor_id: jint,
        meta_state: jint,
        timestamp_ms: jlong,
    ) {
        post(UiEvent::Key(RawInputEvent {
            key_code,
            scan_code,
            action,
            repeat: repeat_count,
            source_flags,
            vendor_id,
            meta_state,
            timestamp_ms,
        }));
    }

    #[no_mangle]
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnPointer(
        _env: JNIEnv,
        _class: JClass,
        kind: jint,
        x: jfloat,
        y: jfloat,
        scroll_delta: jfloat,
        button: jint,
        source_flags: jint,
        vendor_id: jint,
    ) {
        post(UiEvent::Pointer(RawPointerEvent {
            kind: PointerKind::from_i32(kind),
            x,
            y,
            scroll_delta,
            button,
            source_flags,
            vendor_id,
        }));
    }

    #[no_mangle]
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnVoiceText(
        mut env: JNIEnv,
        _class: JClass,
        text: JString,
        is_final: jboolean,
        listening: jboolean,
        level: jfloat,
    ) {
        post(UiEvent::VoiceText {
            text: jstr(&mut env, text),
            is_final: is_final != 0,
            listening: listening != 0,
            level,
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
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnNetworkState(
        mut env: JNIEnv,
        _class: JClass,
        wifi_enabled: jboolean,
        wifi_connected: jboolean,
        has_ethernet: jboolean,
        label: JString,
        bars: jint,
    ) {
        post(UiEvent::NetworkState {
            wifi_enabled: wifi_enabled != 0,
            wifi_connected: wifi_connected != 0,
            has_ethernet: has_ethernet != 0,
            label: jstr(&mut env, label),
            bars,
        });
    }

    #[no_mangle]
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnVolumeChanged(
        mut env: JNIEnv,
        _class: JClass,
        val: jint,
        max_val: jint,
        muted: jboolean,
        output: JString,
        show_osd: jboolean,
    ) {
        post(UiEvent::VolumeChanged {
            val,
            max_val,
            muted: muted != 0,
            output: jstr(&mut env, output),
            show_osd: show_osd != 0,
        });
    }

    #[no_mangle]
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnControlCenterUpdated(
        mut env: JNIEnv,
        _class: JClass,
        cc_json: JString,
        wifi_json: JString,
        bt_json: JString,
    ) {
        let cc = serde_json::from_str::<CcStateJson>(&jstr(&mut env, cc_json)).unwrap_or_default();
        let wifi = serde_json::from_str::<Vec<WifiNetJson>>(&jstr(&mut env, wifi_json)).unwrap_or_default();
        let bt = serde_json::from_str::<Vec<BtDevJson>>(&jstr(&mut env, bt_json)).unwrap_or_default();
        post(UiEvent::ControlCenter { cc, wifi, bt });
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
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnIconBytes(
        mut env: JNIEnv,
        _class: JClass,
        key: JString,
        encoded: JByteArray,
    ) {
        let k = jstr(&mut env, key);
        if k.is_empty() || encoded.is_null() {
            return;
        }
        if let Ok(bytes) = env.convert_byte_array(&encoded) {
            post(UiEvent::IconBytes { key: k, bytes });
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
        if k.is_empty() || w <= 0 || h <= 0 || rgba.is_null() {
            return;
        }
        if let Ok(bytes) = env.convert_byte_array(&rgba) {
            post(UiEvent::IconPixels {
                key: k,
                w: w as u32,
                h: h as u32,
                bytes,
            });
        }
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
    pub extern "system" fn Java_com_eadxmz_ferrodeck_MainActivity_nativeOnToast(
        mut env: JNIEnv,
        _class: JClass,
        msg: JString,
    ) {
        post(UiEvent::Toast(jstr(&mut env, msg)));
    }
}

#[cfg(target_os = "android")]
pub use android_impl::*;

#[cfg(not(target_os = "android"))]
pub fn send_to_java(cmd: &str, arg1: &str, arg2: &str) {
    log::debug!("send_to_java (host stub): cmd={cmd} arg1={arg1} arg2={arg2}");
}
