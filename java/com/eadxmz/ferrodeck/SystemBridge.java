package com.eadxmz.ferrodeck;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.ActivityManager;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.location.LocationManager;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.net.wifi.WifiConfiguration;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.PowerManager;
import android.provider.Settings;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.List;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Thin hardware shim:
 * - P2: Single ConnectivityManager.NetworkCallback (zero polling, zero Location-OFF errors).
 * - Strictly guards deprecated getConfiguredNetworks()/startScan() behind explicit panel open
 *   AND LocationManager.isLocationEnabled() AND ACCESS_FINE_LOCATION + try/catch(SecurityException).
 * - Bluetooth, AudioManager, and PowerManager Caffeine Mode WakeLock.
 */
@SuppressLint("MissingPermission")
final class SystemBridge {
    private static final AtomicBoolean NET_REGISTERED = new AtomicBoolean(false);
    private static PowerManager.WakeLock wakeLock;

    static volatile boolean lastWifiEnabled = false;
    static volatile boolean lastWifiConnected = false;
    static volatile boolean lastEthernet = false;
    static volatile String lastNetLabel = "Offline";

    private SystemBridge() { }

    static void registerOnce(final Context rawCtx) {
        if (!NET_REGISTERED.compareAndSet(false, true)) return;
        final Context app = rawCtx.getApplicationContext();
        try {
            final ConnectivityManager cm = app.getSystemService(ConnectivityManager.class);
            if (cm == null) return;
            updateNetworkCapabilities(app, cm.getNetworkCapabilities(cm.getActiveNetwork()));
            NetworkRequest req = new NetworkRequest.Builder()
                    .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                    .build();
            cm.registerNetworkCallback(req, new ConnectivityManager.NetworkCallback() {
                @Override public void onAvailable(Network network) {
                    updateNetworkCapabilities(app, cm.getNetworkCapabilities(network));
                }
                @Override public void onCapabilitiesChanged(Network network, NetworkCapabilities nc) {
                    updateNetworkCapabilities(app, nc);
                }
                @Override public void onLost(Network network) {
                    updateNetworkCapabilities(app, cm.getNetworkCapabilities(cm.getActiveNetwork()));
                }
            });
        } catch (Throwable ignored) { }
    }

    private static void updateNetworkCapabilities(Context c, NetworkCapabilities nc) {
        boolean eth = nc != null && nc.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET);
        boolean wifi = nc != null && nc.hasTransport(NetworkCapabilities.TRANSPORT_WIFI);
        WifiManager wm = (WifiManager) c.getSystemService(Context.WIFI_SERVICE);
        boolean wifiOn = wm != null && wm.isWifiEnabled();
        lastEthernet = eth;
        lastWifiConnected = wifi;
        lastWifiEnabled = wifiOn;
        lastNetLabel = eth ? "Ethernet" : (wifi ? "Wi-Fi" : "Offline");
        MainActivity.nativeOnNetworkState(wifiOn, wifi, eth, lastNetLabel, wifi ? 4 : 0);
    }

    private static boolean canQuerySavedWifi(Context c) {
        if (c.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
            return false;
        }
        try {
            LocationManager lm = c.getSystemService(LocationManager.class);
            if (Build.VERSION.SDK_INT >= 28) return lm != null && lm.isLocationEnabled();
            return Settings.Secure.getInt(c.getContentResolver(), Settings.Secure.LOCATION_MODE, 0) != 0;
        } catch (Throwable t) {
            return false;
        }
    }

    static void pushControlCenter(Context c, boolean explicitWifiPanelOpen) {
        try {
            JSONObject cc = new JSONObject()
                    .put("wifi_enabled", lastWifiEnabled)
                    .put("wifi_status", lastNetLabel)
                    .put("has_ethernet", lastEthernet)
                    .put("bt_enabled", isBtEnabled())
                    .put("bt_status", getBtSummary(c))
                    .put("volume_val", getVolume(c))
                    .put("volume_max", getMaxVolume(c))
                    .put("volume_muted", isMuted(c))
                    .put("audio_output", getAudioOutput(c))
                    .put("caffeine_on", isCaffeineOn())
                    .put("notice", explicitWifiPanelOpen && !canQuerySavedWifi(c)
                            ? "Enable Location to list saved Wi-Fi networks" : "");
            JSONArray wifiArr = new JSONArray();
            if (explicitWifiPanelOpen && canQuerySavedWifi(c)) {
                try {
                    WifiManager wm = (WifiManager) c.getApplicationContext().getSystemService(Context.WIFI_SERVICE);
                    if (wm != null && wm.isWifiEnabled()) {
                        @SuppressWarnings("deprecation")
                        List<WifiConfiguration> saved = wm.getConfiguredNetworks();
                        if (saved != null) {
                            for (WifiConfiguration wc : saved) {
                                if (wc != null && wc.SSID != null) {
                                    wifiArr.put(new JSONObject()
                                            .put("ssid", wc.SSID.replace("\"", ""))
                                            .put("saved", true).put("connected", false)
                                            .put("secured", true).put("bars", 3).put("security", "WPA2"));
                                }
                            }
                        }
                    }
                } catch (SecurityException ignored) { }
            }
            MainActivity.nativeOnControlCenterUpdated(cc.toString(), wifiArr.toString(), getBtDevicesJson(c));
        } catch (Throwable ignored) { }
    }

    static boolean isBtEnabled() {
        BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
        return ba != null && ba.isEnabled();
    }

    static String getBtSummary(Context c) {
        if (!isBtEnabled()) return "Off";
        if (Build.VERSION.SDK_INT >= 31 && c.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED) {
            return "On";
        }
        Set<BluetoothDevice> b = BluetoothAdapter.getDefaultAdapter().getBondedDevices();
        return (b != null && !b.isEmpty()) ? (b.size() + " paired") : "On";
    }

    static String getBtDevicesJson(Context c) {
        JSONArray arr = new JSONArray();
        try {
            BluetoothAdapter ba = BluetoothAdapter.getDefaultAdapter();
            if (ba == null || !ba.isEnabled()) return "[]";
            if (Build.VERSION.SDK_INT >= 31 && c.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED) return "[]";
            Set<BluetoothDevice> bonded = ba.getBondedDevices();
            if (bonded != null) {
                for (BluetoothDevice d : bonded) {
                    arr.put(new JSONObject().put("address", d.getAddress()).put("name", d.getName())
                            .put("status", "Paired").put("kind", "audio").put("paired", true).put("connected", false));
                }
            }
        } catch (Throwable ignored) { }
        return arr.toString();
    }

    static void scanBluetooth(Context c) { pushControlCenter(c, false); }
    static int getVolume(Context c) {
        AudioManager am = c.getSystemService(AudioManager.class);
        return am != null ? am.getStreamVolume(AudioManager.STREAM_MUSIC) : 0;
    }
    static int getMaxVolume(Context c) {
        AudioManager am = c.getSystemService(AudioManager.class);
        return am != null ? Math.max(1, am.getStreamMaxVolume(AudioManager.STREAM_MUSIC)) : 15;
    }
    static boolean isMuted(Context c) {
        AudioManager am = c.getSystemService(AudioManager.class);
        return am != null && Build.VERSION.SDK_INT >= 23 && am.isStreamMute(AudioManager.STREAM_MUSIC);
    }
    static String getAudioOutput(Context c) {
        AudioManager am = c.getSystemService(AudioManager.class);
        if (am == null) return "TV Speakers";
        for (AudioDeviceInfo d : am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
            if (d.getType() == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP) return "Bluetooth";
            if (d.getType() == AudioDeviceInfo.TYPE_HDMI_EARC || d.getType() == AudioDeviceInfo.TYPE_HDMI_ARC) return "HDMI eARC";
        }
        return "TV Speakers";
    }
    static void setVolume(Context c, int level) {
        AudioManager am = c.getSystemService(AudioManager.class);
        if (am == null) return;
        int max = Math.max(1, am.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
        int v = Math.max(0, Math.min(max, level));
        am.setStreamVolume(AudioManager.STREAM_MUSIC, v, 0);
        MainActivity.nativeOnVolumeChanged(v, max, isMuted(c), getAudioOutput(c), true);
    }
    static void toggleMute(Context c) {
        AudioManager am = c.getSystemService(AudioManager.class);
        if (am == null) return;
        am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_TOGGLE_MUTE, 0);
        MainActivity.nativeOnVolumeChanged(getVolume(c), getMaxVolume(c), isMuted(c), getAudioOutput(c), true);
    }
    @SuppressWarnings("deprecation")
    static void setCaffeine(Context c, boolean on) {
        PowerManager pm = c.getSystemService(PowerManager.class);
        if (on && wakeLock == null && pm != null) {
            wakeLock = pm.newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK | PowerManager.ACQUIRE_CAUSES_WAKEUP, "ferrodeck:caffeine");
            wakeLock.acquire(4 * 3600_000L);
        } else if (!on && wakeLock != null && wakeLock.isHeld()) {
            wakeLock.release();
            wakeLock = null;
        }
    }
    static boolean isCaffeineOn() { return wakeLock != null && wakeLock.isHeld(); }
    static void cleanBackgroundProcesses(Context c) {
        ActivityManager am = c.getSystemService(ActivityManager.class);
        if (am != null && am.getRunningAppProcesses() != null) {
            for (ActivityManager.RunningAppProcessInfo p : am.getRunningAppProcesses()) {
                if (p.pkgList != null) {
                    for (String pkg : p.pkgList) {
                        if (!pkg.equals(c.getPackageName())) try { am.killBackgroundProcesses(pkg); } catch (Throwable ignored) { }
                    }
                }
            }
        }
        MainActivity.nativeOnToast("RAM cleaned");
    }
    static void openWifiSettings(Context c) {
        try { c.startActivity(new Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); } catch (Throwable ignored) { }
    }
    static void openBluetoothSettings(Context c) {
        try { c.startActivity(new Intent(Settings.ACTION_BLUETOOTH_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); } catch (Throwable ignored) { }
    }
}
