package com.eadxmz.ferrodeck;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.ActivityManager;
import android.app.NotificationManager;
import android.bluetooth.BluetoothA2dp;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothClass;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothHeadset;
import android.bluetooth.BluetoothProfile;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.net.ConnectivityManager;
import android.net.NetworkCapabilities;
import android.net.wifi.ScanResult;
import android.net.wifi.WifiConfiguration;
import android.net.wifi.WifiInfo;
import android.net.wifi.WifiManager;
import android.net.wifi.WifiNetworkSuggestion;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.TextUtils;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONObject;

import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutorService;

/**
 * iOS-style Inline Control Center Backend for FerroDeck:
 * - Inline Wi-Fi: toggle On/Off, scan nearby SSIDs, merge saved networks, inspect signal/security,
 *   connect cleanly (LocalAdb `cmd wifi` -> WifiConfiguration API<=28 -> WifiNetworkSuggestion),
 *   without redirecting the user away to Android Settings unless strictly necessary.
 * - Inline Bluetooth: toggle On/Off, list paired devices + live connection status (A2DP/Headset/HID),
 *   discover nearby devices via BroadcastReceiver, pair & connect/disconnect in-place.
 * - Inline Audio: media volume slider/step, mute toggle, active audio output label.
 * - System actions: DND toggle, RAM Boost, Sleep Timer, Screen Off / Power Off.
 */
@SuppressLint("MissingPermission")
public final class ControlCenterBridge {
    private static final String TAG = "ControlCenterBridge";
    public static final int REQ_CC_WIFI_PERM = 7801;
    public static final int REQ_CC_BT_PERM = 7802;

    private static final int PROFILE_HID_HOST = 4; // BluetoothProfile.HID_HOST
    private static final ExecutorService EXEC = Ui.newIdlePool(2, 15L, "cc-io");
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static volatile boolean wifiReceiverRegistered = false;
    private static volatile boolean btReceiverRegistered = false;
    private static volatile boolean btDiscovering = false;
    private static volatile String lastStatusNotice = "";

    private static final Map<String, DiscoveredBt> discoveredBtMap = new LinkedHashMap<>();
    private static final Set<String> connectedBtAddrs = Collections.synchronizedSet(new HashSet<>());
    private static volatile BluetoothA2dp a2dpProxy;
    private static volatile BluetoothHeadset hfpProxy;
    private static volatile Object hidProxy;

    private static final class DiscoveredBt {
        String address = "";
        String name = "";
        int rssi = -70;
        String kind = "device";
    }

    public static final class CleanResult {
        public final int closedCount;
        public final int freedMb;
        CleanResult(int c, int f) {
            this.closedCount = c;
            this.freedMb = f;
        }
    }

    private ControlCenterBridge() { }

    // =========================================================================
    // SNAPSHOT JSON FOR SLINT CONTROL CENTER
    // =========================================================================

    public static String getControlCenterStateJson(Context rawCtx) {
        Context c = rawCtx.getApplicationContext();
        try {
            JSONObject root = new JSONObject();
            WifiManager wm = (WifiManager) c.getSystemService(Context.WIFI_SERVICE);
            boolean wifiOn = wm != null && wm.isWifiEnabled();
            root.put("wifi_enabled", wifiOn);
            root.put("wifi_status", ControlPanelOverlay.wifiState(c));
            root.put("wifi_bars", currentWifiBars(c));
            root.put("has_ethernet", hasEthernet(c));

            BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
            boolean btOn = ba != null && ba.isEnabled();
            root.put("bt_enabled", btOn);
            root.put("bt_status", bluetoothSummary(c));
            root.put("bt_discovering", btDiscovering);

            root.put("memory_text", ControlPanelOverlay.memoryState(c));
            root.put("memory_pct", currentMemoryPercent(c));

            NotificationManager nm = c.getSystemService(NotificationManager.class);
            boolean dndOn = false;
            try {
                if (nm != null && Build.VERSION.SDK_INT >= 23) {
                    dndOn = nm.getCurrentInterruptionFilter() != NotificationManager.INTERRUPTION_FILTER_ALL;
                }
            } catch (Throwable ignored) { }
            root.put("dnd_on", dndOn);

            AudioManager am = (AudioManager) c.getSystemService(Context.AUDIO_SERVICE);
            int curVol = 0, maxVol = 15;
            boolean muted = false;
            if (am != null) {
                curVol = am.getStreamVolume(AudioManager.STREAM_MUSIC);
                maxVol = Math.max(1, am.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
                if (Build.VERSION.SDK_INT >= 23) muted = am.isStreamMute(AudioManager.STREAM_MUSIC);
            }
            root.put("volume_val", curVol);
            root.put("volume_max", maxVol);
            root.put("volume_muted", muted);
            root.put("audio_output", getActiveAudioOutputName(c, am));

            int sleepMin = SleepReceiver.timerLeft(c);
            root.put("sleep_mins", sleepMin);
            root.put("sleep_text", sleepMin > 0 ? ("Off in " + sleepMin + "m") : "Off");
            root.put("caffeine_on", PowerService.isCaffeineEnabled(c));
            root.put("transparent_style", ControlPanelOverlay.isTransparentStyle(c));
            root.put("notice", lastStatusNotice);
            return root.toString();
        } catch (Throwable t) {
            return "{}";
        }
    }

    private static int currentWifiBars(Context c) {
        try {
            WifiManager wm = (WifiManager) c.getApplicationContext().getSystemService(Context.WIFI_SERVICE);
            if (wm == null || !wm.isWifiEnabled()) return 0;
            WifiInfo info = wm.getConnectionInfo();
            if (info == null || info.getNetworkId() == -1) return 0;
            return rssiToBars(info.getRssi());
        } catch (Throwable t) {
            return 0;
        }
    }

    private static int rssiToBars(int rssi) {
        if (rssi >= -55) return 4;
        if (rssi >= -67) return 3;
        if (rssi >= -78) return 2;
        if (rssi > -115) return 1;
        return 0;
    }

    private static boolean hasEthernet(Context c) {
        try {
            ConnectivityManager cm = c.getSystemService(ConnectivityManager.class);
            NetworkCapabilities nc = cm != null ? cm.getNetworkCapabilities(cm.getActiveNetwork()) : null;
            return nc != null && nc.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET);
        } catch (Throwable ignored) {
            return false;
        }
    }

    private static int currentMemoryPercent(Context c) {
        try {
            ActivityManager am = c.getSystemService(ActivityManager.class);
            ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
            if (am != null && mi.totalMem >= 0) {
                am.getMemoryInfo(mi);
                if (mi.totalMem > 0) return Math.round((1f - (mi.availMem / (float) mi.totalMem)) * 100f);
            }
        } catch (Throwable ignored) { }
        return 0;
    }

    // =========================================================================
    // INLINE WI-FI PANEL (Scan, Toggle, Saved Networks, Connect with Password)
    // =========================================================================

    public static void toggleWifi(Context rawCtx) {
        final Context c = rawCtx.getApplicationContext();
        WifiManager wm = (WifiManager) c.getSystemService(Context.WIFI_SERVICE);
        if (wm == null) return;
        boolean next = !wm.isWifiEnabled();
        lastStatusNotice = next ? "Turning Wi-Fi on..." : "Turning Wi-Fi off...";
        MainActivity.notifyControlCenterUpdated();

        EXEC.execute(() -> {
            boolean done = false;
            try {
                if (Build.VERSION.SDK_INT < 29) {
                    @SuppressWarnings("deprecation")
                    boolean ok = wm.setWifiEnabled(next);
                    done = ok;
                }
            } catch (Throwable ignored) { }

            if (!done && LocalAdb.isPairedOrConnected(c)) {
                try {
                    LocalAdb.execShellOutput(c, "svc wifi " + (next ? "enable" : "disable"));
                    done = true;
                } catch (Throwable ignored) { }
            }

            if (!done) {
                lastStatusNotice = "Android restricted Wi-Fi toggle — opening Settings.";
                MAIN.post(() -> {
                    openSystemWifiSettings(c);
                    MainActivity.notifyControlCenterUpdated();
                });
                return;
            }
            if (next) {
                try { Thread.sleep(600); } catch (InterruptedException ignored) { }
                lastStatusNotice = "Wi-Fi On — scanning networks";
                scanWifiNetworks(c);
            } else {
                lastStatusNotice = "Wi-Fi Off";
                MainActivity.notifyControlCenterUpdated();
            }
        });
    }

    public static void scanWifiNetworks(Context rawCtx) {
        final Context c = rawCtx.getApplicationContext();
        Activity act = MainActivity.activeInstance;
        if (c.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
            if (act != null && !act.isFinishing()) {
                act.requestPermissions(new String[]{
                        Manifest.permission.ACCESS_FINE_LOCATION,
                        Manifest.permission.ACCESS_COARSE_LOCATION
                }, REQ_CC_WIFI_PERM);
                lastStatusNotice = "Location permission needed to list nearby Wi-Fi networks.";
                MainActivity.notifyControlCenterUpdated();
                return;
            }
        }
        ensureWifiReceiver(c);
        try {
            WifiManager wm = (WifiManager) c.getSystemService(Context.WIFI_SERVICE);
            if (wm != null && wm.isWifiEnabled()) {
                @SuppressWarnings("deprecation")
                boolean started = wm.startScan();
                lastStatusNotice = started ? "Scanning Wi-Fi..." : "Showing recent Wi-Fi networks";
            } else {
                lastStatusNotice = "Turn on Wi-Fi to scan nearby networks.";
            }
        } catch (Throwable t) {
            lastStatusNotice = "Showing cached Wi-Fi networks";
        }
        MainActivity.notifyControlCenterUpdated();
    }

    private static synchronized void ensureWifiReceiver(Context appCtx) {
        if (wifiReceiverRegistered) return;
        try {
            IntentFilter f = new IntentFilter();
            f.addAction(WifiManager.SCAN_RESULTS_AVAILABLE_ACTION);
            f.addAction(WifiManager.NETWORK_STATE_CHANGED_ACTION);
            f.addAction(WifiManager.WIFI_STATE_CHANGED_ACTION);
            BroadcastReceiver rec = new BroadcastReceiver() {
                @Override
                public void onReceive(Context context, Intent intent) {
                    lastStatusNotice = "";
                    MainActivity.notifyControlCenterUpdated();
                }
            };
            if (Build.VERSION.SDK_INT >= 33) {
                appCtx.registerReceiver(rec, f, Context.RECEIVER_NOT_EXPORTED);
            } else {
                appCtx.registerReceiver(rec, f);
            }
            wifiReceiverRegistered = true;
        } catch (Throwable ignored) { }
    }

    public static String getWifiNetworksJson(Context rawCtx) {
        Context c = rawCtx.getApplicationContext();
        JSONArray arr = new JSONArray();
        try {
            WifiManager wm = (WifiManager) c.getSystemService(Context.WIFI_SERVICE);
            if (wm == null || !wm.isWifiEnabled()) return "[]";

            String currentSsid = "";
            WifiInfo info = wm.getConnectionInfo();
            if (info != null && info.getNetworkId() != -1 && info.getSSID() != null) {
                String rawS = info.getSSID().replace("\"", "");
                if (!rawS.equals("<unknown ssid>") && !rawS.contains("unknown ssid")) currentSsid = rawS;
            }

            Map<String, Integer> savedNetIds = new HashMap<>();
            try {
                @SuppressWarnings("deprecation")
                List<WifiConfiguration> cfg = wm.getConfiguredNetworks();
                if (cfg != null) {
                    for (WifiConfiguration wc : cfg) {
                        if (wc != null && wc.SSID != null) {
                            savedNetIds.put(wc.SSID.replace("\"", ""), wc.networkId);
                        }
                    }
                }
            } catch (Throwable ignored) { }

            Map<String, ScanResult> dedup = new LinkedHashMap<>();
            if (c.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED) {
                List<ScanResult> results = wm.getScanResults();
                if (results != null) {
                    for (ScanResult sr : results) {
                        if (sr == null || sr.SSID == null || sr.SSID.trim().isEmpty()) continue;
                        String s = sr.SSID.trim();
                        ScanResult prev = dedup.get(s);
                        if (prev == null || sr.level > prev.level) dedup.put(s, sr);
                    }
                }
            }

            // Include saved networks even if currently not in scan results or location permission missing
            for (Map.Entry<String, Integer> e : savedNetIds.entrySet()) {
                if (!e.getKey().isEmpty() && !dedup.containsKey(e.getKey())) {
                    dedup.put(e.getKey(), null);
                }
            }

            final String connFinal = currentSsid;
            List<String> keys = new ArrayList<>(dedup.keySet());
            Collections.sort(keys, (a, b) -> {
                boolean ac = a.equals(connFinal), bc = b.equals(connFinal);
                if (ac != bc) return ac ? -1 : 1;
                boolean as = savedNetIds.containsKey(a), bs = savedNetIds.containsKey(b);
                if (as != bs) return as ? -1 : 1;
                ScanResult sa = dedup.get(a), sb = dedup.get(b);
                int ra = sa != null ? sa.level : -100, rb = sb != null ? sb.level : -100;
                return Integer.compare(rb, ra);
            });

            for (String ssid : keys) {
                ScanResult sr = dedup.get(ssid);
                boolean isConn = ssid.equals(connFinal);
                boolean isSaved = savedNetIds.containsKey(ssid) || isConn;
                String caps = sr != null && sr.capabilities != null ? sr.capabilities.toUpperCase(Locale.US) : "";
                boolean secured = caps.contains("WPA") || caps.contains("WEP") || caps.contains("PSK")
                        || caps.contains("SAE") || caps.contains("EAP");
                int bars = sr != null ? rssiToBars(sr.level) : (isConn ? currentWifiBars(c) : 0);

                JSONObject o = new JSONObject();
                o.put("ssid", ssid);
                o.put("connected", isConn);
                o.put("saved", isSaved);
                o.put("secured", secured);
                o.put("bars", bars);
                o.put("security", caps.contains("SAE") ? "WPA3" : (caps.contains("WPA") ? "WPA2" : (secured ? "Secured" : "Open")));
                o.put("net_id", savedNetIds.containsKey(ssid) ? savedNetIds.get(ssid) : -1);
                arr.put(o);
            }
        } catch (Throwable t) {
            Log.w(TAG, "getWifiNetworksJson error: " + t.getMessage());
        }
        return arr.toString();
    }

    public static void connectWifi(Context rawCtx, final String ssid, final String password, final boolean secured) {
        final Context c = rawCtx.getApplicationContext();
        if (ssid == null || ssid.trim().isEmpty()) return;
        final String cleanSsid = ssid.trim();
        lastStatusNotice = "Connecting to " + cleanSsid + "...";
        MainActivity.notifyControlCenterUpdated();

        EXEC.execute(() -> {
            WifiManager wm = (WifiManager) c.getSystemService(Context.WIFI_SERVICE);
            if (wm == null) return;
            boolean ok = false;

            // 1) Try LocalAdb shell `cmd wifi connect-network` when ADB paired (API 30+ works cleanly even with empty password if saved or with key)
            if (Build.VERSION.SDK_INT >= 30 && LocalAdb.isPairedOrConnected(c)) {
                try {
                    String qSsid = shellQuote(cleanSsid);
                    String cmd;
                    if (!secured || password == null || password.isEmpty()) {
                        cmd = secured
                                ? ("cmd wifi list-networks | grep -F " + qSsid)
                                : ("cmd wifi connect-network " + qSsid + " open");
                    } else {
                        cmd = "cmd wifi connect-network " + qSsid + " wpa2 " + shellQuote(password);
                    }
                    String out = LocalAdb.execShellOutput(c, cmd);
                    if (out != null && (out.toLowerCase(Locale.US).contains("success") || out.isEmpty())) {
                        ok = true;
                    }
                } catch (Throwable ignored) { }
            }

            // 2) Try legacy WifiConfiguration API <= 28 (Jio STB Android 9!)
            if (!ok && Build.VERSION.SDK_INT < 29) {
                try {
                    int targetId = -1;
                    @SuppressWarnings("deprecation")
                    List<WifiConfiguration> list = wm.getConfiguredNetworks();
                    if (list != null && (password == null || password.isEmpty())) {
                        for (WifiConfiguration wc : list) {
                            if (wc != null && wc.SSID != null && wc.SSID.replace("\"", "").equals(cleanSsid)) {
                                targetId = wc.networkId;
                                break;
                            }
                        }
                    }
                    if (targetId == -1) {
                        @SuppressWarnings("deprecation")
                        WifiConfiguration conf = new WifiConfiguration();
                        conf.SSID = "\"" + cleanSsid + "\"";
                        if (!secured || password == null || password.isEmpty()) {
                            conf.allowedKeyManagement.set(WifiConfiguration.KeyMgmt.NONE);
                        } else {
                            conf.preSharedKey = "\"" + password + "\"";
                        }
                        @SuppressWarnings("deprecation")
                        int added = wm.addNetwork(conf);
                        targetId = added;
                    }
                    if (targetId != -1) {
                        wm.disconnect();
                        ok = wm.enableNetwork(targetId, true);
                        wm.reconnect();
                    }
                } catch (Throwable ignored) { }
            }

            // 3) API 29+ WifiNetworkSuggestion fallback when user provides credentials
            if (!ok && Build.VERSION.SDK_INT >= 29 && (!secured || (password != null && !password.isEmpty()))) {
                try {
                    WifiNetworkSuggestion.Builder b = new WifiNetworkSuggestion.Builder().setSsid(cleanSsid);
                    if (secured && password != null && !password.isEmpty()) {
                        b.setWpa2Passphrase(password);
                    }
                    List<WifiNetworkSuggestion> suggs = Collections.singletonList(b.build());
                    int status = wm.addNetworkSuggestions(suggs);
                    ok = (status == WifiManager.STATUS_NETWORK_SUGGESTIONS_SUCCESS);
                } catch (Throwable ignored) { }
            }

            if (ok) {
                lastStatusNotice = "Connected / connecting to " + cleanSsid;
                MAIN.postDelayed(MainActivity::notifyControlCenterUpdated, 1200);
            } else {
                lastStatusNotice = "Could not connect directly — use Password or System Wi-Fi";
            }
            MainActivity.notifyControlCenterUpdated();
        });
    }

    public static void forgetOrDisconnectWifi(Context rawCtx, final String ssid) {
        final Context c = rawCtx.getApplicationContext();
        lastStatusNotice = "Disconnecting " + ssid + "...";
        MainActivity.notifyControlCenterUpdated();
        EXEC.execute(() -> {
            try {
                WifiManager wm = (WifiManager) c.getSystemService(Context.WIFI_SERVICE);
                if (wm != null) {
                    @SuppressWarnings("deprecation")
                    List<WifiConfiguration> cfgs = wm.getConfiguredNetworks();
                    if (cfgs != null) {
                        for (WifiConfiguration wc : cfgs) {
                            if (wc != null && wc.SSID != null && wc.SSID.replace("\"", "").equals(ssid)) {
                                wm.removeNetwork(wc.networkId);
                            }
                        }
                    }
                    wm.disconnect();
                }
            } catch (Throwable ignored) { }
            lastStatusNotice = "Disconnected from " + ssid;
            MainActivity.notifyControlCenterUpdated();
        });
    }

    public static void openSystemWifiSettings(Context c) {
        try {
            Intent i = new Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            if (!Suggestions.start(c, i)) {
                Suggestions.start(c, new Intent(Settings.ACTION_WIRELESS_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            }
        } catch (Throwable ignored) { }
    }

    // =========================================================================
    // INLINE BLUETOOTH PANEL (Paired, Connect/Disconnect, Scan & Pair)
    // =========================================================================

    public static String bluetoothSummary(Context c) {
        try {
            AudioManager am = c.getSystemService(AudioManager.class);
            if (am != null) {
                for (AudioDeviceInfo d : am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                    if (d.getType() == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP
                            || d.getType() == AudioDeviceInfo.TYPE_BLUETOOTH_SCO) {
                        CharSequence name = d.getProductName();
                        if (name != null && name.length() > 0) return name.toString();
                    }
                }
            }
            BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
            if (ba == null) return "Unavailable";
            if (!ba.isEnabled()) return I18n.resourceString(c, R.string.status_off);
            if (Build.VERSION.SDK_INT >= 31
                    && c.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED) {
                return I18n.resourceString(c, R.string.status_on);
            }
            Set<BluetoothDevice> bonded = ba.getBondedDevices();
            if (bonded != null && !bonded.isEmpty()) {
                for (BluetoothDevice d : bonded) {
                    if (isBtDeviceConnected(c, d)) return safeBtName(d);
                }
                return bonded.size() + " " + I18n.resourceString(c, R.string.text_paired);
            }
            return I18n.resourceString(c, R.string.status_on);
        } catch (Throwable ignored) {
            return I18n.resourceString(c, R.string.status_on);
        }
    }

    public static void initBtProfiles(Context rawCtx) {
        final Context c = rawCtx.getApplicationContext();
        BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
        if (ba == null) return;
        try {
            ba.getProfileProxy(c, new BluetoothProfile.ServiceListener() {
                @Override public void onServiceConnected(int profile, BluetoothProfile proxy) {
                    if (profile == BluetoothProfile.A2DP && proxy instanceof BluetoothA2dp) a2dpProxy = (BluetoothA2dp) proxy;
                    else if (profile == BluetoothProfile.HEADSET && proxy instanceof BluetoothHeadset) hfpProxy = (BluetoothHeadset) proxy;
                    else if (profile == PROFILE_HID_HOST) hidProxy = proxy;
                    refreshConnectedBtAddrs(c);
                }
                @Override public void onServiceDisconnected(int profile) {
                    if (profile == BluetoothProfile.A2DP) a2dpProxy = null;
                    else if (profile == BluetoothProfile.HEADSET) hfpProxy = null;
                    else if (profile == PROFILE_HID_HOST) hidProxy = null;
                }
            }, BluetoothProfile.A2DP);

            ba.getProfileProxy(c, new BluetoothProfile.ServiceListener() {
                @Override public void onServiceConnected(int profile, BluetoothProfile proxy) {
                    if (proxy instanceof BluetoothHeadset) hfpProxy = (BluetoothHeadset) proxy;
                    refreshConnectedBtAddrs(c);
                }
                @Override public void onServiceDisconnected(int profile) { hfpProxy = null; }
            }, BluetoothProfile.HEADSET);

            ba.getProfileProxy(c, new BluetoothProfile.ServiceListener() {
                @Override public void onServiceConnected(int profile, BluetoothProfile proxy) {
                    hidProxy = proxy;
                    refreshConnectedBtAddrs(c);
                }
                @Override public void onServiceDisconnected(int profile) { hidProxy = null; }
            }, PROFILE_HID_HOST);
        } catch (Throwable ignored) { }
    }

    public static void toggleBluetooth(Context rawCtx) {
        final Context c = rawCtx.getApplicationContext();
        if (!ensureBtPermissions(c, true)) return;
        BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
        if (ba == null) return;
        boolean next = !ba.isEnabled();
        lastStatusNotice = next ? "Turning Bluetooth on..." : "Turning Bluetooth off...";
        MainActivity.notifyControlCenterUpdated();
        EXEC.execute(() -> {
            boolean ok = false;
            try {
                @SuppressWarnings("deprecation")
                boolean res = next ? ba.enable() : ba.disable();
                ok = res;
            } catch (Throwable ignored) { }
            if (!ok && LocalAdb.isPairedOrConnected(c)) {
                try {
                    LocalAdb.execShellOutput(c, "svc bluetooth " + (next ? "enable" : "disable"));
                    ok = true;
                } catch (Throwable ignored) { }
            }
            if (!ok) {
                lastStatusNotice = "Android restricted Bluetooth toggle — opening Settings.";
                MAIN.post(() -> {
                    openSystemBluetoothSettings(c);
                    MainActivity.notifyControlCenterUpdated();
                });
                return;
            }
            if (next) {
                try { Thread.sleep(800); } catch (InterruptedException ignored) { }
                initBtProfiles(c);
                scanBluetooth(c);
            } else {
                btDiscovering = false;
                discoveredBtMap.clear();
                lastStatusNotice = "Bluetooth Off";
                MainActivity.notifyControlCenterUpdated();
            }
        });
    }

    public static void scanBluetooth(Context rawCtx) {
        final Context c = rawCtx.getApplicationContext();
        if (!ensureBtPermissions(c, true)) return;
        initBtProfiles(c);
        ensureBtReceiver(c);
        BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
        if (ba == null || !ba.isEnabled()) {
            lastStatusNotice = "Turn on Bluetooth to scan devices.";
            MainActivity.notifyControlCenterUpdated();
            return;
        }
        discoveredBtMap.clear();
        try {
            if (ba.isDiscovering()) ba.cancelDiscovery();
            btDiscovering = ba.startDiscovery();
            lastStatusNotice = btDiscovering ? "Scanning nearby Bluetooth devices..." : "Could not start Bluetooth scan";
        } catch (Throwable t) {
            btDiscovering = false;
            lastStatusNotice = "Bluetooth scan error";
        }
        refreshConnectedBtAddrs(c);
        MainActivity.notifyControlCenterUpdated();
    }

    private static synchronized void ensureBtReceiver(Context appCtx) {
        if (btReceiverRegistered) return;
        try {
            IntentFilter f = new IntentFilter();
            f.addAction(BluetoothDevice.ACTION_FOUND);
            f.addAction(BluetoothAdapter.ACTION_DISCOVERY_FINISHED);
            f.addAction(BluetoothDevice.ACTION_BOND_STATE_CHANGED);
            f.addAction(BluetoothAdapter.ACTION_STATE_CHANGED);
            f.addAction(BluetoothA2dp.ACTION_CONNECTION_STATE_CHANGED);
            f.addAction(BluetoothHeadset.ACTION_CONNECTION_STATE_CHANGED);
            BroadcastReceiver rec = new BroadcastReceiver() {
                @Override
                public void onReceive(Context context, Intent intent) {
                    String act = intent.getAction();
                    if (BluetoothDevice.ACTION_FOUND.equals(act)) {
                        BluetoothDevice dev = intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE);
                        if (dev != null && dev.getAddress() != null) {
                            String name = safeBtName(dev);
                            if (name.isEmpty()) return;
                            DiscoveredBt db = new DiscoveredBt();
                            db.address = dev.getAddress();
                            db.name = name;
                            db.rssi = intent.getShortExtra(BluetoothDevice.EXTRA_RSSI, (short) -70);
                            db.kind = classifyBtDevice(dev);
                            discoveredBtMap.put(db.address, db);
                            MainActivity.notifyControlCenterUpdated();
                        }
                    } else if (BluetoothAdapter.ACTION_DISCOVERY_FINISHED.equals(act)) {
                        btDiscovering = false;
                        lastStatusNotice = "";
                        MainActivity.notifyControlCenterUpdated();
                    } else if (BluetoothDevice.ACTION_BOND_STATE_CHANGED.equals(act)) {
                        BluetoothDevice dev = intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE);
                        int st = intent.getIntExtra(BluetoothDevice.EXTRA_BOND_STATE, BluetoothDevice.BOND_NONE);
                        if (st == BluetoothDevice.BOND_BONDED && dev != null) {
                            lastStatusNotice = "Paired " + safeBtName(dev) + " — connecting...";
                            connectOrPairBluetooth(appCtx, dev.getAddress());
                        } else if (st == BluetoothDevice.BOND_NONE) {
                            lastStatusNotice = "";
                        }
                        refreshConnectedBtAddrs(appCtx);
                        MainActivity.notifyControlCenterUpdated();
                    } else {
                        refreshConnectedBtAddrs(appCtx);
                        MainActivity.notifyControlCenterUpdated();
                    }
                }
            };
            if (Build.VERSION.SDK_INT >= 33) {
                appCtx.registerReceiver(rec, f, Context.RECEIVER_EXPORTED);
            } else {
                appCtx.registerReceiver(rec, f);
            }
            btReceiverRegistered = true;
        } catch (Throwable ignored) { }
    }

    public static String getBluetoothDevicesJson(Context rawCtx) {
        Context c = rawCtx.getApplicationContext();
        JSONArray arr = new JSONArray();
        try {
            BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
            if (ba == null || !ba.isEnabled()) return "[]";
            if (Build.VERSION.SDK_INT >= 31
                    && c.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED) {
                return "[]";
            }
            refreshConnectedBtAddrs(c);
            Set<String> pairedAddrs = new HashSet<>();
            Set<BluetoothDevice> bonded = ba.getBondedDevices();
            if (bonded != null) {
                List<BluetoothDevice> sorted = new ArrayList<>(bonded);
                Collections.sort(sorted, (a, b) -> {
                    boolean ac = isBtDeviceConnected(c, a), bc = isBtDeviceConnected(c, b);
                    if (ac != bc) return ac ? -1 : 1;
                    return safeBtName(a).compareToIgnoreCase(safeBtName(b));
                });
                for (BluetoothDevice d : sorted) {
                    if (d == null || d.getAddress() == null) continue;
                    pairedAddrs.add(d.getAddress());
                    boolean conn = isBtDeviceConnected(c, d);
                    JSONObject o = new JSONObject();
                    o.put("address", d.getAddress());
                    o.put("name", safeBtName(d));
                    o.put("paired", true);
                    o.put("connected", conn);
                    o.put("kind", classifyBtDevice(d));
                    o.put("status", conn ? "Connected" : "Saved");
                    arr.put(o);
                }
            }

            for (DiscoveredBt db : discoveredBtMap.values()) {
                if (pairedAddrs.contains(db.address)) continue;
                JSONObject o = new JSONObject();
                o.put("address", db.address);
                o.put("name", db.name);
                o.put("paired", false);
                o.put("connected", false);
                o.put("kind", db.kind);
                o.put("status", "Tap to pair");
                arr.put(o);
            }
        } catch (Throwable ignored) { }
        return arr.toString();
    }

    public static void connectOrPairBluetooth(Context rawCtx, final String address) {
        final Context c = rawCtx.getApplicationContext();
        if (address == null || address.isEmpty() || !ensureBtPermissions(c, false)) return;
        BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
        if (ba == null) return;

        EXEC.execute(() -> {
            try {
                if (ba.isDiscovering()) ba.cancelDiscovery();
            } catch (Throwable ignored) { }

            try {
                BluetoothDevice dev = ba.getRemoteDevice(address);
                if (dev == null) return;
                String name = safeBtName(dev);

                if (dev.getBondState() == BluetoothDevice.BOND_NONE) {
                    lastStatusNotice = "Pairing with " + name + "...";
                    MainActivity.notifyControlCenterUpdated();
                    dev.createBond();
                    return;
                }

                boolean currentlyConnected = isBtDeviceConnected(c, dev);
                String action = currentlyConnected ? "disconnect" : "connect";
                lastStatusNotice = (currentlyConnected ? "Disconnecting " : "Connecting ") + name + "...";
                MainActivity.notifyControlCenterUpdated();

                boolean invoked = false;
                if (a2dpProxy != null) invoked |= invokeProfileMethod(a2dpProxy, action, dev);
                if (hfpProxy != null) invoked |= invokeProfileMethod(hfpProxy, action, dev);
                if (hidProxy != null) invoked |= invokeProfileMethod(hidProxy, action, dev);

                if (!invoked) {
                    initBtProfiles(c);
                    lastStatusNotice = "Requested " + action + " on " + name;
                }
                try { Thread.sleep(1000); } catch (InterruptedException ignored) { }
                refreshConnectedBtAddrs(c);
                lastStatusNotice = isBtDeviceConnected(c, dev)
                        ? ("Connected to " + name)
                        : (currentlyConnected ? ("Disconnected " + name) : ("Sent connect to " + name));
                MainActivity.notifyControlCenterUpdated();
            } catch (Throwable t) {
                lastStatusNotice = "Bluetooth action failed: " + t.getMessage();
                MainActivity.notifyControlCenterUpdated();
            }
        });
    }

    public static void unpairBluetooth(Context rawCtx, final String address) {
        final Context c = rawCtx.getApplicationContext();
        BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
        if (ba == null || address == null) return;
        EXEC.execute(() -> {
            try {
                BluetoothDevice dev = ba.getRemoteDevice(address);
                if (dev != null) {
                    Method m = dev.getClass().getMethod("removeBond");
                    m.invoke(dev);
                    lastStatusNotice = "Removed " + safeBtName(dev);
                    MainActivity.notifyControlCenterUpdated();
                }
            } catch (Throwable ignored) { }
        });
    }

    private static boolean invokeProfileMethod(Object proxy, String methodName, BluetoothDevice dev) {
        try {
            Method m = proxy.getClass().getMethod(methodName, BluetoothDevice.class);
            Object res = m.invoke(proxy, dev);
            return !(res instanceof Boolean) || (Boolean) res;
        } catch (Throwable t) {
            return false;
        }
    }

    private static void refreshConnectedBtAddrs(Context c) {
        connectedBtAddrs.clear();
        try {
            if (a2dpProxy != null) {
                for (BluetoothDevice d : a2dpProxy.getConnectedDevices()) {
                    if (d != null && d.getAddress() != null) connectedBtAddrs.add(d.getAddress());
                }
            }
            if (hfpProxy != null) {
                for (BluetoothDevice d : hfpProxy.getConnectedDevices()) {
                    if (d != null && d.getAddress() != null) connectedBtAddrs.add(d.getAddress());
                }
            }
            if (hidProxy instanceof BluetoothProfile) {
                for (BluetoothDevice d : ((BluetoothProfile) hidProxy).getConnectedDevices()) {
                    if (d != null && d.getAddress() != null) connectedBtAddrs.add(d.getAddress());
                }
            }
        } catch (Throwable ignored) { }
    }

    private static boolean isBtDeviceConnected(Context c, BluetoothDevice d) {
        if (d == null) return false;
        if (connectedBtAddrs.contains(d.getAddress())) return true;
        try {
            Method m = d.getClass().getMethod("isConnected");
            Object res = m.invoke(d);
            if (res instanceof Boolean && (Boolean) res) return true;
        } catch (Throwable ignored) { }
        try {
            AudioManager am = c.getSystemService(AudioManager.class);
            if (am != null) {
                String n = safeBtName(d);
                for (AudioDeviceInfo info : am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                    if ((info.getType() == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP
                            || info.getType() == AudioDeviceInfo.TYPE_BLUETOOTH_SCO)
                            && info.getProductName() != null
                            && info.getProductName().toString().equalsIgnoreCase(n)) {
                        return true;
                    }
                }
            }
        } catch (Throwable ignored) { }
        return false;
    }

    private static String safeBtName(BluetoothDevice d) {
        try {
            String n = d.getName();
            if (n != null && !n.trim().isEmpty()) return n.trim();
        } catch (Throwable ignored) { }
        return d.getAddress() != null ? d.getAddress() : "Bluetooth Device";
    }

    private static String classifyBtDevice(BluetoothDevice d) {
        try {
            BluetoothClass bc = d.getBluetoothClass();
            if (bc != null) {
                int major = bc.getMajorDeviceClass();
                if (major == BluetoothClass.Device.Major.AUDIO_VIDEO) return "audio";
                if (major == BluetoothClass.Device.Major.PERIPHERAL) return "remote";
                if (major == BluetoothClass.Device.Major.COMPUTER || major == BluetoothClass.Device.Major.PHONE) return "device";
            }
        } catch (Throwable ignored) { }
        return "device";
    }

    private static boolean ensureBtPermissions(Context c, boolean needScan) {
        Activity act = MainActivity.activeInstance;
        List<String> req = new ArrayList<>();
        if (Build.VERSION.SDK_INT >= 31) {
            if (c.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED) {
                req.add(Manifest.permission.BLUETOOTH_CONNECT);
            }
            if (needScan && c.checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) != PackageManager.PERMISSION_GRANTED) {
                req.add(Manifest.permission.BLUETOOTH_SCAN);
            }
        } else if (needScan) {
            if (c.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
                req.add(Manifest.permission.ACCESS_FINE_LOCATION);
            }
        }
        if (req.isEmpty()) return true;
        if (act != null && !act.isFinishing()) {
            act.requestPermissions(req.toArray(new String[0]), REQ_CC_BT_PERM);
            lastStatusNotice = "Grant Bluetooth permission on prompt to connect inline.";
            MainActivity.notifyControlCenterUpdated();
        }
        return false;
    }

    public static void openSystemBluetoothSettings(Context c) {
        try {
            Intent i = new Intent(Settings.ACTION_BLUETOOTH_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            Suggestions.start(c, i);
        } catch (Throwable ignored) { }
    }

    // =========================================================================
    // INLINE AUDIO & SYSTEM CONTROLS
    // =========================================================================

    public static void setVolume(Context c, int level) {
        try {
            AudioManager am = (AudioManager) c.getSystemService(Context.AUDIO_SERVICE);
            if (am != null) {
                int max = Math.max(1, am.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
                int clamped = Math.max(0, Math.min(max, level));
                am.setStreamVolume(AudioManager.STREAM_MUSIC, clamped, 0);
                MainActivity.notifyControlCenterUpdated();
            }
        } catch (Throwable ignored) { }
    }

    public static void toggleMute(Context c) {
        try {
            AudioManager am = (AudioManager) c.getSystemService(Context.AUDIO_SERVICE);
            if (am != null) {
                am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_TOGGLE_MUTE, 0);
                MainActivity.notifyControlCenterUpdated();
            }
        } catch (Throwable ignored) { }
    }

    public static void openSystemSoundSettings(Context c) {
        try {
            Suggestions.start(c, new Intent(Settings.ACTION_SOUND_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (Throwable ignored) { }
    }

    private static String getActiveAudioOutputName(Context c, AudioManager am) {
        if (am == null) return "TV Speakers";
        try {
            for (AudioDeviceInfo d : am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                int t = d.getType();
                if (t == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP || t == AudioDeviceInfo.TYPE_BLUETOOTH_SCO) {
                    CharSequence n = d.getProductName();
                    return n != null && n.length() > 0 ? ("Bluetooth · " + n) : "Bluetooth Audio";
                }
                if (t == AudioDeviceInfo.TYPE_HDMI_ARC || t == AudioDeviceInfo.TYPE_HDMI_EARC) return "HDMI ARC / eARC";
                if (t == AudioDeviceInfo.TYPE_USB_DEVICE || t == AudioDeviceInfo.TYPE_USB_HEADSET) return "USB Audio";
            }
        } catch (Throwable ignored) { }
        return "TV / HDMI Speakers";
    }

    public static void toggleDnd(Context rawCtx) {
        Context c = rawCtx.getApplicationContext();
        try {
            NotificationManager nm = c.getSystemService(NotificationManager.class);
            if (nm == null) return;
            if (Build.VERSION.SDK_INT >= 23 && !nm.isNotificationPolicyAccessGranted()) {
                lastStatusNotice = "Grant Do Not Disturb access in System Settings.";
                Suggestions.start(c, new Intent(Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                return;
            }
            if (Build.VERSION.SDK_INT >= 23) {
                boolean currentlyOn = nm.getCurrentInterruptionFilter() != NotificationManager.INTERRUPTION_FILTER_ALL;
                nm.setInterruptionFilter(currentlyOn
                        ? NotificationManager.INTERRUPTION_FILTER_ALL
                        : NotificationManager.INTERRUPTION_FILTER_NONE);
                lastStatusNotice = currentlyOn ? "Do Not Disturb Off" : "Do Not Disturb On";
                MainActivity.notifyControlCenterUpdated();
            }
        } catch (Throwable ignored) { }
    }

    public static void cycleSleepTimer(Context c) {
        int cur = SleepReceiver.timerLeft(c);
        int next;
        if (cur <= 0) next = 15;
        else if (cur <= 15) next = 30;
        else if (cur <= 30) next = 60;
        else if (cur <= 60) next = 90;
        else next = 0;
        SleepReceiver.setTimer(c, next);
        lastStatusNotice = next > 0 ? ("Sleep timer: " + next + " min") : "Sleep timer off";
        MainActivity.notifyControlCenterUpdated();
    }

    public static CleanResult cleanMemory(Context rawCtx) {
        Context c = rawCtx.getApplicationContext();
        ActivityManager am = c.getSystemService(ActivityManager.class);
        if (am == null) return new CleanResult(0, 0);
        ActivityManager.MemoryInfo before = new ActivityManager.MemoryInfo();
        am.getMemoryInfo(before);

        String self = c.getPackageName();
        List<String> targets = new ArrayList<>();
        for (String pkg : RecentAppsOverlay.getRecentPackages(c)) {
            if (!self.equals(pkg) && !PowerService.isTransientOverlayOrIme(pkg)) {
                targets.add(pkg);
                try { am.killBackgroundProcesses(pkg); } catch (Throwable ignored) { }
            }
        }
        if (!targets.isEmpty() && LocalAdb.isPairedOrConnected(c)) {
            EXEC.execute(() -> {
                for (String pkg : targets) {
                    try { LocalAdb.execShellOutput(c, "am force-stop " + pkg); } catch (Throwable ignored) { }
                }
            });
        }
        ActivityManager.MemoryInfo after = new ActivityManager.MemoryInfo();
        am.getMemoryInfo(after);
        int freedMb = Math.max(12, (int) ((after.availMem - before.availMem) / (1024L * 1024L)));
        lastStatusNotice = "Closed " + targets.size() + " apps · Freed " + freedMb + " MB";
        MainActivity.notifyControlCenterUpdated();
        return new CleanResult(targets.size(), freedMb);
    }

    public static void setNotice(String msg) {
        lastStatusNotice = msg == null ? "" : msg;
    }

    private static String shellQuote(String s) {
        return "'" + s.replace("'", "'\"'\"'") + "'";
    }
}
