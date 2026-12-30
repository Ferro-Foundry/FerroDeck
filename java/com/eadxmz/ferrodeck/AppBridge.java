package com.eadxmz.ferrodeck;

import android.app.ActivityManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.provider.Settings;
import android.util.Log;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Thin PackageManager JNI shim: query TV/standard apps, raw icon bytes, and P1-guarded startActivity. */
final class AppBridge {
    private static final Map<String, Intent> LAUNCH_MAP = new LinkedHashMap<>();

    private AppBridge() { }

    static String queryAppsJson(Context c) {
        PackageManager pm = c.getPackageManager();
        String self = c.getPackageName();
        Map<String, JSONObject> seen = new LinkedHashMap<>();
        LAUNCH_MAP.clear();
        String[] cats = { Intent.CATEGORY_LEANBACK_LAUNCHER, Intent.CATEGORY_LAUNCHER };
        for (String cat : cats) {
            List<ResolveInfo> list = pm.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(cat), 0);
            if (list == null) continue;
            for (ResolveInfo ri : list) {
                if (ri == null || ri.activityInfo == null || self.equals(ri.activityInfo.packageName)) continue;
                String pkg = ri.activityInfo.packageName;
                if (seen.containsKey(pkg)) continue;
                ComponentName cn = new ComponentName(pkg, ri.activityInfo.name);
                String key = cn.flattenToShortString();
                LAUNCH_MAP.put(key, new Intent(Intent.ACTION_MAIN).setComponent(cn)
                        .addCategory(cat).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED));
                LAUNCH_MAP.put(pkg, LAUNCH_MAP.get(key));
                try {
                    seen.put(pkg, new JSONObject()
                            .put("key", key)
                            .put("pkg", pkg)
                            .put("label", String.valueOf(ri.loadLabel(pm))));
                } catch (Throwable ignored) { }
            }
        }
        return new JSONArray(seen.values()).toString();
    }

    static void pushIconsAsync(Context c) {
        PackageManager pm = c.getPackageManager();
        for (Map.Entry<String, Intent> e : new LinkedHashMap<>(LAUNCH_MAP).entrySet()) {
            if (!e.getKey().contains("/")) continue;
            try {
                Drawable d = pm.getActivityIcon(e.getValue().getComponent());
                int s = 160;
                Bitmap b = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888);
                Canvas cv = new Canvas(b);
                d.setBounds(0, 0, s, s);
                d.draw(cv);
                int[] px = new int[s * s];
                b.getPixels(px, 0, s, 0, 0, s, s);
                b.recycle();
                byte[] rgba = new byte[s * s * 4];
                int j = 0;
                for (int p : px) {
                    rgba[j++] = (byte) ((p >> 16) & 0xFF);
                    rgba[j++] = (byte) ((p >> 8) & 0xFF);
                    rgba[j++] = (byte) (p & 0xFF);
                    rgba[j++] = (byte) ((p >>> 24) & 0xFF);
                }
                MainActivity.nativeOnIconPixels(e.getKey(), s, s, rgba);
            } catch (Throwable ignored) { }
        }
    }

    static String queryRecentsJson(Context c) {
        JSONArray out = new JSONArray();
        ActivityManager am = c.getSystemService(ActivityManager.class);
        if (am == null || am.getRunningAppProcesses() == null) return "[]";
        PackageManager pm = c.getPackageManager();
        for (ActivityManager.RunningAppProcessInfo p : am.getRunningAppProcesses()) {
            if (p.pkgList == null) continue;
            for (String pkg : p.pkgList) {
                if (pkg.equals(c.getPackageName())) continue;
                try {
                    String lbl = pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString();
                    out.put(new JSONObject().put("pkg", pkg).put("key", pkg).put("label", lbl));
                } catch (Throwable ignored) { }
            }
        }
        return out.toString();
    }

    static void launchApp(Context c, String keyOrPkg, String caller) {
        // P1 Hard Guard: never launch while onboarding or any modal overlay is active
        if (MainActivity.isLaunchBlocked()) {
            Log.w(MainActivity.TAG, "BLOCKED launchApp caller=" + caller + " pkg=" + keyOrPkg);
            return;
        }
        Intent i = LAUNCH_MAP.get(keyOrPkg);
        if (i == null) {
            PackageManager pm = c.getPackageManager();
            i = pm.getLeanbackLaunchIntentForPackage(keyOrPkg);
            if (i == null) i = pm.getLaunchIntentForPackage(keyOrPkg);
        }
        if (i == null) return;
        String pkg = i.getComponent() != null ? i.getComponent().getPackageName() : keyOrPkg;
        // Mandatory P1 trace log immediately before startActivity()
        Log.d(MainActivity.TAG, "launchApp caller=" + caller + " pkg=" + pkg);
        try {
            c.startActivity(new Intent(i).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (Throwable t) {
            Log.w(MainActivity.TAG, "launchApp failed pkg=" + pkg, t);
        }
    }

    static void handleAppAction(Context c, String pkg, String action) {
        if ("info".equals(action) || "clear_cache".equals(action) || "force_stop".equals(action)) {
            Intent i = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + pkg))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            try { c.startActivity(i); } catch (Throwable ignored) { }
        } else if ("uninstall".equals(action)) {
            Intent i = new Intent(Intent.ACTION_DELETE, Uri.parse("package:" + pkg))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            try { c.startActivity(i); } catch (Throwable ignored) { }
        }
    }
}
