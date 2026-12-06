package com.eadxmz.ferrodeck;

import android.app.ActivityManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.net.ConnectivityManager;
import android.net.NetworkCapabilities;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.FrameLayout;

import java.util.List;

/**
 * Control Center metadata, custom tile overrides, accessibility screen-off shield, and routing
 * to Slint's GPU-accelerated Control Center (with inline iOS-style Wi-Fi / Bluetooth / Audio).
 */
public final class ControlPanelOverlay {
    public static final String ACTION_WIFI = "wifi";
    public static final String ACTION_BLUETOOTH = "bluetooth";
    public static final String ACTION_MEMORY = "memory";
    public static final String ACTION_DND = "dnd";
    public static final String ACTION_SOUND = "sound";
    public static final String ACTION_SLEEP = "sleep";
    public static final String ACTION_AMBIENT = "ambient";
    public static final String ACTION_POWER = "power";
    public static final String ACTION_INPUTS = "inputs";
    public static final String ACTION_BM = "bm";
    public static final String ACTION_SETTINGS = "settings";
    public static final String ACTION_SEARCH = "search";

    public static final class ControlPanelItem {
        public final String key;
        public final int titleRes;
        ControlPanelItem(String k, int res) {
            this.key = k;
            this.titleRes = res;
        }
    }

    public static final ControlPanelItem[] ALL_CP_ITEMS = {
        new ControlPanelItem(ACTION_WIFI, R.string.text_wi_fi),
        new ControlPanelItem(ACTION_BLUETOOTH, R.string.text_bluetooth),
        new ControlPanelItem(ACTION_MEMORY, R.string.text_memory),
        new ControlPanelItem(ACTION_DND, R.string.text_do_not_disturb),
        new ControlPanelItem(ACTION_SOUND, R.string.text_sound),
        new ControlPanelItem(ACTION_SLEEP, R.string.text_sleep_timer_3ba051),
        new ControlPanelItem(ACTION_AMBIENT, R.string.text_ambient_mode),
        new ControlPanelItem(ACTION_POWER, R.string.text_power_off),
        new ControlPanelItem(ACTION_INPUTS, R.string.text_inputs),
        new ControlPanelItem(ACTION_BM, R.string.text_button_mapper_bed8af),
        new ControlPanelItem(ACTION_SETTINGS, R.string.text_settings),
        new ControlPanelItem(ACTION_SEARCH, R.string.text_search_946f53)
    };

    private static final String PREF = "controls";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static volatile boolean showing = false;
    private static FrameLayout screenOffRoot;
    private static WindowManager screenOffWm;
    private static long screenOffEnterTime = 0L;

    private ControlPanelOverlay() { }

    private static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences(PREF, Context.MODE_PRIVATE);
    }

    public static boolean isShowing() {
        return showing || screenOffRoot != null;
    }

    static void setShowing(boolean s) {
        showing = s;
    }

    public static void dismiss() {
        showing = false;
        dismissScreenOff();
        MainActivity.nativeDismissOverlay("control_center");
    }

    public static void toggle(Context c) {
        if (showing) dismiss();
        else MainActivity.openControlCenter(c, null);
    }

    public static void toggleInputsOverlay(Context c) {
        MainActivity.openInputs(c);
    }

    public static void openInputs(Context c, String anchor) {
        MainActivity.openInputs(c);
    }

    public static void toggleSearchOverlay(Context c) {
        MainActivity.openSearchFromOverlay(c);
    }

    public static void showSearchOverlay(Context c) {
        MainActivity.openSearchFromOverlay(c);
    }

    public static void startAmbientMode(Context c) {
        MainActivity.triggerLockScreen(c);
    }

    public static boolean isAmbientLockScreenMode(Context c) {
        return c != null && prefs(c).getBoolean("ambient_lock_mode", false);
    }

    public static void setAmbientLockScreenMode(Context c, boolean on) {
        if (c != null) prefs(c).edit().putBoolean("ambient_lock_mode", on).apply();
    }

    public static boolean isTransparentStyle(Context c) {
        return c != null && prefs(c).getBoolean("cp_transparent", false);
    }

    public static void setTransparentStyle(Context c, boolean on) {
        if (c != null) prefs(c).edit().putBoolean("cp_transparent", on).apply();
    }

    public static boolean isItemEnabled(Context c, String key) {
        return c == null || prefs(c).getBoolean("cp_item_" + key, true);
    }

    public static void setItemEnabled(Context c, String key, boolean on) {
        if (c != null) prefs(c).edit().putBoolean("cp_item_" + key, on).apply();
    }

    public static String getItemTitle(Context c, String key) {
        for (ControlPanelItem it : ALL_CP_ITEMS) {
            if (it.key.equals(key)) return I18n.resourceString(c, it.titleRes);
        }
        return key;
    }

    public static String getCustomActionPkg(Context c, String key) {
        return c == null ? "" : prefs(c).getString("cp_act_" + key, "");
    }

    public static void setCustomActionPkg(Context c, String key, String pkg) {
        if (c != null) prefs(c).edit().putString("cp_act_" + key, pkg == null ? "" : pkg).apply();
    }

    public static void clearAllCustomActions(Context c) {
        if (c == null) return;
        SharedPreferences.Editor e = prefs(c).edit();
        for (ControlPanelItem it : ALL_CP_ITEMS) e.remove("cp_act_" + it.key);
        e.apply();
    }

    public static String getActionSummary(Context c, String key) {
        String custom = getCustomActionPkg(c, key);
        if (!custom.isEmpty()) {
            try {
                PackageManager pm = c.getPackageManager();
                return pm.getApplicationLabel(pm.getApplicationInfo(custom, 0)).toString();
            } catch (Throwable ignored) { }
            return custom;
        }
        if (ACTION_WIFI.equals(key) || ACTION_BLUETOOTH.equals(key) || ACTION_SOUND.equals(key)) {
            return "Inline Control Center";
        }
        return "Default";
    }

    public static String wifiState(Context c) {
        try {
            ConnectivityManager cm = c.getSystemService(ConnectivityManager.class);
            NetworkCapabilities nc = cm != null ? cm.getNetworkCapabilities(cm.getActiveNetwork()) : null;
            if (nc != null) {
                if (nc.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) return "Ethernet";
                if (nc.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
                    WifiManager wm = c.getApplicationContext().getSystemService(WifiManager.class);
                    String ssid = wm != null && wm.getConnectionInfo() != null ? wm.getConnectionInfo().getSSID() : null;
                    if (ssid != null && !ssid.contains("unknown ssid") && !ssid.equals("<unknown ssid>")) {
                        return ssid.replace("\"", "");
                    }
                    return I18n.resourceString(c, R.string.text_connected);
                }
            }
            WifiManager wm = c.getApplicationContext().getSystemService(WifiManager.class);
            if (wm != null && wm.isWifiEnabled()) return I18n.resourceString(c, R.string.status_on);
        } catch (Throwable ignored) { }
        return I18n.resourceString(c, R.string.text_not_connected_85d0dd);
    }

    public static String bluetoothState(Context c) {
        return ControlCenterBridge.bluetoothSummary(c);
    }

    public static String memoryState(Context c) {
        ActivityManager am = c.getSystemService(ActivityManager.class);
        if (am == null) return "";
        ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
        am.getMemoryInfo(mi);
        long total = Math.max(1L, mi.totalMem);
        long used = Math.max(0L, total - Math.max(0L, Math.min(total, mi.availMem)));
        return formatRamBytes(used) + " / " + formatRamBytes(total);
    }

    private static String formatRamBytes(long bytes) {
        if (bytes >= 1024L * 1024L * 1024L) return String.format(java.util.Locale.US, "%.1f GB", bytes / 1073741824.0);
        return (bytes / (1024L * 1024L)) + " MB";
    }

    public static String getProtectedForegroundApp(Context c) {
        if (c == null) return null;
        if (MainActivity.activeInstance != null && MainActivity.activeInstance.resumed) return null;
        String live = PowerService.getTopApplicationWindowPackage(c);
        return (!live.isEmpty() && !live.equals(c.getPackageName())) ? live : null;
    }

    public static boolean isScreenOffShowing() {
        return screenOffRoot != null;
    }

    public static long getScreenOffEnterTime() {
        return screenOffEnterTime;
    }

    public static boolean showScreenOff(Context rawCtx) {
        if (rawCtx == null) return false;
        final Context host = PowerService.instance != null ? PowerService.instance
                : (MainActivity.activeInstance != null ? MainActivity.activeInstance : rawCtx.getApplicationContext());
        boolean canOverlay = (PowerService.instance != null) || Build.VERSION.SDK_INT < 23 || Settings.canDrawOverlays(host);
        if (!canOverlay) return false;
        MAIN.post(() -> {
            if (screenOffRoot != null) return;
            screenOffWm = (WindowManager) host.getSystemService(Context.WINDOW_SERVICE);
            if (screenOffWm == null) return;
            FrameLayout root = new FrameLayout(host) {
                @Override
                public boolean dispatchKeyEvent(KeyEvent event) {
                    if (event.getAction() == KeyEvent.ACTION_UP) {
                        dismissScreenOff();
                    }
                    return true;
                }
            };
            root.setBackgroundColor(Color.BLACK);
            root.setFocusable(true);
            root.setFocusableInTouchMode(true);
            root.setOnClickListener(v -> dismissScreenOff());

            int type = PowerService.instance != null && Build.VERSION.SDK_INT >= 22
                    ? WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY
                    : (Build.VERSION.SDK_INT >= 26
                        ? WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
                        : WindowManager.LayoutParams.TYPE_PHONE);
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.MATCH_PARENT,
                    type,
                    WindowManager.LayoutParams.FLAG_FULLSCREEN | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
                    PixelFormat.OPAQUE);
            try {
                screenOffWm.addView(root, lp);
                root.requestFocus();
                screenOffRoot = root;
                screenOffEnterTime = android.os.SystemClock.uptimeMillis();
            } catch (Throwable ignored) { }
        });
        return true;
    }

    public static void dismissScreenOff() {
        MAIN.post(() -> {
            if (screenOffRoot != null && screenOffWm != null) {
                try { screenOffWm.removeView(screenOffRoot); } catch (Throwable ignored) { }
                screenOffRoot = null;
            }
        });
    }
}
