package com.eadxmz.ferrodeck;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.NativeActivity;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.content.pm.ActivityInfo;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.drawable.AdaptiveIconDrawable;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.text.InputType;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.EditText;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Date;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutorService;

/**
 * FerroDeck NativeActivity host.
 * Owns Android lifecycle, TV remote KeyEvent interception, hardware/system bridges (VoiceAssistant,
 * ControlCenterBridge, LocalAdb, AdbWifi, CleanYourTv, MediaWatch, Dashboard, Weather, Search,
 * Suggestions, Profiles, Inputs, Scenes, AppUpdater), bitmap/RGBA8888 decoding & Liquid Glass
 * backdrop pre-blurring, and streams state cleanly to the GPU-accelerated Rust + Slint UI.
 */
public class MainActivity extends NativeActivity {
    private static final String TAG = "FerroDeck";

    static final String INPUTS_KEY = "special:inputs";
    static final String PRESENT_KEY = "special:present";
    static final String PREF_DOCK_ORDER = "dock_order";
    static final String PREF_OTHER_KEYS = "other_keys";
    static final String PREF_HIDDEN = "hidden_apps";
    static final String PREF_SETUP_DONE = "setup_done";

    public static final int[] ICON_EDITOR_COLORS = {
        0xFF1E293B, 0xFF0F172A, 0xFF1D4ED8, 0xFF2563EB, 0xFF0284C7, 0xFF0D9488, 0xFF059669,
        0xFF16A34A, 0xFFCA8A04, 0xFFEA580C, 0xFFDC2626, 0xFFDB2777, 0xFF9333EA, 0xFF4F46E5
    };

    public static volatile MainActivity activeInstance;
    public volatile boolean resumed = false;
    public volatile boolean ambientShowcase = false;
    public volatile long ambientEnterTime = 0L;

    private static volatile boolean inSetupWizard = false;
    private static volatile boolean nativeLoaded = false;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final ExecutorService WORKER = Ui.newIdlePool(3, 20L, "fd-worker");
    private static final ExecutorService ICON_EXEC = Ui.newIdlePool(2, 20L, "fd-icons");
    final Handler handler = MAIN;
    final ExecutorService io = WORKER;

    private static final Map<String, AppEntry> APPS_BY_KEY = Collections.synchronizedMap(new LinkedHashMap<>());
    private static volatile List<AppEntry> CACHED_APPS_LIST = Collections.emptyList();
    private static volatile List<Suggestions.Item> CACHED_CW = new ArrayList<>();
    private static volatile String pendingLaunchTarget = "";
    private static volatile String pendingLaunchArg = "";
    private static volatile boolean fromExternalOverlay = false;

    private final BroadcastReceiver timeTickReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            if (resumed) WORKER.execute(MainActivity.this::pushStateJson);
        }
    };
    private final Runnable clockTickRunnable = new Runnable() {
        @Override
        public void run() {
            if (!resumed) return;
            WORKER.execute(MainActivity.this::pushStateJson);
            scheduleNextMinuteTick();
        }
    };
    private boolean timeTickRegistered = false;

    public static final class AppEntry {
        public String key = "";
        public String label = "";
        public String pkg = "";
        public Intent launch;
        public Drawable iconDrawable;
        public int dockRow = 0;
        public boolean hidden = false;
        public boolean inOther = false;
        public boolean isSpecial = false;
        public boolean plumbing = false;
    }

    private static final List<String> DEFAULT_APP_ORDER = Arrays.asList(
            "com.netflix.ninja",
            "com.amazon.amazonvideo.livingroom",
            "in.startv.hotstar",
            "com.jio.media.jiotvplus",
            "com.jio.media.ondemand",
            "com.apple.atve.androidtv.appletv",
            "org.smarttube.stable",
            "com.google.android.youtube.tv",
            "com.spotify.tv.android",
            "com.spotify.music",
            "org.videolan.vlc",
            "com.android.chrome"
    );

    static {
        try {
            System.loadLibrary("ferrodeck");
            nativeLoaded = true;
        } catch (Throwable t) {
            Log.e(TAG, "Failed to load libferrodeck.so", t);
        }
    }

    // ---- Native Rust / Slint JNI callbacks ----
    public static native void nativeOnResume(boolean fromOverlay, String target, String arg);
    public static native void nativeOnPause();
    public static native void nativeOnKey(int keyCode, int scanCode, int action, int repeatCount, int unicodeChar);
    public static native void nativeOnVoiceHud(boolean visible, boolean listening, float level, String title, String body);
    public static native void nativeOnAppsUpdated(String appsJson);
    public static native void nativeOnStateSync(String stateJson);
    public static native void nativeOnControlCenterUpdated(String ccJson, String wifiJson, String btJson);
    public static native void nativeOnDashboardUpdated(String dashJson);
    public static native void nativeOnDashboardDetail(String detailJson);
    public static native void nativeOnSearchResults(String searchJson);
    public static native void nativeOnWeatherUpdated(String weatherJson);
    public static native void nativeOnInputsUpdated(String inputsJson);
    public static native void nativeOnRecentsUpdated(String recentsJson);
    public static native void nativeOnProfilesUpdated(String profilesJson);
    public static native void nativeOnButtonCaptured(int keyId, String keyLabel);
    public static native void nativeOnTextPromptResult(String purpose, String value);
    public static native void nativeOnBackdropPixels(int targetId, int w, int h, byte[] rgba);
    public static native void nativeOnIconPixels(String key, int w, int h, byte[] rgba);
    public static native void nativeOnToast(String msg);
    public static native void nativeOnUpdateResult(String updateJson);
    public static native void nativeSetAmbient(boolean active);
    public static native void nativeDismissTarget(String overlayName);

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(I18n.wrap(base));
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        super.onCreate(savedInstanceState);
        activeInstance = this;
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        applyEdgeToEdgeFullscreen();
        Clicks.init(this);
        VoiceAssistant.initTts(this);
        ControlCenterBridge.initBtProfiles(this);
        MediaWatchService.ensureSessionTracking(this);
        handleIntentExtras(getIntent());
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) applyEdgeToEdgeFullscreen();
    }

    @SuppressWarnings("deprecation")
    private void applyEdgeToEdgeFullscreen() {
        try {
            Window win = getWindow();
            if (win == null) return;
            if (Build.VERSION.SDK_INT >= 28) {
                WindowManager.LayoutParams lp = win.getAttributes();
                lp.layoutInDisplayCutoutMode =
                        WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                win.setAttributes(lp);
            }
            if (Build.VERSION.SDK_INT >= 30) {
                win.setDecorFitsSystemWindows(false);
                WindowInsetsController wic = win.getInsetsController();
                if (wic != null) {
                    wic.hide(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                    wic.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                }
            }
            View decor = win.getDecorView();
            if (decor != null) {
                decor.setSystemUiVisibility(
                        View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
            }
        } catch (Throwable ignored) { }
    }

    private void scheduleNextMinuteTick() {
        MAIN.removeCallbacks(clockTickRunnable);
        long now = System.currentTimeMillis();
        long delay = 60_000L - (now % 60_000L) + 80L;
        MAIN.postDelayed(clockTickRunnable, delay);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIntentExtras(intent);
        if (resumed && nativeLoaded) {
            nativeOnResume(fromExternalOverlay, pendingLaunchTarget, pendingLaunchArg);
            pendingLaunchTarget = "";
            pendingLaunchArg = "";
        }
    }

    private void handleIntentExtras(Intent i) {
        if (i == null) return;
        if (i.getBooleanExtra("request_voice_perm", false)) {
            MAIN.postDelayed(() -> VoiceAssistant.startListening(this), 250);
        }
        String overlay = i.getStringExtra("overlay");
        String page = i.getStringExtra("page");
        String query = i.getStringExtra("query");
        fromExternalOverlay = i.getBooleanExtra("from_overlay", false);
        if (overlay != null && !overlay.isEmpty()) {
            pendingLaunchTarget = overlay;
            pendingLaunchArg = i.getStringExtra("subtab") != null ? i.getStringExtra("subtab") : "";
        } else if (page != null && !page.isEmpty()) {
            pendingLaunchTarget = "setup".equals(page) ? "setup" : "settings";
            pendingLaunchArg = page;
        } else if (query != null) {
            pendingLaunchTarget = "search";
            pendingLaunchArg = query;
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        activeInstance = this;
        resumed = true;
        applyEdgeToEdgeFullscreen();
        ControlPanelOverlay.dismissScreenOff();
        syncCaffeineWindowFlag();
        if (!timeTickRegistered) {
            try {
                IntentFilter tf = new IntentFilter();
                tf.addAction(Intent.ACTION_TIME_TICK);
                tf.addAction(Intent.ACTION_TIME_CHANGED);
                tf.addAction(Intent.ACTION_TIMEZONE_CHANGED);
                registerReceiver(timeTickReceiver, tf);
                timeTickRegistered = true;
            } catch (Throwable ignored) { }
        }
        scheduleNextMinuteTick();
        LocalAdb.ensureKeepAliveWatchdog(this);
        AirPlayGuard.check(this, false);
        if (nativeLoaded) {
            nativeOnResume(fromExternalOverlay, pendingLaunchTarget, pendingLaunchArg);
            pendingLaunchTarget = "";
            pendingLaunchArg = "";
        }
        pushFullSyncAsync(false);
    }

    @Override
    protected void onPause() {
        resumed = false;
        MAIN.removeCallbacks(clockTickRunnable);
        if (timeTickRegistered) {
            try { unregisterReceiver(timeTickReceiver); } catch (Throwable ignored) { }
            timeTickRegistered = false;
        }
        super.onPause();
        if (nativeLoaded) nativeOnPause();
    }

    @Override
    protected void onDestroy() {
        if (activeInstance == this) activeInstance = null;
        super.onDestroy();
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        CustomMedia.onActivityResult(requestCode, resultCode, data);
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        boolean granted = grantResults != null && grantResults.length > 0 && grantResults[0] == PackageManager.PERMISSION_GRANTED;
        if (requestCode == VoiceAssistant.REQ_AUDIO_PERM) {
            if (granted && VoiceAssistant.isPendingStartAfterPerm()) {
                MAIN.postDelayed(() -> VoiceAssistant.startListening(this), 180);
            } else {
                VoiceAssistant.clearPendingStart();
                if (!granted) toast("Microphone permission denied.");
            }
        } else if (requestCode == ControlCenterBridge.REQ_CC_WIFI_PERM) {
            if (granted) ControlCenterBridge.scanWifiNetworks(this);
        } else if (requestCode == ControlCenterBridge.REQ_CC_BT_PERM) {
            if (granted) ControlCenterBridge.scanBluetooth(this);
        } else if (requestCode == Perms.REQ_LOCATION) {
            Weather.refresh(this, true, this::pushWeatherJson);
        } else if (requestCode == NotesCalendarWidgets.REQ_CALENDAR_PERM) {
            HomeDashboard.fetchCalendar(this, true);
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (event == null) return super.dispatchKeyEvent(null);
        int keyCode = event.getKeyCode();
        int scanCode = event.getScanCode();
        int action = event.getAction();
        int repeat = event.getRepeatCount();

        // Let ButtonMapper intercept or capture key if mapped or Settings -> Add Button is active
        if (ButtonMapper.handleKeyEvent(this, event)) {
            return true;
        }

        // Dedicated remote Voice / Search hardware buttons
        if (keyCode == KeyEvent.KEYCODE_VOICE_ASSIST || keyCode == KeyEvent.KEYCODE_ASSIST) {
            if (action == KeyEvent.ACTION_DOWN && repeat == 0) {
                Clicks.select(this);
                VoiceAssistant.startListening(this);
            }
            return true;
        }

        // Intercept TV remote keys directly in Rust/Slint; NEVER let BACK close the launcher
        if (keyCode == KeyEvent.KEYCODE_BACK || keyCode == KeyEvent.KEYCODE_ESCAPE
                || keyCode == KeyEvent.KEYCODE_DPAD_UP || keyCode == KeyEvent.KEYCODE_DPAD_DOWN
                || keyCode == KeyEvent.KEYCODE_DPAD_LEFT || keyCode == KeyEvent.KEYCODE_DPAD_RIGHT
                || keyCode == KeyEvent.KEYCODE_DPAD_CENTER || keyCode == KeyEvent.KEYCODE_ENTER
                || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER || keyCode == KeyEvent.KEYCODE_MENU
                || keyCode == KeyEvent.KEYCODE_SEARCH || keyCode == KeyEvent.KEYCODE_SETTINGS
                || keyCode == KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE || keyCode == KeyEvent.KEYCODE_DEL
                || keyCode == KeyEvent.KEYCODE_SPACE
                || (keyCode >= KeyEvent.KEYCODE_A && keyCode <= KeyEvent.KEYCODE_Z)
                || (keyCode >= KeyEvent.KEYCODE_0 && keyCode <= KeyEvent.KEYCODE_9)) {
            if (action == KeyEvent.ACTION_DOWN && repeat == 0) {
                if (keyCode == KeyEvent.KEYCODE_BACK || keyCode == KeyEvent.KEYCODE_ESCAPE) Clicks.back(this);
                else if (keyCode == KeyEvent.KEYCODE_DPAD_CENTER || keyCode == KeyEvent.KEYCODE_ENTER) Clicks.select(this);
                else Clicks.move(this, keyCode);
            }
            if (nativeLoaded) {
                nativeOnKey(keyCode, scanCode, action, repeat, event.getUnicodeChar());
            }
            return true;
        }

        return super.dispatchKeyEvent(event);
    }

    public void syncCaffeineWindowFlag() {
        try {
            boolean keep = true; // Launcher screen stays on cleanly during active focus; Caffeine also guards ambient dreams
            if (keep) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        } catch (Throwable ignored) { }
    }

    public void prepareForAppLaunch() {
        // Hook invoked by Search.java before external playback intent
    }

    public void noteLaunched(String pkg) {
        RecentAppsOverlay.recordAppUsed(this, pkg);
    }

    public static boolean isInSetupWizard() {
        return inSetupWizard;
    }

    public static List<AppEntry> getCachedApps() {
        return CACHED_APPS_LIST;
    }

    public static boolean launchEntry(Context c, AppEntry e) {
        if (c == null || e == null) return false;
        if (INPUTS_KEY.equals(e.key)) {
            openInputs(c);
            return true;
        }
        if (PRESENT_KEY.equals(e.key)) {
            try {
                Intent i = new Intent(c, com.eadxmz.ferrodeck.present.PresentationActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                c.startActivity(i);
                return true;
            } catch (Throwable ignored) {
                return false;
            }
        }
        if (e.launch != null) {
            try {
                RecentAppsOverlay.recordAppUsed(c, e.pkg);
                Intent li = new Intent(e.launch)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
                c.startActivity(li);
                return true;
            } catch (Throwable t) {
                toastStatic(c, I18n.resourceString(c, R.string.message_cannot_open_app, e.label));
            }
        }
        return false;
    }

    // ---- Static notifications called from helper classes ----
    public static void notifyWallpaperUpdated() {
        MainActivity act = activeInstance;
        if (act != null) WORKER.execute(() -> act.loadAndPushCurrentScenePixels());
    }

    public static void notifyControlCenterUpdated() {
        MainActivity act = activeInstance;
        if (act != null) WORKER.execute(act::pushControlCenterJson);
    }

    public static void notifyDashboardUpdated() {
        MainActivity act = activeInstance;
        if (act != null && nativeLoaded) WORKER.execute(() -> nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(act)));
    }

    public static void notifyButtonCaptured(int keyId) {
        MainActivity act = activeInstance;
        if (act != null && nativeLoaded) {
            nativeOnButtonCaptured(keyId, ButtonMapper.keyLabel(act, keyId));
        }
    }

    public static void nativeSetVoiceHud(boolean visible, boolean listening, String title, String body) {
        if (nativeLoaded) {
            MAIN.post(() -> nativeOnVoiceHud(visible, listening, listening ? 0.5f : 0f, title, body));
        }
    }

    public static void nativeSetVoiceLevel(float level) {
        if (nativeLoaded && VoiceAssistant.isListeningActive()) {
            nativeOnVoiceHud(true, true, level, "Listening...", "");
        }
    }

    public static void nativeDismissOverlay(String which) {
        if (nativeLoaded) {
            MAIN.post(() -> nativeDismissTarget(which));
        }
    }

    public static void triggerLockScreen(Context c) {
        MainActivity act = activeInstance;
        if (act != null) {
            act.ambientShowcase = true;
            act.ambientEnterTime = SystemClock.uptimeMillis();
            if (nativeLoaded) MAIN.post(() -> nativeSetAmbient(true));
        } else {
            openTarget(c, "ambient", "");
        }
    }

    public static void openControlCenter(Context c, String subTab) {
        openTarget(c, "control_center", subTab != null ? subTab : "");
    }

    public static void openRecentApps(Context c) {
        openTarget(c, "recents", "");
    }

    public static void openInputs(Context c) {
        openTarget(c, "inputs", "");
    }

    public static void openSearchFromOverlay(Context c) {
        fromExternalOverlay = true;
        openTarget(c, "search", "");
    }

    public static void openSearchWithQuery(Context c, String q) {
        openTarget(c, "search", q != null ? q : "");
    }

    public static void openSettings(Context c, String page) {
        openTarget(c, "settings", page != null ? page : "");
    }

    public static void openWeather(Context c) {
        openTarget(c, "weather", "");
    }

    public static void openDefaultHomeMenu() {
        openTarget(activeInstance, "settings", "default_home");
    }

    private static void openTarget(Context c, String target, String arg) {
        MainActivity act = activeInstance;
        if (act != null && act.resumed && nativeLoaded) {
            MAIN.post(() -> nativeOnResume(false, target, arg));
            return;
        }
        if (c == null) return;
        Intent i = new Intent(c, MainActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if ("settings".equals(target)) i.putExtra("page", arg);
        else if ("search".equals(target)) i.putExtra("query", arg);
        else {
            i.putExtra("overlay", target);
            i.putExtra("subtab", arg);
            i.putExtra("from_overlay", !(c instanceof MainActivity));
        }
        try { c.startActivity(i); } catch (Throwable ignored) { }
    }

    // =========================================================================
    // RUST -> JAVA COMMAND DISPATCHER (Called via JNI from Rust/Slint)
    // =========================================================================
    public static void dispatchFromRust(final String cmd, final String arg1, final String arg2) {
        final MainActivity act = activeInstance;
        if (act == null || cmd == null) return;
        WORKER.execute(() -> {
            try {
                act.handleCommandInternal(cmd, arg1 != null ? arg1 : "", arg2 != null ? arg2 : "");
            } catch (Throwable t) {
                Log.w(TAG, "dispatchFromRust error (" + cmd + "): " + t.getMessage());
            }
        });
    }

    private void handleCommandInternal(String cmd, String arg1, String arg2) {
        switch (cmd) {
            case "init_sync":
                pushStateJson();
                pushWeatherJson();
                if (CACHED_APPS_LIST.isEmpty()) {
                    pushFullSyncAsync(false);
                } else {
                    pushControlCenterJson();
                    pushProfilesJson();
                    pushInputsJson();
                    if (nativeLoaded) nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));
                }
                break;
            case "refresh_home":
                pushFullSyncAsync(true);
                break;
            case "launch_app": {
                AppEntry e = APPS_BY_KEY.get(arg1);
                if (e != null) MAIN.post(() -> launchEntry(this, e));
                break;
            }
            case "open_cw_item": {
                for (Suggestions.Item it : CACHED_CW) {
                    if (arg1.equals(it.key) || arg1.equals(it.title)) {
                        MAIN.post(() -> Suggestions.open(this, it));
                        break;
                    }
                }
                break;
            }
            case "app_action":
                handleAppAction(arg1, arg2);
                break;
            case "open_voice":
                VoiceAssistant.startListening(this);
                break;
            case "stop_voice":
                VoiceAssistant.stopListening();
                break;
            case "cc_refresh":
                ControlPanelOverlay.setShowing(true);
                pushControlCenterJson();
                break;
            case "cc_dismiss":
                ControlPanelOverlay.setShowing(false);
                if (fromExternalOverlay) MAIN.post(() -> { fromExternalOverlay = false; moveTaskToBack(true); });
                break;
            case "cc_wifi_toggle":
                ControlCenterBridge.toggleWifi(this);
                break;
            case "cc_wifi_scan":
                ControlCenterBridge.scanWifiNetworks(this);
                break;
            case "cc_wifi_connect": {
                // arg1 = ssid, arg2 = secured(0/1)|password
                boolean sec = arg2.startsWith("1|");
                String pw = arg2.length() >= 2 ? arg2.substring(2) : "";
                ControlCenterBridge.connectWifi(this, arg1, pw, sec);
                break;
            }
            case "cc_wifi_forget":
                ControlCenterBridge.forgetOrDisconnectWifi(this, arg1);
                break;
            case "cc_wifi_system":
                ControlCenterBridge.openSystemWifiSettings(this);
                break;
            case "cc_bt_toggle":
                ControlCenterBridge.toggleBluetooth(this);
                break;
            case "cc_bt_scan":
                ControlCenterBridge.scanBluetooth(this);
                break;
            case "cc_bt_connect":
                ControlCenterBridge.connectOrPairBluetooth(this, arg1);
                break;
            case "cc_bt_unpair":
                ControlCenterBridge.unpairBluetooth(this, arg1);
                break;
            case "cc_bt_system":
                ControlCenterBridge.openSystemBluetoothSettings(this);
                break;
            case "cc_vol_set":
                try { ControlCenterBridge.setVolume(this, Integer.parseInt(arg1)); } catch (Throwable ignored) { }
                break;
            case "cc_vol_mute":
                ControlCenterBridge.toggleMute(this);
                break;
            case "cc_sound_system":
                ControlCenterBridge.openSystemSoundSettings(this);
                break;
            case "cc_dnd_toggle":
                ControlCenterBridge.toggleDnd(this);
                break;
            case "cc_clean_ram":
                ControlCenterBridge.cleanMemory(this);
                break;
            case "cc_sleep_cycle":
                ControlCenterBridge.cycleSleepTimer(this);
                break;
            case "cc_caffeine_toggle":
                PowerService.setCaffeineEnabled(this, !PowerService.isCaffeineEnabled(this));
                pushControlCenterJson();
                pushStateJson();
                break;
            case "cc_style_toggle":
                ControlPanelOverlay.setTransparentStyle(this, !ControlPanelOverlay.isTransparentStyle(this));
                pushControlCenterJson();
                break;
            case "cc_power_off":
                SleepReceiver.sleepNow(this);
                break;
            case "cc_ambient":
                ambientShowcase = true;
                ambientEnterTime = SystemClock.uptimeMillis();
                if (nativeLoaded) MAIN.post(() -> nativeSetAmbient(true));
                break;
            case "dash_refresh":
                HomeDashboard.refreshAll(this, true);
                break;
            case "dash_open_detail":
                if (HomeDashboard.WIDGET_CLEANUP.equals(arg1)) {
                    HomeDashboard.triggerMemoryCleanupWidget(this);
                } else if (nativeLoaded) {
                    nativeOnDashboardDetail(HomeDashboard.getWidgetDetailJson(this, arg1));
                }
                break;
            case "dash_detail_action":
                handleDashboardDetailAction(arg1);
                break;
            case "dash_move":
                try { HomeDashboard.moveWidget(this, arg1, Integer.parseInt(arg2)); } catch (Throwable ignored) { }
                if (nativeLoaded) nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));
                break;
            case "dash_toggle":
                HomeDashboard.setWidgetEnabledById(this, arg1, !HomeDashboard.isWidgetEnabledById(this, arg1));
                if (nativeLoaded) nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));
                pushStateJson();
                break;
            case "search_query":
                runSearch(arg1, arg2);
                break;
            case "search_open_offer": {
                Search.remember(this, arg1);
                Intent i = null;
                PackageManager pm = getPackageManager();
                if (!arg2.isEmpty()) {
                    i = new Intent(Intent.ACTION_VIEW, Uri.parse(arg2)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    if (!arg1.isEmpty()) i.setPackage(arg1);
                } else if (!arg1.isEmpty()) {
                    i = pm.getLeanbackLaunchIntentForPackage(arg1);
                    if (i == null) i = pm.getLaunchIntentForPackage(arg1);
                    if (i != null) i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                }
                if (i != null) {
                    try { startActivity(i); } catch (Throwable ignored) {
                        Intent fallback = pm.getLeanbackLaunchIntentForPackage(arg1);
                        if (fallback == null) fallback = pm.getLaunchIntentForPackage(arg1);
                        if (fallback != null) { fallback.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK); startActivity(fallback); }
                    }
                }
                break;
            }
            case "weather_refresh":
                Weather.refresh(this, true, this::pushWeatherJson);
                break;
            case "weather_search_city":
                try {
                    List<Weather.Place> places = Weather.search(arg1);
                    JSONArray arr = new JSONArray();
                    for (Weather.Place pl : places) {
                        arr.put(new JSONObject().put("name", pl.name).put("detail", pl.detail)
                                .put("lat", pl.lat).put("lon", pl.lon));
                    }
                    if (nativeLoaded) nativeOnTextPromptResult("weather_cities", arr.toString());
                } catch (Throwable ignored) { }
                break;
            case "weather_select_city":
                try {
                    JSONObject o = new JSONObject(arg1);
                    Weather.Place pl = new Weather.Place();
                    pl.name = o.optString("name");
                    pl.lat = o.optDouble("lat");
                    pl.lon = o.optDouble("lon");
                    Weather.setPlace(this, pl);
                    Weather.refresh(this, true, () -> { pushWeatherJson(); pushStateJson(); });
                } catch (Throwable ignored) { }
                break;
            case "weather_set_auto":
                Weather.setPlace(this, null);
                Weather.refresh(this, true, () -> { pushWeatherJson(); pushStateJson(); });
                break;
            case "weather_toggle_unit":
                Weather.toggleUnit(this);
                pushWeatherJson();
                pushStateJson();
                break;
            case "inputs_refresh":
                pushInputsJson();
                break;
            case "input_switch":
                for (Inputs.Input in : Inputs.listAllForSettings(this)) {
                    if (Inputs.getInputKey(in).equals(arg1) || in.id.equals(arg1)) {
                        MAIN.post(() -> {
                            if (!Inputs.open(this, in)) toast("Cannot switch to " + in.label);
                        });
                        break;
                    }
                }
                break;
            case "input_toggle_hide":
                Inputs.setInputHidden(this, arg1, !Inputs.isInputHidden(this, arg1));
                pushInputsJson();
                break;
            case "input_rename":
                Inputs.setCustomInputLabel(this, arg1, arg2);
                pushInputsJson();
                break;
            case "recents_refresh":
                RecentAppsOverlay.setShowing(true);
                if (nativeLoaded) nativeOnRecentsUpdated(RecentAppsOverlay.getRecentAppsJson(this));
                break;
            case "recents_close_one":
                RecentAppsOverlay.forceClosePackage(this, arg1);
                try { Thread.sleep(250); } catch (InterruptedException ignored) { }
                if (nativeLoaded) nativeOnRecentsUpdated(RecentAppsOverlay.getRecentAppsJson(this));
                break;
            case "recents_close_all":
                ControlCenterBridge.cleanMemory(this);
                if (nativeLoaded) nativeOnRecentsUpdated("[]");
                break;
            case "profile_switch":
                Profiles.setCurrent(this, arg1);
                I18n.resetCache();
                pushFullSyncAsync(true);
                break;
            case "profile_create":
                if (Profiles.canAdd(this) && !arg1.trim().isEmpty()) {
                    List<Profiles.Profile> ps = Profiles.list(this);
                    Profiles.Profile np = new Profiles.Profile();
                    np.id = "p_" + System.currentTimeMillis();
                    np.name = arg1.trim();
                    List<String> free = Profiles.freeEmojis(this, "");
                    np.emoji = free.isEmpty() ? "\uD83C\uDF1F" : free.get(0);
                    np.color = ps.size() % Profiles.COLORS.length;
                    ps.add(np);
                    Profiles.save(this, ps);
                    Profiles.setCurrent(this, np.id);
                    pushFullSyncAsync(true);
                }
                break;
            case "profile_delete":
                Profiles.delete(this, arg1);
                pushFullSyncAsync(true);
                break;
            case "setup_complete":
                inSetupWizard = false;
                getSharedPreferences("settings", Context.MODE_PRIVATE).edit().putBoolean(PREF_SETUP_DONE, true).apply();
                pushStateJson();
                break;
            case "setup_enter":
                inSetupWizard = true;
                break;
            case "settings_action":
                handleSettingsAction(arg1, arg2);
                break;
            case "prompt_text":
                showTextPromptDialog(arg1, arg2);
                break;
            case "back_to_external":
                if (fromExternalOverlay) {
                    MAIN.post(() -> {
                        fromExternalOverlay = false;
                        moveTaskToBack(true);
                    });
                }
                break;
            case "load_scene":
                loadAndPushCurrentScenePixels();
                break;
        }
    }

    private void handleDashboardDetailAction(String action) {
        if (action.startsWith("search:")) {
            String q = action.substring(7);
            if (nativeLoaded) MAIN.post(() -> nativeOnResume(false, "search", q));
        } else if (action.startsWith("trailer:")) {
            String u = action.substring(8);
            MAIN.post(() -> {
                Intent ti = new Intent(this, TrailerActivity.class).putExtra("url", u);
                startActivity(ti);
            });
        } else if (action.startsWith("yt:")) {
            String vid = action.substring(3);
            MAIN.post(() -> Suggestions.start(this, new Intent(Intent.ACTION_VIEW,
                    Uri.parse("https://www.youtube.com/watch?v=" + vid)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)));
        } else if (action.startsWith("cinema_trailer:")) {
            String filmId = action.substring(15);
            WORKER.execute(() -> {
                for (NowInCinemas.Film f : NowInCinemas.cached(this)) {
                    if (filmId.equals(f.id)) {
                        java.io.File local = NowInCinemas.localTrailer(this, f);
                        String mp4 = local != null ? "" : NowInCinemas.trailerMp4(this, f);
                        if (local != null || !mp4.isEmpty()) {
                            MAIN.post(() -> NowInCinemas.playInApp(this, f, local, mp4));
                        } else {
                            String yid = NowInCinemas.youtubeId(this, f);
                            MAIN.post(() -> NowInCinemas.openYoutube(this, f, yid));
                        }
                        break;
                    }
                }
            });
        } else if (action.startsWith("note_toggle:")) {
            try {
                int idx = Integer.parseInt(action.substring(12));
                NotesCalendarWidgets.toggleNoteItem(this, idx);
                if (nativeLoaded) {
                    nativeOnDashboardDetail(HomeDashboard.getWidgetDetailJson(this, HomeDashboard.WIDGET_NOTES));
                    nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));
                }
            } catch (Throwable ignored) { }
        }
    }

    private void handleAppAction(String key, String action) {
        SharedPreferences hp = Profiles.homePrefs(this);
        if ("hide".equals(action)) {
            Set<String> hidden = new HashSet<>(hp.getStringSet(PREF_HIDDEN, Collections.emptySet()));
            hidden.add(key);
            hp.edit().putStringSet(PREF_HIDDEN, hidden).apply();
        } else if ("unhide".equals(action)) {
            Set<String> hidden = new HashSet<>(hp.getStringSet(PREF_HIDDEN, Collections.emptySet()));
            hidden.remove(key);
            hp.edit().putStringSet(PREF_HIDDEN, hidden).apply();
        } else if ("move_other".equals(action)) {
            Set<String> other = new HashSet<>(hp.getStringSet(PREF_OTHER_KEYS, Collections.emptySet()));
            other.add(key);
            hp.edit().putStringSet(PREF_OTHER_KEYS, other).apply();
        } else if ("move_dock".equals(action)) {
            Set<String> other = new HashSet<>(hp.getStringSet(PREF_OTHER_KEYS, Collections.emptySet()));
            other.remove(key);
            hp.edit().putStringSet(PREF_OTHER_KEYS, other).apply();
        } else if (action.startsWith("move_row:")) {
            try {
                int row = Integer.parseInt(action.substring(9));
                hp.edit().putInt("app_row_" + key, Math.max(0, Math.min(2, row))).apply();
                Set<String> other = new HashSet<>(hp.getStringSet(PREF_OTHER_KEYS, Collections.emptySet()));
                other.remove(key);
                hp.edit().putStringSet(PREF_OTHER_KEYS, other).apply();
            } catch (Throwable ignored) { }
        } else if (action.startsWith("reorder:")) {
            try {
                int delta = Integer.parseInt(action.substring(8));
                List<String> order = loadSavedOrder(hp);
                int idx = order.indexOf(key);
                if (idx >= 0) {
                    int nxt = Math.max(0, Math.min(order.size() - 1, idx + delta));
                    if (nxt != idx) {
                        order.remove(idx);
                        order.add(nxt, key);
                        saveOrder(hp, order);
                    }
                }
            } catch (Throwable ignored) { }
        } else if ("info".equals(action)) {
            AppEntry e = APPS_BY_KEY.get(key);
            if (e != null && !e.pkg.isEmpty()) {
                MAIN.post(() -> Suggestions.start(this, new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.parse("package:" + e.pkg)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)));
            }
            return;
        } else if ("uninstall".equals(action)) {
            AppEntry e = APPS_BY_KEY.get(key);
            if (e != null && !e.pkg.isEmpty()) {
                MAIN.post(() -> Suggestions.start(this, new Intent(Intent.ACTION_DELETE,
                        Uri.parse("package:" + e.pkg)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)));
            }
            return;
        } else if ("pick_icon_gallery".equals(action)) {
            final AppEntry e = APPS_BY_KEY.get(key);
            final String pkg = e != null ? e.pkg : "";
            final String lbl = e != null ? e.label : "App";
            MAIN.post(() -> CustomMedia.showImageFilePicker(this, lbl, true, 320, 200, "Reset",
                    () -> { CustomMedia.clearCustomAppIcon(this, key, pkg); refreshAppsAndPush(); },
                    bmp -> { CustomMedia.setCustomAppIcon(this, key, pkg, bmp); refreshAppsAndPush(); }));
            return;
        } else if ("reset_icon".equals(action)) {
            final AppEntry e = APPS_BY_KEY.get(key);
            CustomMedia.clearCustomAppIcon(this, key, e != null ? e.pkg : "");
            hp.edit().remove("icon_tint_" + key).apply();
        } else if (action.startsWith("edit_icon_tint:")) {
            try {
                int col = Integer.parseInt(action.substring(15));
                hp.edit().putInt("icon_tint_" + key, col).apply();
            } catch (Throwable ignored) { }
        } else if (action.startsWith("rename:")) {
            String nm = action.substring(7).trim();
            if (nm.isEmpty()) hp.edit().remove("app_name_" + key).apply();
            else hp.edit().putString("app_name_" + key, nm).apply();
        }
        refreshAppsAndPush();
    }

    private void handleSettingsAction(String key, String val) {
        SharedPreferences sp = getSharedPreferences("settings", Context.MODE_PRIVATE);
        switch (key) {
            case "look_mode":
                Scenes.setLook(this, val); // "scenes" or "classic"
                loadAndPushCurrentScenePixels();
                break;
            case "select_scene":
                Scenes.setSelected(this, val);
                loadAndPushCurrentScenePixels();
                break;
            case "clock_style":
                Scenes.setClockStyle(this, val); // "duo", "rounded", "tall"
                break;
            case "clock_align":
                Scenes.setClockPos(this, val); // "dynamic", "left", "center", "right"
                break;
            case "clock_24h":
                Scenes.setClock24h(this, !Scenes.isClock24h(this));
                break;
            case "dock_scale":
                try {
                    int pct = Math.max(50, Math.min(150, Integer.parseInt(val)));
                    sp.edit().putInt("dock_scale_pct", pct).apply();
                } catch (Throwable ignored) { }
                break;
            case "dock_rows":
                try {
                    int r = Math.max(1, Math.min(3, Integer.parseInt(val)));
                    Profiles.homePrefs(this).edit().putInt("dock_rows", r).apply();
                } catch (Throwable ignored) { }
                break;
            case "toggle_dashboard":
                HomeDashboard.setDashboardEnabled(this, !HomeDashboard.isDashboardEnabled(this));
                HomeDashboard.refreshAll(this, false);
                if (nativeLoaded) nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));
                break;
            case "toggle_nav_sounds":
                Clicks.setEnabled(this, !Clicks.enabled(this));
                break;
            case "toggle_inputs_dock":
                Inputs.prefs(this).edit().putBoolean(Inputs.K_CARD, !Inputs.showCard(this)).apply();
                refreshAppsAndPush();
                break;
            case "toggle_ask_profile":
                Profiles.setAskOnWake(this, !Profiles.askOnWake(this));
                break;
            case "set_lang":
                I18n.setLang(this, val);
                pushFullSyncAsync(true);
                return;
            case "pick_wallpaper_custom":
                MAIN.post(() -> {
                    final boolean scenesMode = Scenes.isScenesLook(this);
                    CustomMedia.showImageFilePicker(this, "Wallpaper", false, 1920, 1080, "Reset",
                            () -> { Scenes.setSelected(this, scenesMode ? "night" : "grad:aurora"); pushFullSyncAsync(true); },
                            bmp -> {
                                if (scenesMode) {
                                    int slot = CustomMedia.addCustomWallpaperSlot(this, CustomMedia.SCOPE_SCENE, bmp);
                                    Scenes.setSelected(this, Scenes.customId(slot));
                                } else {
                                    CustomMedia.setCustomClassicWallpaper(this, bmp);
                                    Scenes.setSelected(this, CustomMedia.SCOPE_CLASSIC);
                                }
                                pushFullSyncAsync(true);
                            });
                });
                return;
            case "pick_wallpaper_fg":
                MAIN.post(() -> CustomMedia.showImageFilePicker(this, "Foreground Depth PNG", false, 1920, 1080, "Clear",
                        () -> { CustomMedia.clearCustomSceneForeground(this, 1); loadAndPushCurrentScenePixels(); },
                        bmp -> { CustomMedia.setCustomSceneForeground(this, 1, bmp); loadAndPushCurrentScenePixels(); }));
                return;
            case "open_acc": {
                Intent acc = Perms.accessibilityScreen(this);
                if (acc != null) MAIN.post(() -> Suggestions.start(this, acc));
                else toast("Open Device Preferences > Accessibility > FerroDeck Services");
                return;
            }
            case "open_notif_access":
                MAIN.post(() -> Perms.requestListener(this));
                return;
            case "bm_home_fix":
                ButtonMapper.setHomeFixEnabled(this, !ButtonMapper.isHomeFixEnabled(this));
                break;
            case "bm_vol_fix":
                ButtonMapper.setVolumeHoldFixEnabled(this, !ButtonMapper.isVolumeHoldFixEnabled(this));
                break;
            case "bm_capture":
                MAIN.post(() -> ButtonMapper.showCaptureAndConfigureDialog(this, () -> pushStateJson()));
                return;
            case "bm_reset":
                ButtonMapper.clearAll(this);
                toast("Button mappings reset.");
                break;
            case "set_default_home":
                MAIN.post(() -> {
                    if (LocalAdb.isPairedOrConnected(this)) {
                        LocalAdb.setDefaultLauncherViaAdb(this, (ok, msg) -> toast(msg));
                    } else {
                        Intent h = new Intent(Settings.ACTION_HOME_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                        if (!Suggestions.start(this, h)) {
                            toast("Pair Local ADB or open Android Settings > Apps > Default Home App");
                        }
                    }
                });
                return;
            case "adb_pair_wifi":
                MAIN.post(() -> {
                    if (AdbWifi.isSupported()) {
                        AdbWifi.startPairingOverlay(this, () -> pushStateJson(), true);
                    } else {
                        toast("Wireless Debugging requires Android 11+");
                    }
                });
                return;
            case "adb_enable_port":
                LocalAdb.enableAdbPort(this, (ok, msg) -> { toast(msg); pushStateJson(); });
                return;
            case "adb_grant_perms":
                LocalAdb.grantAllPermissions(this, (ok, msg) -> { toast(msg); pushStateJson(); });
                return;
            case "cyt_debloat":
                MAIN.post(() -> CleanYourTv.startDebloatFlow(this, () -> pushStateJson()));
                return;
            case "cyt_launchers":
                MAIN.post(() -> CleanYourTv.showDisableSystemLaunchersDialog(this, () -> pushStateJson()));
                return;
            case "cyt_adguard":
                MAIN.post(() -> CleanYourTv.toggleAdguardDns(this, () -> pushStateJson()));
                return;
            case "check_updates":
                AppUpdater.checkForUpdates(this, (ok, latest, url, avail, err) -> {
                    try {
                        JSONObject o = new JSONObject()
                                .put("success", ok)
                                .put("current", AppUpdater.getCurrentVersion(this))
                                .put("latest", latest != null ? latest : "")
                                .put("available", avail)
                                .put("url", url != null ? url : "")
                                .put("changelog", AppUpdater.getCachedChangelog(this))
                                .put("error", err != null ? err : "");
                        if (nativeLoaded) nativeOnUpdateResult(o.toString());
                    } catch (Throwable ignored) { }
                });
                return;
            case "install_update":
                MAIN.post(() -> AppUpdater.downloadAndInstall(this,
                        AppUpdater.getCachedDownloadUrl(this),
                        AppUpdater.getCachedLatestVersion(this),
                        false,
                        this::pushStateJson));
                return;
            case "nuvio_connect":
                MAIN.post(() -> {
                    Intent pi = new Intent(Intent.ACTION_VIEW, Uri.parse("nuvio://")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    if (!Suggestions.start(this, pi)) toast("Install Nuvio or configure Stremio/Nuvio in Watch Cloud");
                });
                return;
            case "add_note":
                NotesCalendarWidgets.addNoteItem(this, val);
                if (nativeLoaded) {
                    nativeOnDashboardDetail(HomeDashboard.getWidgetDetailJson(this, HomeDashboard.WIDGET_NOTES));
                    nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));
                }
                break;
            case "add_cal_event":
                NotesCalendarWidgets.addLocalEvent(this, val, System.currentTimeMillis() + 3600_000L, false);
                HomeDashboard.fetchCalendar(this, true);
                break;
            case "open_presentation":
                MAIN.post(() -> startActivity(new Intent(this, com.eadxmz.ferrodeck.present.PresentationActivity.class)));
                return;
            case "reset_dock":
                Profiles.homePrefs(this).edit().remove(PREF_DOCK_ORDER).remove(PREF_OTHER_KEYS).apply();
                refreshAppsAndPush();
                return;
        }
        pushStateJson();
    }

    private void showTextPromptDialog(final String purpose, final String meta) {
        MAIN.post(() -> {
            String[] parts = meta.split("\\|", -1);
            String title = parts.length > 0 && !parts[0].isEmpty() ? parts[0] : "Enter Text";
            String init = parts.length > 1 ? parts[1] : "";
            boolean isPwd = parts.length > 2 && "1".equals(parts[2]);

            final EditText et = new EditText(this);
            et.setText(init);
            if (!init.isEmpty()) et.setSelection(init.length());
            if (isPwd) et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
            else et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);

            AlertDialog dlg = new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                    .setTitle(title)
                    .setView(et)
                    .setPositiveButton(R.string.text_ok, (d, w) -> {
                        String val = et.getText() != null ? et.getText().toString() : "";
                        if (nativeLoaded) nativeOnTextPromptResult(purpose, val);
                    })
                    .setNegativeButton(R.string.text_cancel, null)
                    .create();
            dlg.show();
            Ui.setupDialogEditText(et, dlg);
        });
    }

    // =========================================================================
    // FULL DATA SYNC TO RUST / SLINT
    // =========================================================================
    private void pushFullSyncAsync(final boolean forceRefresh) {
        WORKER.execute(() -> {
            pushStateJson();
            pushWeatherJson();
            refreshAppsAndPush();
            loadAndPushCurrentScenePixels();
            pushControlCenterJson();
            pushInputsJson();
            pushProfilesJson();
            if (nativeLoaded) nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));

            final String prevCountry = Weather.countryCode(this);
            Weather.refresh(this, forceRefresh, () -> {
                pushWeatherJson();
                pushStateJson();
                String newCountry = Weather.countryCode(this);
                if (forceRefresh || (!newCountry.isEmpty() && !newCountry.equalsIgnoreCase(prevCountry))) {
                    HomeDashboard.refreshAll(this, forceRefresh);
                }
                if (nativeLoaded) nativeOnDashboardUpdated(HomeDashboard.buildDashboardJson(this));
            });

            HomeDashboard.refreshAll(this, forceRefresh);

            ICON_EXEC.execute(() -> {
                try {
                    CACHED_CW = forceRefresh ? Suggestions.fetch(this) : Suggestions.cached(this, true);
                    if (CACHED_CW.isEmpty()) CACHED_CW = Suggestions.fetch(this);
                } catch (Throwable ignored) { }
                pushStateJson();
            });
            pushStateJson();
        });
    }

    private void pushStateJson() {
        if (!nativeLoaded) return;
        try {
            SharedPreferences sp = getSharedPreferences("settings", Context.MODE_PRIVATE);
            SharedPreferences hp = Profiles.homePrefs(this);
            SimpleDateFormat timeFmt = new SimpleDateFormat(
                    Scenes.isClock24h(this) ? "HH:mm" : "h:mm", I18n.locale(this));
            SimpleDateFormat dateFmt = new SimpleDateFormat("EEEE, MMMM d", I18n.locale(this));
            Date now = new Date();

            JSONObject root = new JSONObject();
            root.put("setup_done", sp.getBoolean(PREF_SETUP_DONE, false));
            root.put("look_mode", Scenes.isScenesLook(this) ? "scenes" : "classic");
            List<String> enabledScenes = Scenes.getEnabledSceneIds(this);
            String activeScene = enabledScenes.isEmpty() ? "night" : enabledScenes.get(0);
            root.put("active_scene", activeScene);
            root.put("clock_style", Scenes.getClockStyle(this));
            root.put("clock_align", Scenes.getClockPos(this));
            root.put("clock_24h", Scenes.isClock24h(this));
            root.put("time_text", timeFmt.format(now));
            root.put("date_text", dateFmt.format(now));
            root.put("dock_scale_pct", sp.getInt("dock_scale_pct", 100));
            root.put("dock_rows", hp.getInt("dock_rows", 1));
            root.put("dashboard_enabled", HomeDashboard.isDashboardEnabled(this));
            root.put("nav_sounds", Clicks.enabled(this));
            root.put("caffeine_on", PowerService.isCaffeineEnabled(this));
            root.put("accessibility_on", ButtonMapper.isServiceEnabled(this));
            root.put("home_fix_on", ButtonMapper.isHomeFixEnabled(this));
            root.put("vol_fix_on", ButtonMapper.isVolumeHoldFixEnabled(this));
            root.put("adb_status", LocalAdb.getStatusLabel(this));
            root.put("adb_paired", LocalAdb.isPairedOrConnected(this));
            root.put("debloat_status", CleanYourTv.getDebloatStatusSummary(this));
            root.put("adguard_dns", CleanYourTv.isAdguardDnsActive(this));
            root.put("language", I18n.getLang(this));
            root.put("rtl", I18n.isRtl(this));
            root.put("version", AppUpdater.getCurrentVersion(this));
            root.put("wifi_status", ControlPanelOverlay.wifiState(this));
            root.put("has_ethernet", ControlPanelOverlay.wifiState(this).equals("Ethernet"));

            Profiles.Profile curP = Profiles.current(this);
            String pName = curP != null ? curP.name : "Home";
            root.put("profile_name", pName);
            root.put("profile_emoji", Profiles.initials(pName));
            root.put("ask_on_wake", Profiles.askOnWake(this));

            Weather.Data w = Weather.cached(this);
            root.put("weather_temp", w != null ? Weather.formatTemp(this, w.temp) : "--°");
            root.put("weather_city", w != null && w.place != null ? w.place : "");
            root.put("weather_desc", w != null ? Weather.describe(this, w.code, w.day) : "");

            JSONArray cwArr = new JSONArray();
            for (Suggestions.Item it : CACHED_CW) {
                cwArr.put(new JSONObject()
                        .put("key", it.key)
                        .put("title", it.title)
                        .put("sub", it.genres != null && !it.genres.isEmpty() ? it.genres : (it.year != null ? it.year : ""))
                        .put("badge", it.remainingMin > 0 ? (it.remainingMin + "m left") : ""));
            }
            root.put("continue_watching", cwArr);

            JSONArray widgetCfg = new JSONArray();
            for (String wid : HomeDashboard.getWidgetOrder(this)) {
                widgetCfg.put(new JSONObject()
                        .put("id", wid)
                        .put("title", HomeDashboard.getWidgetTitleById(this, wid))
                        .put("enabled", HomeDashboard.isWidgetEnabledById(this, wid)));
            }
            root.put("widgets_cfg", widgetCfg);

            nativeOnStateSync(root.toString());
        } catch (Throwable t) {
            Log.w(TAG, "pushStateJson error: " + t.getMessage());
        }
    }

    private void refreshAppsAndPush() {
        PackageManager pm = getPackageManager();
        SharedPreferences hp = Profiles.homePrefs(this);
        Set<String> hidden = hp.getStringSet(PREF_HIDDEN, Collections.emptySet());
        Set<String> other = hp.getStringSet(PREF_OTHER_KEYS, Collections.emptySet());
        String selfPkg = getPackageName();

        Map<String, AppEntry> discovered = new LinkedHashMap<>();
        Drawable defActIcon = null;
        int[] defIconFp = null;
        try {
            defActIcon = pm.getDefaultActivityIcon();
            defIconFp = iconFingerprint16(defActIcon);
        } catch (Throwable ignored) { }

        String[] cats = { Intent.CATEGORY_LEANBACK_LAUNCHER, Intent.CATEGORY_LAUNCHER };
        for (int cIdx = 0; cIdx < cats.length; cIdx++) {
            Intent q = new Intent(Intent.ACTION_MAIN).addCategory(cats[cIdx]);
            List<ResolveInfo> ris = pm.queryIntentActivities(q, 0);
            if (ris == null) continue;
            for (ResolveInfo ri : ris) {
                if (ri == null || ri.activityInfo == null) continue;
                ActivityInfo ai = ri.activityInfo;
                if (selfPkg.equals(ai.packageName)) continue;
                ComponentName cn = new ComponentName(ai.packageName, ai.name);
                String key = cn.flattenToShortString();
                if (discovered.containsKey(ai.packageName)) continue;
                AppEntry e = new AppEntry();
                e.key = key;
                e.pkg = ai.packageName;
                String defLbl = ri.loadLabel(pm).toString();
                String customLbl = hp.getString("app_name_" + key, "");
                e.label = customLbl.isEmpty() ? defLbl : customLbl;
                Drawable loadedIcon = null;
                try { loadedIcon = ri.loadIcon(pm); } catch (Throwable ignored) { }
                e.iconDrawable = loadedIcon;

                boolean hasCustomArt = CustomMedia.hasCustomAppIcon(this, e.key, e.pkg)
                        || mapPkgToLogoAsset(e.pkg) != null;
                boolean iconlessOrDefault = !hasCustomArt
                        && isDefaultOrEmptyIcon(ri, loadedIcon, defActIcon, defIconFp);
                e.plumbing = iconlessOrDefault || isSystemPlumbingPkg(ai.packageName);
                e.hidden = hidden.contains(key) || hidden.contains(e.pkg);
                e.inOther = e.plumbing || other.contains(key) || other.contains(e.pkg);
                e.dockRow = Math.max(0, Math.min(2, hp.getInt("app_row_" + key, 0)));
                e.launch = new Intent(Intent.ACTION_MAIN).setComponent(cn)
                        .addCategory(cats[cIdx])
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
                discovered.put(ai.packageName, e);
            }
        }

        if (Inputs.showCard(this)) {
            AppEntry inE = new AppEntry();
            inE.key = INPUTS_KEY;
            inE.pkg = selfPkg;
            inE.isSpecial = true;
            inE.label = hp.getString("app_name_" + INPUTS_KEY, I18n.resourceString(this, R.string.text_inputs));
            inE.hidden = hidden.contains(INPUTS_KEY);
            inE.inOther = other.contains(INPUTS_KEY);
            inE.dockRow = hp.getInt("app_row_" + INPUTS_KEY, 0);
            discovered.put(INPUTS_KEY, inE);
        }

        AppEntry prE = new AppEntry();
        prE.key = PRESENT_KEY;
        prE.pkg = selfPkg;
        prE.isSpecial = true;
        prE.label = hp.getString("app_name_" + PRESENT_KEY, I18n.resourceString(this, R.string.text_presentation));
        prE.hidden = hidden.contains(PRESENT_KEY);
        prE.inOther = other.contains(PRESENT_KEY);
        prE.dockRow = hp.getInt("app_row_" + PRESENT_KEY, 0);
        discovered.put(PRESENT_KEY, prE);

        List<AppEntry> ordered = new ArrayList<>(discovered.values());
        List<String> savedOrder = loadSavedOrder(hp);
        Map<String, Integer> rank = new HashMap<>();
        for (int i = 0; i < savedOrder.size(); i++) rank.put(savedOrder.get(i), i);
        Collections.sort(ordered, (a, b) -> {
            if (a.plumbing != b.plumbing) return a.plumbing ? 1 : -1;
            Integer ra = rank.get(a.key), rb = rank.get(b.key);
            if (ra != null && rb != null) return Integer.compare(ra, rb);
            if (ra != null) return -1;
            if (rb != null) return 1;
            int pa = appPriority(a), pb = appPriority(b);
            if (pa != pb) return Integer.compare(pa, pb);
            return a.label.compareToIgnoreCase(b.label);
        });

        APPS_BY_KEY.clear();
        for (AppEntry e : ordered) APPS_BY_KEY.put(e.key, e);
        CACHED_APPS_LIST = ordered;

        if (nativeLoaded) {
            try {
                JSONArray arr = new JSONArray();
                for (AppEntry e : ordered) {
                    arr.put(new JSONObject()
                            .put("key", e.key)
                            .put("pkg", e.pkg)
                            .put("label", e.label)
                            .put("hidden", e.hidden)
                            .put("other", e.inOther)
                            .put("row", e.dockRow)
                            .put("special", e.isSpecial)
                            .put("plumbing", e.plumbing));
                }
                nativeOnAppsUpdated(arr.toString());
            } catch (Throwable ignored) { }
        }

        for (final AppEntry e : ordered) {
            ICON_EXEC.execute(() -> pushAppIconPixels(e));
        }
    }

    private int appPriority(AppEntry e) {
        if (INPUTS_KEY.equals(e.key)) return -1;
        if (PRESENT_KEY.equals(e.key)) return 1999;
        if ("com.android.tv.settings".equals(e.pkg) || "com.android.settings".equals(e.pkg)) return 1998;
        int idx = DEFAULT_APP_ORDER.indexOf(e.pkg);
        return idx >= 0 ? idx : 1000;
    }

    private static boolean isSystemPlumbingPkg(String pkg) {
        if (pkg == null || pkg.isEmpty()) return true;
        String p = pkg.toLowerCase(Locale.US);
        return p.startsWith("io.appium.")
                || p.startsWith("com.browserstack.")
                || p.startsWith("androidx.test.")
                || p.equals("com.android.traceur")
                || p.equals("com.android.vpndialogs")
                || p.equals("com.android.stk")
                || p.equals("com.android.egg")
                || p.equals("com.android.printspooler")
                || p.equals("com.android.bips")
                || p.equals("com.android.companiondevicemanager")
                || p.equals("com.android.dynsystem")
                || p.equals("com.android.cellbroadcastreceiver")
                || p.equals("com.android.htmlviewer")
                || p.equals("com.android.wallpaper.livepicker")
                || p.equals("com.android.managedprovisioning")
                || p.equals("com.android.settings.intelligence");
    }

    private static int[] iconFingerprint16(Drawable d) {
        if (d == null) return null;
        try {
            Bitmap b = Bitmap.createBitmap(16, 16, Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b);
            Rect old = d.copyBounds();
            d.setBounds(0, 0, 16, 16);
            d.draw(c);
            d.setBounds(old);
            int[] fp = new int[256];
            b.getPixels(fp, 0, 16, 0, 0, 16, 16);
            b.recycle();
            return fp;
        } catch (Throwable t) {
            return null;
        }
    }

    private static boolean isDefaultOrEmptyIcon(ResolveInfo ri, Drawable d, Drawable defDr, int[] defFp) {
        if (ri != null && ri.activityInfo != null && ri.activityInfo.applicationInfo != null) {
            if (ri.activityInfo.icon == 0 && ri.activityInfo.applicationInfo.icon == 0) {
                return true;
            }
        }
        if (d == null) return true;
        if (defDr != null && d.getConstantState() != null && d.getConstantState().equals(defDr.getConstantState())) {
            return true;
        }
        int[] fp = iconFingerprint16(d);
        if (fp == null) return true;
        int visible = 0;
        for (int px : fp) {
            if ((px >>> 24) > 16) visible++;
        }
        if (visible < 4) return true;
        if (defFp != null && Arrays.equals(fp, defFp)) return true;
        return false;
    }

    private static String mapPkgToLogoAsset(String pkg) {
        if (pkg == null) return null;
        switch (pkg) {
            case "com.google.android.youtube.tv":
            case "com.google.android.youtube.tvkids":
            case "org.smarttube.stable":
            case "com.liskovsoft.smarttubetv.beta":
                return "com.google.android.youtube.tv.png";
            case "com.netflix.ninja":
                return "com.netflix.ninja.png";
            case "com.disney.disneyplus":
            case "in.startv.hotstar":
                return "com.disney.disneyplus.png";
            case "com.amazon.amazonvideo.livingroom":
            case "com.amazon.avod.thirdpartyclient":
                return "com.amazon.amazonvideo.livingroom.png";
            case "com.apple.atve.androidtv.appletv":
                return "com.apple.atve.androidtv.appletv.png";
            case "com.spotify.tv.android":
            case "com.spotify.music":
                return "com.spotify.tv.android.png";
            case "tv.twitch.android.app":
                return "tv.twitch.android.app.png";
            case "com.wbd.stream":
            case "com.hbo.hbonow":
                return "com.wbd.stream.png";
            case "com.cbs.ca":
            case "com.cbs.ott":
                return "com.cbs.ca.png";
            case "au.net.abc.iview":
                return "au.net.abc.iview.png";
            case "com.sbs.ondemand.tv":
                return "com.sbs.ondemand.tv.png";
            case "au.com.ninenow.ctv":
                return "au.com.ninenow.ctv.png";
            case "com.swm.live":
                return "com.swm.live.png";
            case "au.com.tenplay":
                return "au.com.tenplay.png";
            case "au.com.stan.and":
                return "au.com.stan.and.png";
            case "au.com.kayosports.tv":
                return "au.com.kayosports.tv.png";
            case "au.com.streamotion.ares.tv":
                return "au.com.streamotion.ares.tv.png";
            case "au.com.foxtel.atv":
                return "au.com.foxtel.atv.png";
            default:
                return null;
        }
    }

    private int tintFromDrawable(Drawable d, String pkg) {
        if (d != null) {
            try {
                Bitmap b = Bitmap.createBitmap(16, 16, Bitmap.Config.ARGB_8888);
                Rect old = d.copyBounds();
                d.setBounds(0, 0, 16, 16);
                d.draw(new Canvas(b));
                d.setBounds(old);
                long r = 0, g = 0, bl = 0, n = 0;
                for (int y = 0; y < 16; y++) {
                    for (int x = 0; x < 16; x++) {
                        int p = b.getPixel(x, y);
                        if (Color.alpha(p) < 128) continue;
                        r += Color.red(p);
                        g += Color.green(p);
                        bl += Color.blue(p);
                        n++;
                    }
                }
                b.recycle();
                if (n > 0) {
                    float[] hsv = new float[3];
                    Color.RGBToHSV((int) (r / n), (int) (g / n), (int) (bl / n), hsv);
                    hsv[1] = Math.min(hsv[1], 0.8f);
                    hsv[2] = Math.max(0.22f, Math.min(hsv[2], 0.55f));
                    return Color.HSVToColor(hsv);
                }
            } catch (Throwable ignored) { }
        }
        return colorForPkg(pkg);
    }

    private void pushAppIconPixels(AppEntry e) {
        if (!nativeLoaded || e == null) return;
        try {
            final int s = 192; // Crisp Apple squircle icon texture (1:1)
            Bitmap card = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888);
            Canvas cv = new Canvas(card);
            Paint p = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG | Paint.DITHER_FLAG);
            SharedPreferences hp = Profiles.homePrefs(this);
            int customTint = hp.getInt("icon_tint_" + e.key, 0);

            Bitmap customBmp = CustomMedia.getCustomAppIcon(this, e.key, e.pkg);
            if (customBmp != null) {
                cv.drawBitmap(customBmp, null, new Rect(0, 0, s, s), p);
                pushBitmapToNativeIcon(e.key, card);
                return;
            }

            String assetLogo = mapPkgToLogoAsset(e.pkg);
            if (assetLogo != null) {
                try (InputStream is = getAssets().open("app-logos/" + assetLogo)) {
                    Bitmap raw = BitmapFactory.decodeStream(is);
                    if (raw != null) {
                        if ("com.google.android.youtube.tv.png".equals(assetLogo)) {
                            cv.drawColor(0xFFFFFFFF);
                            int padX = Math.round(s * 0.16f);
                            int badgeW = s - padX * 2;
                            int badgeH = Math.round(badgeW * ((float) raw.getHeight() / Math.max(1, raw.getWidth())));
                            int topY = (s - badgeH) / 2;
                            cv.drawBitmap(raw, null, new Rect(padX, topY, padX + badgeW, topY + badgeH), p);
                        } else {
                            int z = 5;
                            cv.drawBitmap(raw, null, new Rect(-z, -z, s + z, s + z), p);
                        }
                        raw.recycle();
                        pushBitmapToNativeIcon(e.key, card);
                        return;
                    }
                } catch (Throwable ignored) { }
            }

            if (INPUTS_KEY.equals(e.key)) {
                p.setShader(new LinearGradient(0, 0, 0, s, 0xFF6E6E73, 0xFF2C2C2E, Shader.TileMode.CLAMP));
                cv.drawRect(0, 0, s, s, p);
                Paint gp = new Paint(Paint.ANTI_ALIAS_FLAG);
                gp.setColor(Color.WHITE);
                gp.setStyle(Paint.Style.STROKE);
                gp.setStrokeWidth(s * 0.065f);
                gp.setStrokeJoin(Paint.Join.ROUND);
                gp.setStrokeCap(Paint.Cap.ROUND);
                cv.drawRoundRect(s * 0.22f, s * 0.30f, s * 0.78f, s * 0.66f, s * 0.07f, s * 0.07f, gp);
                cv.drawLine(s * 0.34f, s * 0.78f, s * 0.66f, s * 0.78f, gp);
                cv.drawLine(s * 0.50f, s * 0.66f, s * 0.50f, s * 0.78f, gp);
                pushBitmapToNativeIcon(e.key, card);
                return;
            }
            if (PRESENT_KEY.equals(e.key)) {
                Bitmap pb = com.eadxmz.ferrodeck.present.PresentIcon.banner(s, s);
                if (pb != null) {
                    cv.drawBitmap(pb, null, new Rect(0, 0, s, s), p);
                    pb.recycle();
                }
                pushBitmapToNativeIcon(e.key, card);
                return;
            }

            Drawable dr = e.iconDrawable;
            if (dr == null && !e.pkg.isEmpty()) {
                try { dr = getPackageManager().getApplicationIcon(e.pkg); } catch (Throwable ignored) { }
            }

            boolean isPlayStore = "com.android.vending".equals(e.pkg);
            if (isPlayStore) {
                cv.drawColor(0xFFFFFFFF);
            } else {
                int baseCol = customTint != 0 ? customTint : tintFromDrawable(dr, e.pkg);
                float[] hsv = new float[3];
                Color.colorToHSV(baseCol, hsv);
                int topCol = Color.HSVToColor(new float[]{hsv[0], Math.min(1f, hsv[1] * 0.9f), Math.max(0.28f, Math.min(0.85f, hsv[2] * 1.35f))});
                int botCol = Color.HSVToColor(new float[]{hsv[0], Math.min(1f, hsv[1]), Math.max(0.14f, Math.min(0.55f, hsv[2] * 0.85f))});
                p.setShader(new LinearGradient(0, 0, 0, s, topCol, botCol, Shader.TileMode.CLAMP));
                cv.drawRect(0, 0, s, s, p);
                p.setShader(null);
            }

            if (Build.VERSION.SDK_INT >= 26 && dr instanceof AdaptiveIconDrawable) {
                AdaptiveIconDrawable aid = (AdaptiveIconDrawable) dr;
                Drawable bgD = aid.getBackground();
                Drawable fgD = aid.getForeground();
                int inset = -Math.round(s * 0.24f);
                if (bgD != null && !isPlayStore) {
                    Rect old = bgD.copyBounds();
                    bgD.setBounds(inset, inset, s - inset, s - inset);
                    bgD.draw(cv);
                    bgD.setBounds(old);
                }
                if (fgD != null) {
                    Rect old = fgD.copyBounds();
                    fgD.setBounds(inset, inset, s - inset, s - inset);
                    fgD.draw(cv);
                    fgD.setBounds(old);
                }
            } else if (dr != null) {
                int rawW = Math.max(128, dr.getIntrinsicWidth());
                int rawH = Math.max(128, dr.getIntrinsicHeight());
                if (rawW > rawH * 1.35f) {
                    Bitmap tmp = Bitmap.createBitmap(rawW, rawH, Bitmap.Config.ARGB_8888);
                    Rect old = dr.copyBounds();
                    dr.setBounds(0, 0, rawW, rawH);
                    dr.draw(new Canvas(tmp));
                    dr.setBounds(old);
                    int cropSz = rawH;
                    int sx = (rawW - cropSz) / 2;
                    int z = 8;
                    cv.drawBitmap(tmp, new Rect(sx, 0, sx + cropSz, cropSz), new Rect(-z, -z, s + z, s + z), p);
                    tmp.recycle();
                } else {
                    Bitmap tmp = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888);
                    Rect old = dr.copyBounds();
                    dr.setBounds(0, 0, s, s);
                    dr.draw(new Canvas(tmp));
                    dr.setBounds(old);
                    int[] px = new int[s * s];
                    tmp.getPixels(px, 0, s, 0, 0, s, s);
                    int minX = s, minY = s, maxX = 0, maxY = 0;
                    for (int y = 0; y < s; y++) {
                        for (int x = 0; x < s; x++) {
                            if (Color.alpha(px[y * s + x]) > 32) {
                                if (x < minX) minX = x;
                                if (x > maxX) maxX = x;
                                if (y < minY) minY = y;
                                if (y > maxY) maxY = y;
                            }
                        }
                    }
                    if (maxX > minX && maxY > minY) {
                        int bw = maxX - minX + 1, bh = maxY - minY + 1;
                        boolean nearlySq = Math.abs(bw - bh) <= Math.max(bw, bh) * 0.18f;
                        int inX = Math.max(6, Math.round(bw * 0.14f));
                        int inY = Math.max(6, Math.round(bh * 0.14f));
                        int cx0 = minX + inX, cy0 = minY + inY, cx1 = maxX - inX, cy1 = maxY - inY;
                        boolean filledBody = nearlySq && cx1 > cx0 && cy1 > cy0
                                && Color.alpha(px[cy0 * s + cx0]) > 200
                                && Color.alpha(px[cy0 * s + cx1]) > 200
                                && Color.alpha(px[cy1 * s + cx0]) > 200
                                && Color.alpha(px[cy1 * s + cx1]) > 200;
                        Rect srcRect = new Rect(minX, minY, maxX + 1, maxY + 1);
                        if (filledBody) {
                            int topEdge = px[(minY + inY) * s + (minX + bw / 2)];
                            int botEdge = px[(maxY - inY) * s + (minX + bw / 2)];
                            if (Color.alpha(topEdge) > 180 && Color.alpha(botEdge) > 180) {
                                p.setShader(new LinearGradient(0, 0, 0, s, topEdge | 0xFF000000, botEdge | 0xFF000000, Shader.TileMode.CLAMP));
                                cv.drawRect(0, 0, s, s, p);
                                p.setShader(null);
                            }
                            int z = Math.round(s * 0.06f);
                            cv.drawBitmap(tmp, srcRect, new Rect(-z, -z, s + z, s + z), p);
                        } else {
                            int pad = Math.round(s * 0.11f);
                            cv.drawBitmap(tmp, srcRect, new Rect(pad, pad, s - pad, s - pad), p);
                        }
                    } else {
                        cv.drawBitmap(tmp, 0, 0, p);
                    }
                    tmp.recycle();
                }
            } else {
                Paint tp = new Paint(Paint.ANTI_ALIAS_FLAG);
                tp.setColor(Color.WHITE);
                tp.setTextAlign(Paint.Align.CENTER);
                tp.setTextSize(54f);
                tp.setTypeface(Ui.font(this, "display"));
                String g = e.label.isEmpty() ? "A" : e.label.substring(0, 1).toUpperCase(Locale.US);
                cv.drawText(g, s / 2f, s / 2f + 18f, tp);
            }

            pushBitmapToNativeIcon(e.key, card);
            card.recycle();
        } catch (Throwable ignored) { }
    }

    private void loadAndPushCurrentScenePixels() {
        if (!nativeLoaded) return;
        try {
            boolean scenesLook = Scenes.isScenesLook(this);
            List<String> enabled = Scenes.getEnabledSceneIds(this);
            String sceneId = enabled.isEmpty() ? "night" : enabled.get(0);
            Scenes.Spec spec = Scenes.byId(sceneId);

            final int w = 960, h = 540;
            Bitmap bg = null;
            Bitmap fg = null;

            if (!scenesLook && sceneId.startsWith("grad:")) {
                bg = createGradientWallpaper(sceneId, w, h);
            } else if (!scenesLook && sceneId.startsWith("photo:")) {
                bg = Scenes.loadAssetBitmap(this, "backgrounds/" + sceneId.substring(6), w, h);
            } else if (Scenes.isCustomId(sceneId)) {
                int slot = Scenes.customSlotFromId(sceneId);
                bg = scenesLook
                        ? CustomMedia.getCustomSceneWallpaper(this, Math.max(1, slot), w, h)
                        : CustomMedia.getCustomClassicWallpaper(this, Math.max(1, slot));
                if (scenesLook) fg = CustomMedia.getCustomSceneForeground(this, Math.max(1, slot), w, h);
            }

            if (bg == null) {
                String asset = (spec != null && spec.bgAsset != null) ? spec.bgAsset : "backgrounds/scene-night.jpg";
                bg = Scenes.loadAssetBitmap(this, asset, w, h);
            }
            if (scenesLook && fg == null && spec != null && spec.fgAsset != null) {
                fg = Scenes.loadAssetBitmap(this, spec.fgAsset, w, h);
            }

            if (bg != null) {
                Bitmap scaledBg = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
                new Canvas(scaledBg).drawBitmap(bg, null, new Rect(0, 0, w, h),
                        new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG));
                pushBitmapToNativeBackdrop(0, scaledBg);

                Bitmap blurred = Ui.glassBackdrop(scaledBg, 240, 135);
                if (blurred != null) {
                    new Canvas(blurred).drawColor(0x52080A12);
                    pushBitmapToNativeBackdrop(2, blurred);
                    blurred.recycle();
                }
                scaledBg.recycle();
            }
            if (fg != null) {
                Bitmap scaledFg = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
                new Canvas(scaledFg).drawBitmap(fg, null, new Rect(0, 0, w, h),
                        new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG));
                pushBitmapToNativeBackdrop(1, scaledFg);
                scaledFg.recycle();
            } else {
                Bitmap empty = Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888);
                pushBitmapToNativeBackdrop(1, empty);
                empty.recycle();
            }
        } catch (Throwable t) {
            Log.w(TAG, "loadScene error: " + t.getMessage());
        }
    }

    private Bitmap createGradientWallpaper(String gradId, int w, int h) {
        Bitmap bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        Canvas cv = new Canvas(bmp);
        int c0 = 0xFF0B1020, c1 = 0xFF172554;
        if ("grad:aurora".equals(gradId)) { c0 = 0xFF064E3B; c1 = 0xFF1E1B4B; }
        else if ("grad:ocean".equals(gradId)) { c0 = 0xFF0C4A6E; c1 = 0xFF0F172A; }
        else if ("grad:sunset".equals(gradId)) { c0 = 0xFF7C2D12; c1 = 0xFF3B0764; }
        else if ("grad:graphite".equals(gradId)) { c0 = 0xFF18181B; c1 = 0xFF27272A; }
        Paint p = new Paint();
        p.setShader(new LinearGradient(0, 0, w, h, c0, c1, Shader.TileMode.CLAMP));
        cv.drawRect(0, 0, w, h, p);
        return bmp;
    }

    /**
     * Extracts exact unpremultiplied [R, G, B, A] byte order from any Android Bitmap into a flat
     * byte array matching Slint SharedPixelBuffer::<Rgba8Pixel> + Image::from_rgba8.
     */
    private static byte[] bitmapToRgbaBytes(Bitmap bmp) {
        if (bmp == null || bmp.isRecycled()) return null;
        int w = bmp.getWidth(), h = bmp.getHeight();
        if (w <= 0 || h <= 0) return null;
        Bitmap src = bmp;
        Bitmap temp = null;
        if (src.getConfig() != Bitmap.Config.ARGB_8888) {
            temp = src.copy(Bitmap.Config.ARGB_8888, false);
            if (temp == null) {
                temp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
                new Canvas(temp).drawBitmap(src, 0, 0, null);
            }
            src = temp;
        }
        int[] px = new int[w * h];
        src.getPixels(px, 0, w, 0, 0, w, h);
        if (temp != null) temp.recycle();
        byte[] rgba = new byte[w * h * 4];
        int j = 0;
        for (int c : px) {
            rgba[j++] = (byte) ((c >> 16) & 0xFF);
            rgba[j++] = (byte) ((c >> 8) & 0xFF);
            rgba[j++] = (byte) (c & 0xFF);
            rgba[j++] = (byte) ((c >>> 24) & 0xFF);
        }
        return rgba;
    }

    private void pushBitmapToNativeBackdrop(int targetId, Bitmap bmp) {
        if (bmp == null || !nativeLoaded) return;
        byte[] rgba = bitmapToRgbaBytes(bmp);
        if (rgba != null) {
            nativeOnBackdropPixels(targetId, bmp.getWidth(), bmp.getHeight(), rgba);
        }
    }

    private void pushBitmapToNativeIcon(String key, Bitmap bmp) {
        if (bmp == null || !nativeLoaded) return;
        byte[] rgba = bitmapToRgbaBytes(bmp);
        if (rgba != null) {
            nativeOnIconPixels(key, bmp.getWidth(), bmp.getHeight(), rgba);
        }
    }

    private void pushControlCenterJson() {
        if (!nativeLoaded) return;
        nativeOnControlCenterUpdated(
                ControlCenterBridge.getControlCenterStateJson(this),
                ControlCenterBridge.getWifiNetworksJson(this),
                ControlCenterBridge.getBluetoothDevicesJson(this)
        );
    }

    private void pushWeatherJson() {
        if (!nativeLoaded) return;
        try {
            Weather.Data w = Weather.cached(this);
            JSONObject o = new JSONObject();
            o.put("unit", Weather.isFahrenheit(this) ? "°F" : "°C");
            if (w == null) {
                o.put("place", "Weather");
                o.put("temp", "--°");
                o.put("desc", "");
                o.put("high_low", "");
                o.put("hours", new JSONArray());
                o.put("days", new JSONArray());
            } else {
                o.put("place", w.place != null ? w.place : "Weather");
                o.put("temp", Weather.formatTemp(this, w.temp));
                o.put("desc", Weather.describe(this, w.code, w.day));
                String hl = (w.days != null && !w.days.isEmpty())
                        ? ("H:" + Weather.formatTemp(this, w.days.get(0).max) + "  L:" + Weather.formatTemp(this, w.days.get(0).min))
                        : "";
                o.put("high_low", hl);
                JSONArray hrs = new JSONArray();
                if (w.hours != null) {
                    for (int i = 0; i < Math.min(8, w.hours.size()); i++) {
                        Weather.Hour hr = w.hours.get(i);
                        hrs.put(new JSONObject().put("time", hr.label).put("temp", Weather.formatTemp(this, hr.temp))
                                .put("desc", Weather.describe(this, hr.code, hr.day)));
                    }
                }
                o.put("hours", hrs);
                JSONArray days = new JSONArray();
                if (w.days != null) {
                    for (int i = 0; i < Math.min(6, w.days.size()); i++) {
                        Weather.Day dy = w.days.get(i);
                        days.put(new JSONObject().put("day", dy.label)
                                .put("min", Weather.formatTemp(this, dy.min))
                                .put("max", Weather.formatTemp(this, dy.max))
                                .put("desc", Weather.describe(this, dy.code, true)));
                    }
                }
                o.put("days", days);
            }
            nativeOnWeatherUpdated(o.toString());
        } catch (Throwable ignored) { }
    }

    private void pushInputsJson() {
        if (!nativeLoaded) return;
        try {
            JSONArray arr = new JSONArray();
            for (Inputs.Input in : Inputs.listAllForSettings(this)) {
                String k = Inputs.getInputKey(in);
                arr.put(new JSONObject()
                        .put("key", k)
                        .put("id", in.id)
                        .put("label", in.label)
                        .put("connected", !in.disconnected)
                        .put("hidden", Inputs.isInputHidden(this, k))
                        .put("type", Inputs.glyph(in)));
            }
            nativeOnInputsUpdated(arr.toString());
        } catch (Throwable ignored) { }
    }

    private void pushProfilesJson() {
        if (!nativeLoaded) return;
        try {
            Profiles.Profile cur = Profiles.current(this);
            JSONArray arr = new JSONArray();
            for (Profiles.Profile p : Profiles.list(this)) {
                int[] pCols = Profiles.COLORS[Math.max(0, Math.min(Profiles.COLORS.length - 1, p.color))];
                arr.put(new JSONObject()
                        .put("id", p.id)
                        .put("name", p.name)
                        .put("emoji", Profiles.initials(p.name))
                        .put("color", String.format("#%06X", (0xFFFFFF & pCols[0])))
                        .put("active", cur != null && cur.id.equals(p.id)));
            }
            nativeOnProfilesUpdated(arr.toString());
        } catch (Throwable ignored) { }
    }

    private void runSearch(String query, String scope) {
        if (!nativeLoaded) return;
        try {
            JSONObject root = new JSONObject();
            root.put("query", query);
            JSONArray appsOut = new JSONArray();
            String lq = query.toLowerCase(Locale.US).trim();
            for (AppEntry e : CACHED_APPS_LIST) {
                if (lq.isEmpty() || e.label.toLowerCase(Locale.US).contains(lq)) {
                    appsOut.put(new JSONObject().put("key", e.key).put("pkg", e.pkg).put("label", e.label));
                }
            }
            root.put("apps", appsOut);

            JSONArray titlesOut = new JSONArray();
            if (!lq.isEmpty() && Search.titlesEnabled(this)) {
                Search.Apps appMap = Search.apps(this, APPS_BY_KEY);
                List<Search.Title> res = Search.titles(this, query, appMap);
                if (res != null) {
                    for (Search.Title t : res) {
                        JSONArray offers = new JSONArray();
                        for (Search.Offer off : t.offers) {
                            offers.put(new JSONObject()
                                    .put("service", off.service)
                                    .put("pkg", off.pkg)
                                    .put("get_pkg", off.getPkg)
                                    .put("deeplink", off.deeplink)
                                    .put("web", off.web)
                                    .put("label", off.label(this))
                                    .put("installed", off.installed()));
                        }
                        titlesOut.put(new JSONObject()
                                .put("title", t.title)
                                .put("type", t.type)
                                .put("year", t.year)
                                .put("overview", t.overview)
                                .put("genres", t.genres)
                                .put("rating", t.rating > 0 ? String.format(Locale.US, "%.1f", t.rating) : "")
                                .put("offers", offers));
                    }
                }
            }
            root.put("titles", titlesOut);
            JSONArray recentArr = new JSONArray(Search.recent(this));
            root.put("recent", recentArr);
            nativeOnSearchResults(root.toString());
        } catch (Throwable t) {
            Log.w(TAG, "runSearch error: " + t.getMessage());
        }
    }

    private List<String> loadSavedOrder(SharedPreferences hp) {
        String raw = hp.getString(PREF_DOCK_ORDER, "");
        List<String> out = new ArrayList<>();
        if (raw != null && !raw.isEmpty()) {
            try {
                JSONArray arr = new JSONArray(raw);
                for (int i = 0; i < arr.length(); i++) out.add(arr.getString(i));
            } catch (Throwable ignored) { }
        }
        return out;
    }

    private void saveOrder(SharedPreferences hp, List<String> order) {
        JSONArray arr = new JSONArray(order);
        hp.edit().putString(PREF_DOCK_ORDER, arr.toString()).apply();
    }

    private int colorForPkg(String pkg) {
        int h = pkg == null ? 0 : Math.abs(pkg.hashCode());
        return ICON_EDITOR_COLORS[h % ICON_EDITOR_COLORS.length];
    }

    private int darkenColor(int col, float f) {
        int r = Math.round(Color.red(col) * f);
        int g = Math.round(Color.green(col) * f);
        int b = Math.round(Color.blue(col) * f);
        return Color.argb(255, Math.min(255, r), Math.min(255, g), Math.min(255, b));
    }

    private void toast(String msg) {
        toastStatic(this, msg);
    }

    private static void toastStatic(Context c, String msg) {
        if (msg == null || msg.isEmpty()) return;
        if (nativeLoaded) MAIN.post(() -> nativeOnToast(msg));
        else if (c != null) MAIN.post(() -> Toast.makeText(c, msg, Toast.LENGTH_SHORT).show());
    }
}
