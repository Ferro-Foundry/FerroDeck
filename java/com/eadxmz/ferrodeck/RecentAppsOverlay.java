package com.eadxmz.ferrodeck;

import android.app.ActivityManager;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * Tracks recently opened apps (LRU) and delegates UI display to Slint's GPU-accelerated
 * Recent Apps Switcher inside MainActivity.
 */
public final class RecentAppsOverlay {
    private static final String PREF = "recent_apps_history";
    private static final String KEY_PKGS = "lru_pkgs";
    private static final int MAX_TRACKED = 16;

    private static volatile boolean showing = false;

    private RecentAppsOverlay() { }

    public static boolean isShowing() {
        return showing;
    }

    static void setShowing(boolean s) {
        showing = s;
    }

    public static void dismiss() {
        showing = false;
        MainActivity.nativeDismissOverlay("recents");
    }

    public static void toggle(Context c) {
        if (showing) dismiss();
        else MainActivity.openRecentApps(c);
    }

    public static void recordAppUsed(Context c, String pkg) {
        if (c == null || pkg == null || pkg.isEmpty()) return;
        String self = c.getPackageName();
        if (pkg.equals(self) || PowerService.isTransientOverlayOrIme(pkg)) return;
        if ("com.android.settings".equals(pkg)) return;
        try {
            PackageManager pm = c.getPackageManager();
            if (pm.getLeanbackLaunchIntentForPackage(pkg) == null
                    && pm.getLaunchIntentForPackage(pkg) == null) {
                return;
            }
            SharedPreferences sp = c.getSharedPreferences(PREF, Context.MODE_PRIVATE);
            JSONArray prev = new JSONArray(sp.getString(KEY_PKGS, "[]"));
            JSONArray next = new JSONArray();
            next.put(pkg);
            for (int i = 0; i < prev.length() && next.length() < MAX_TRACKED; i++) {
                String p = prev.optString(i, "");
                if (!p.isEmpty() && !p.equals(pkg)) next.put(p);
            }
            sp.edit().putString(KEY_PKGS, next.toString()).apply();
        } catch (Throwable ignored) { }
    }

    public static List<String> getRecentPackages(Context c) {
        List<String> out = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        PackageManager pm = c.getPackageManager();
        try {
            SharedPreferences sp = c.getSharedPreferences(PREF, Context.MODE_PRIVATE);
            JSONArray arr = new JSONArray(sp.getString(KEY_PKGS, "[]"));
            for (int i = 0; i < arr.length(); i++) {
                String p = arr.optString(i, "");
                if (p.isEmpty() || seen.contains(p)) continue;
                try {
                    pm.getPackageInfo(p, 0);
                    seen.add(p);
                    out.add(p);
                } catch (Throwable ignored) { }
            }
        } catch (Throwable ignored) { }

        // Supplement with currently running background processes
        try {
            ActivityManager am = c.getSystemService(ActivityManager.class);
            if (am != null) {
                List<ActivityManager.RunningAppProcessInfo> procs = am.getRunningAppProcesses();
                if (procs != null) {
                    String self = c.getPackageName();
                    for (ActivityManager.RunningAppProcessInfo pr : procs) {
                        if (pr == null || pr.pkgList == null) continue;
                        for (String p : pr.pkgList) {
                            if (p == null || p.isEmpty() || p.equals(self) || seen.contains(p)) continue;
                            if (PowerService.isTransientOverlayOrIme(p)) continue;
                            if (pm.getLeanbackLaunchIntentForPackage(p) != null || pm.getLaunchIntentForPackage(p) != null) {
                                seen.add(p);
                                out.add(p);
                            }
                        }
                    }
                }
            }
        } catch (Throwable ignored) { }
        return out;
    }

    public static String getRecentAppsJson(Context c) {
        JSONArray arr = new JSONArray();
        PackageManager pm = c.getPackageManager();
        for (String pkg : getRecentPackages(c)) {
            try {
                ApplicationInfo ai = pm.getApplicationInfo(pkg, 0);
                String label = pm.getApplicationLabel(ai).toString();
                JSONObject o = new JSONObject();
                o.put("pkg", pkg);
                o.put("label", label);
                o.put("key", pkg);
                arr.put(o);
            } catch (Throwable ignored) { }
        }
        return arr.toString();
    }

    public static void forceClosePackage(Context c, String pkg) {
        if (c == null || pkg == null || pkg.isEmpty()) return;
        try {
            ActivityManager am = c.getSystemService(ActivityManager.class);
            if (am != null) am.killBackgroundProcesses(pkg);
        } catch (Throwable ignored) { }
        if (LocalAdb.isPairedOrConnected(c)) {
            Ui.newIdlePool(1, 5L, "adb-kill").execute(() -> {
                try { LocalAdb.execShellOutput(c, "am force-stop " + pkg); } catch (Throwable ignored) { }
            });
        } else if (PowerService.instance != null) {
            PowerService.forceStop(c, java.util.Collections.singletonList(pkg), null);
        }
    }
}
