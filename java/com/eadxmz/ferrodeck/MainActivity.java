package com.eadxmz.ferrodeck;

import android.app.AlertDialog;
import android.app.NativeActivity;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.InputType;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.EditText;
import org.json.JSONObject;
import java.io.File;
import java.text.SimpleDateFormat;
import java.util.Calendar;
import java.util.Date;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Thin NativeActivity host: lifecycle, raw input forwarding, and guarded JNI dispatch only. */
public class MainActivity extends NativeActivity {
    public static final String TAG = "Ferrodeck";
    public static volatile MainActivity active;
    public volatile boolean isResumed = false;
    public static volatile boolean onboardingBlocked = true;
    public static volatile boolean modalBlocked = false;
    private static volatile boolean nativeLoaded = false;

    static final Handler MAIN = new Handler(Looper.getMainLooper());
    static final ExecutorService IO = Executors.newFixedThreadPool(2);

    static {
        try {
            System.loadLibrary("ferrodeck");
            nativeLoaded = true;
        } catch (Throwable t) {
            Log.e(TAG, "libferrodeck.so load failed", t);
        }
    }

    public static native void nativeOnResume(boolean fromOverlay, String target, String arg);
    public static native void nativeOnPause();
    public static native void nativeOnKey(int keyCode, int scanCode, int action, int repeatCount,
                                          int sourceFlags, int vendorId, int metaState, long timestampMs);
    public static native void nativeOnPointer(int kind, float x, float y, float scrollDelta,
                                              int button, int sourceFlags, int vendorId);
    public static native void nativeOnVoiceText(String text, boolean isFinal, boolean listening, float level);
    public static native void nativeOnAppsUpdated(String appsJson);
    public static native void nativeOnStateSync(String stateJson);
    public static native void nativeOnNetworkState(boolean wifiEnabled, boolean wifiConnected,
                                                   boolean hasEthernet, String label, int bars);
    public static native void nativeOnVolumeChanged(int val, int maxVal, boolean muted,
                                                    String output, boolean showOsd);
    public static native void nativeOnControlCenterUpdated(String ccJson, String wifiJson, String btJson);
    public static native void nativeOnInputsUpdated(String inputsJson);
    public static native void nativeOnRecentsUpdated(String recentsJson);
    public static native void nativeOnIconBytes(String key, byte[] encoded);
    public static native void nativeOnIconPixels(String key, int w, int h, byte[] rgba);
    public static native void nativeOnTextPromptResult(String purpose, String value);
    public static native void nativeOnToast(String msg);

    public static boolean isLaunchBlocked() {
        return onboardingBlocked || modalBlocked;
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        super.onCreate(savedInstanceState);
        active = this;
        onboardingBlocked = !getSharedPreferences("settings", MODE_PRIVATE).getBoolean("setup_done", false);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        applyFullscreen();
        // P2: Single event-driven ConnectivityManager.NetworkCallback (zero polling, zero Location requirement)
        SystemBridge.registerOnce(this);
        // P3: Zero startup SoundPool / media asset probing in onCreate()!
    }

    @Override
    protected void onResume() {
        super.onResume();
        active = this;
        isResumed = true;
        applyFullscreen();
        SystemBridge.registerOnce(this);
        if (nativeLoaded) {
            Intent i = getIntent();
            String tgt = i != null && i.getStringExtra("overlay") != null ? i.getStringExtra("overlay") : "";
            nativeOnResume(false, tgt, "");
        }
        IO.execute(this::pushFullSync);
    }

    @Override
    protected void onPause() {
        isResumed = false;
        if (nativeLoaded) nativeOnPause();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (active == this) active = null;
        VoiceShim.release();
        super.onDestroy();
    }

    @SuppressWarnings("deprecation")
    private void applyFullscreen() {
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            WindowInsetsController wic = getWindow().getInsetsController();
            if (wic != null) {
                wic.hide(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                wic.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            getWindow().getDecorView().setSystemUiVisibility(
                    View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent e) {
        if (e == null) return super.dispatchKeyEvent(null);
        InputDevice dev = e.getDevice();
        int src = e.getSource();
        int vendor = dev != null ? dev.getVendorId() : 0;
        if (nativeLoaded) {
            nativeOnKey(e.getKeyCode(), e.getScanCode(), e.getAction(), e.getRepeatCount(),
                    src, vendor, e.getMetaState(), e.getEventTime());
        }
        if (e.getKeyCode() == KeyEvent.KEYCODE_VOLUME_UP || e.getKeyCode() == KeyEvent.KEYCODE_VOLUME_DOWN
                || e.getKeyCode() == KeyEvent.KEYCODE_VOLUME_MUTE) {
            return super.dispatchKeyEvent(e);
        }
        return true;
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent ev) {
        if (ev != null && nativeLoaded) {
            InputDevice dev = ev.getDevice();
            int vendor = dev != null ? dev.getVendorId() : 0;
            if (ev.getAction() == MotionEvent.ACTION_SCROLL) {
                float vscroll = ev.getAxisValue(MotionEvent.AXIS_VSCROLL);
                nativeOnPointer(3, ev.getX(), ev.getY(), vscroll, 0, ev.getSource(), vendor);
                return true;
            } else if (ev.getAction() == MotionEvent.ACTION_HOVER_MOVE) {
                nativeOnPointer(0, ev.getX(), ev.getY(), 0f, 0, ev.getSource(), vendor);
            }
        }
        return super.dispatchGenericMotionEvent(ev);
    }

    private void pushFullSync() {
        pushStateSync();
        if (nativeLoaded) {
            nativeOnAppsUpdated(AppBridge.queryAppsJson(this));
            nativeOnInputsUpdated(InputsShim.queryInputsJson(this));
            AppBridge.pushIconsAsync(this);
        }
    }

    void pushStateSync() {
        if (!nativeLoaded) return;
        try {
            DisplayMetrics dm = getResources().getDisplayMetrics();
            int maxDim = Math.max(dm.widthPixels, dm.heightPixels);
            String res = maxDim >= 3000 ? "4K" : (maxDim >= 1800 ? "1080P" : "720P");
            Calendar cal = Calendar.getInstance();
            Date now = cal.getTime();
            JSONObject o = new JSONObject();
            o.put("setup_done", getSharedPreferences("settings", MODE_PRIVATE).getBoolean("setup_done", false));
            o.put("time_text", new SimpleDateFormat("HH:mm", Locale.getDefault()).format(now));
            o.put("date_text", new SimpleDateFormat("EEE, MMM d", Locale.getDefault()).format(now));
            o.put("resolution_label", res);
            o.put("files_dir", getFilesDir().getAbsolutePath());
            o.put("package_name", getPackageName());
            o.put("local_hour", cal.get(Calendar.HOUR_OF_DAY));
            o.put("local_min", cal.get(Calendar.MINUTE));
            String ver = "";
            try {
                ver = getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
            } catch (Throwable ignored) { }
            o.put("version", ver != null ? ver : "");
            o.put("wifi_status", SystemBridge.lastNetLabel);
            o.put("wifi_connected", SystemBridge.lastWifiConnected);
            o.put("wifi_enabled", SystemBridge.lastWifiEnabled);
            o.put("has_ethernet", SystemBridge.lastEthernet);
            o.put("accessibility_on", PowerService.isActive());
            o.put("caffeine_on", SystemBridge.isCaffeineOn());
            o.put("volume_val", SystemBridge.getVolume(this));
            o.put("volume_max", SystemBridge.getMaxVolume(this));
            o.put("volume_muted", SystemBridge.isMuted(this));
            o.put("audio_output", SystemBridge.getAudioOutput(this));
            o.put("bt_enabled", SystemBridge.isBtEnabled());
            o.put("bt_status", SystemBridge.getBtSummary(this));
            nativeOnStateSync(o.toString());
        } catch (Throwable ignored) { }
    }

    public static void dispatchFromRust(final String cmd, final String a1, final String a2) {
        final MainActivity act = active;
        if (act == null || cmd == null) return;
        IO.execute(() -> {
            switch (cmd) {
                case "init_sync": act.pushFullSync(); break;
                case "set_input_guard":
                    onboardingBlocked = "1".equals(a1);
                    modalBlocked = "1".equals(a2);
                    break;
                case "setup_complete":
                    onboardingBlocked = false;
                    act.getSharedPreferences("settings", MODE_PRIVATE).edit().putBoolean("setup_done", true).apply();
                    break;
                case "launch_app": AppBridge.launchApp(act, a1, a2); break;
                case "app_action": AppBridge.handleAppAction(act, a1, a2); break;
                case "input_switch": InputsShim.openInput(act, a1); break;
                case "cc_refresh": SystemBridge.pushControlCenter(act, false); break;
                case "cc_wifi_scan": SystemBridge.pushControlCenter(act, true); break;
                case "cc_wifi_toggle": SystemBridge.openWifiSettings(act); break;
                case "cc_wifi_system": SystemBridge.openWifiSettings(act); break;
                case "cc_bt_scan": SystemBridge.scanBluetooth(act); break;
                case "cc_bt_system": SystemBridge.openBluetoothSettings(act); break;
                case "cc_vol_set":
                    try { SystemBridge.setVolume(act, Integer.parseInt(a1)); } catch (Throwable ignored) { }
                    break;
                case "cc_vol_mute": SystemBridge.toggleMute(act); break;
                case "cc_caffeine_toggle": SystemBridge.setCaffeine(act, "1".equals(a1)); break;
                case "cc_clean_ram": SystemBridge.cleanBackgroundProcesses(act); break;
                case "cc_power_off": SleepReceiver.sleepNow(act); break;
                case "open_voice": MAIN.post(() -> VoiceShim.startListening(act)); break;
                case "stop_voice": MAIN.post(VoiceShim::stopListening); break;
                case "tts_speak": VoiceShim.speak(act, a1); break;
                case "recents_refresh":
                    if (nativeLoaded) nativeOnRecentsUpdated(AppBridge.queryRecentsJson(act));
                    break;
                case "prompt_text": MAIN.post(() -> act.showPrompt(a1, a2)); break;
                case "open_acc":
                    try { act.startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); } catch (Throwable ignored) { }
                    break;
                case "open_home_picker":
                    try { act.startActivity(new Intent(Settings.ACTION_HOME_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); } catch (Throwable ignored) { }
                    break;
                case "open_presentation":
                    MAIN.post(() -> {
                        Intent i = new Intent(act, com.eadxmz.ferrodeck.present.PresentationActivity.class);
                        i.putExtra("pin", a1);
                        act.startActivity(i);
                    });
                    break;
                case "install_apk": act.installApk(a1); break;
                default: break;
            }
        });
    }

    private void showPrompt(final String purpose, String meta) {
        String[] p = meta.split("\\|", -1);
        final EditText et = new EditText(this);
        et.setText(p.length > 1 ? p[1] : "");
        if (p.length > 2 && "1".equals(p[2])) {
            et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        }
        new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle(p.length > 0 && !p[0].isEmpty() ? p[0] : "Input")
                .setView(et)
                .setPositiveButton(android.R.string.ok, (d, w) -> {
                    if (nativeLoaded) nativeOnTextPromptResult(purpose, et.getText().toString());
                })
                .setNegativeButton(android.R.string.cancel, null)
                .show();
    }

    private void installApk(String path) {
        try {
            Uri uri = UpdateFileProvider.getUriForApk(new File(path));
            Intent i = new Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, UpdateFileProvider.APK_MIME)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(i);
        } catch (Throwable t) {
            if (nativeLoaded) nativeOnToast("Install failed: " + t.getMessage());
        }
    }
}
