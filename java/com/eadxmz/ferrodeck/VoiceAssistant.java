package com.eadxmz.ferrodeck;

import android.Manifest;
import android.app.Activity;
import android.app.Instrumentation;
import android.app.SearchManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.content.pm.ServiceInfo;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.graphics.drawable.GradientDrawable;
import android.media.AudioAttributes;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.speech.RecognitionListener;
import android.speech.RecognitionService;
import android.speech.RecognizerIntent;
import android.speech.SpeechRecognizer;
import android.speech.tts.TextToSpeech;
import android.util.Log;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Fixed & expanded Jio STB / Android TV Voice Assistant for FerroDeck:
 * - Resolves explicit RecognitionService via &lt;queries&gt; + Activity context (fixes ERROR_CLIENT on TV ROMs)
 * - Automatic RecognizerIntent Activity fallback (VoiceCaptureActivity) for stripped Jio STB firmwares
 * - Handles RECORD_AUDIO permission request + auto-retry callback in MainActivity
 * - Warms Bluetooth SCO / remote microphone audio before starting capture
 * - Executes rich TV/launcher/control-center/search commands + Web Q&A (DuckDuckGo + Wikipedia) + Math + Neural TTS
 */
public final class VoiceAssistant {
    private static final String TAG = "FerroVoice";
    public static final int REQ_AUDIO_PERM = 7702;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final ExecutorService EXEC = Executors.newCachedThreadPool();

    private static SpeechRecognizer recognizer;
    private static TextToSpeech tts;
    private static boolean ttsReady = false;
    private static volatile boolean isListening = false;
    private static volatile boolean hudShowing = false;
    private static volatile boolean pendingStartAfterPerm = false;
    private static volatile boolean triedInlineOnce = false;
    private static long lastEndMs = 0L;
    private static boolean scoStarted = false;

    // Optional WindowManager HUD only when triggered from outside FerroDeck over another app
    private static WindowManager wm;
    private static LinearLayout hudRoot;
    private static TextView hudTitleView;
    private static TextView hudBodyView;
    private static final Runnable HIDE_HUD_RUNNABLE = VoiceAssistant::hideHud;
    private static final Runnable TIMEOUT_RUNNABLE = () -> {
        if (isListening) {
            isListening = false;
            updateHudState(false, "Didn't catch that", "Hold Mic or Search key and try again.");
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 2200);
        }
    };

    private VoiceAssistant() { }

    public static boolean isPendingStartAfterPerm() {
        return pendingStartAfterPerm;
    }

    public static void clearPendingStart() {
        pendingStartAfterPerm = false;
    }

    private static Context uiContext(Context raw) {
        if (MainActivity.activeInstance != null && !MainActivity.activeInstance.isFinishing()) {
            return MainActivity.activeInstance;
        }
        return raw != null ? raw.getApplicationContext() : null;
    }

    public static void initTts(Context rawCtx) {
        final Context ctx = rawCtx.getApplicationContext();
        if (tts != null) return;
        MAIN.post(() -> {
            if (tts != null) return;
            try {
                tts = new TextToSpeech(ctx, status -> {
                    if (status == TextToSpeech.SUCCESS) {
                        try {
                            Locale loc = I18n.locale(ctx);
                            int res = tts.setLanguage(loc);
                            if (res == TextToSpeech.LANG_MISSING_DATA || res == TextToSpeech.LANG_NOT_SUPPORTED) {
                                tts.setLanguage(Locale.US);
                            }
                            tts.setSpeechRate(1.02f);
                            tts.setPitch(1.0f);
                            if (Build.VERSION.SDK_INT >= 21) {
                                tts.setAudioAttributes(new AudioAttributes.Builder()
                                        .setUsage(AudioAttributes.USAGE_ASSISTANT)
                                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                                        .build());
                            }
                            ttsReady = true;
                        } catch (Throwable ignored) { }
                    }
                });
            } catch (Throwable t) {
                Log.w(TAG, "TTS init skipped: " + t.getMessage());
            }
        });
    }

    public static void speak(Context ctx, String text) {
        if (text == null || text.trim().isEmpty()) return;
        String clean = text.replaceAll("\\s+", " ").trim();
        if (clean.length() > 360) clean = clean.substring(0, 357) + "...";
        if (tts == null) {
            initTts(ctx);
            final String delayedText = clean;
            MAIN.postDelayed(() -> {
                if (tts != null && ttsReady) {
                    try {
                        Bundle params = new Bundle();
                        params.putInt(TextToSpeech.Engine.KEY_PARAM_STREAM, AudioManager.STREAM_MUSIC);
                        tts.speak(delayedText, TextToSpeech.QUEUE_FLUSH, params, "ferro_tts");
                    } catch (Throwable ignored) { }
                }
            }, 600);
            return;
        }
        if (!ttsReady) return;
        try {
            Bundle params = new Bundle();
            params.putInt(TextToSpeech.Engine.KEY_PARAM_STREAM, AudioManager.STREAM_MUSIC);
            tts.speak(clean, TextToSpeech.QUEUE_FLUSH, params, "ferro_tts");
        } catch (Throwable ignored) { }
    }

    public static boolean isListeningActive() {
        return isListening;
    }

    public static void stopListening() {
        MAIN.post(() -> {
            MAIN.removeCallbacks(TIMEOUT_RUNNABLE);
            MAIN.removeCallbacks(HIDE_HUD_RUNNABLE);
            isListening = false;
            stopBluetoothMicSco(MainActivity.activeInstance);
            if (recognizer != null) {
                try { recognizer.cancel(); } catch (Throwable ignored) { }
                try { recognizer.destroy(); } catch (Throwable ignored) { }
                recognizer = null;
            }
            lastEndMs = SystemClock.uptimeMillis();
            hideHud();
        });
    }

    public static void startListening(Context rawCtx) {
        final Context ctx = uiContext(rawCtx);
        if (ctx == null) return;
        MAIN.post(() -> startListeningOnMain(ctx, false));
    }

    private static void startListeningOnMain(final Context ctx, final boolean preferFallbackActivity) {
        long now = SystemClock.uptimeMillis();
        if (now - lastEndMs < 220) return;

        if (isListening || hudShowing) {
            stopListening();
            return;
        }

        initTts(ctx);
        if (tts != null && ttsReady) {
            try { tts.stop(); } catch (Throwable ignored) { }
        }

        // Check RECORD_AUDIO permission and request automatically if missing
        if (ctx.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            pendingStartAfterPerm = true;
            Activity act = (ctx instanceof Activity) ? (Activity) ctx : MainActivity.activeInstance;
            if (act != null && !act.isFinishing()) {
                updateHudState(true, "Microphone Permission", "Allow microphone access on the prompt...");
                act.requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, REQ_AUDIO_PERM);
            } else {
                updateHudState(true, "Microphone Required", "Opening FerroDeck to grant microphone permission...");
                Intent i = new Intent(ctx, MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP)
                        .putExtra("request_voice_perm", true);
                try { ctx.startActivity(i); } catch (Throwable ignored) { }
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 3500);
            }
            return;
        }
        pendingStartAfterPerm = false;

        // Warm Bluetooth SCO if connected headset/remote uses SCO voice channel
        startBluetoothMicSco(ctx);

        ComponentName serviceComp = resolveRecognitionService(ctx);
        boolean inlineAvailable = !preferFallbackActivity && isInlineRecognitionSupported(ctx, serviceComp);

        if (!inlineAvailable) {
            Log.i(TAG, "Using RecognizerIntent Activity fallback (inlineAvailable=false, service=" + serviceComp + ")");
            launchFallbackActivity(ctx);
            return;
        }

        if (recognizer != null) {
            try { recognizer.destroy(); } catch (Throwable ignored) { }
            recognizer = null;
        }

        try {
            recognizer = serviceComp != null
                    ? SpeechRecognizer.createSpeechRecognizer(ctx, serviceComp)
                    : SpeechRecognizer.createSpeechRecognizer(ctx);
        } catch (Throwable t) {
            Log.w(TAG, "createSpeechRecognizer failed: " + t.getMessage());
            recognizer = null;
        }

        if (recognizer == null) {
            launchFallbackActivity(ctx);
            return;
        }

        triedInlineOnce = true;
        recognizer.setRecognitionListener(new RecognitionListener() {
            @Override public void onReadyForSpeech(Bundle params) {
                isListening = true;
                updateHudState(true, "Listening...", "Ask a question, search a movie, or open an app");
            }
            @Override public void onBeginningOfSpeech() {
                MAIN.removeCallbacks(TIMEOUT_RUNNABLE);
                MAIN.postDelayed(TIMEOUT_RUNNABLE, 12000);
            }
            @Override public void onRmsChanged(float rmsdB) {
                if (!isListening) return;
                MainActivity.nativeSetVoiceLevel(Math.max(0f, Math.min(1f, (rmsdB + 2f) / 12f)));
            }
            @Override public void onBufferReceived(byte[] buffer) { }
            @Override public void onEndOfSpeech() {
                updateHudState(true, "Processing...", "");
            }
            @Override public void onError(int error) {
                isListening = false;
                lastEndMs = SystemClock.uptimeMillis();
                stopBluetoothMicSco(ctx);
                MAIN.removeCallbacks(TIMEOUT_RUNNABLE);
                if (recognizer != null) {
                    try { recognizer.destroy(); } catch (Throwable ignored) { }
                    recognizer = null;
                }
                if (error == SpeechRecognizer.ERROR_CLIENT
                        || error == SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS
                        || error == SpeechRecognizer.ERROR_SERVER
                        || error == SpeechRecognizer.ERROR_RECOGNIZER_BUSY) {
                    Log.w(TAG, "Inline recognizer error " + error + ", launching VoiceCaptureActivity fallback");
                    if (launchFallbackActivity(ctx)) return;
                }
                String msg = mapError(error);
                updateHudState(false, "Voice Assistant", msg);
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 2600);
            }
            @Override public void onResults(Bundle results) {
                isListening = false;
                lastEndMs = SystemClock.uptimeMillis();
                stopBluetoothMicSco(ctx);
                MAIN.removeCallbacks(TIMEOUT_RUNNABLE);
                ArrayList<String> matches = results != null
                        ? results.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION) : null;
                if (recognizer != null) {
                    try { recognizer.destroy(); } catch (Throwable ignored) { }
                    recognizer = null;
                }
                if (matches != null && !matches.isEmpty()) {
                    handleCommand(ctx, matches.get(0));
                } else {
                    updateHudState(false, "Didn't hear anything", "Try speaking closer to the TV remote mic.");
                    MAIN.postDelayed(HIDE_HUD_RUNNABLE, 2200);
                }
            }
            @Override public void onPartialResults(Bundle partialResults) {
                if (!isListening) return;
                ArrayList<String> matches = partialResults != null
                        ? partialResults.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION) : null;
                if (matches != null && !matches.isEmpty()) {
                    String partial = matches.get(0);
                    if (partial != null && !partial.trim().isEmpty()) {
                        updateHudState(true, "Listening...", "\"" + partial.trim() + "\"");
                    }
                }
            }
            @Override public void onEvent(int eventType, Bundle params) { }
        });

        Intent intent = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);
        intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM);
        intent.putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true);
        intent.putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 5);
        intent.putExtra(RecognizerIntent.EXTRA_CALLING_PACKAGE, ctx.getPackageName());
        intent.putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, 1600L);
        intent.putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, 1200L);
        try {
            intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, I18n.locale(ctx).toLanguageTag());
        } catch (Throwable ignored) { }

        updateHudState(true, "Waking mic...", "Hold remote near mouth and speak");
        isListening = true;
        MAIN.removeCallbacks(TIMEOUT_RUNNABLE);
        MAIN.postDelayed(TIMEOUT_RUNNABLE, 9000);
        try {
            recognizer.startListening(intent);
        } catch (Throwable t) {
            Log.w(TAG, "startListening exception: " + t.getMessage());
            isListening = false;
            MAIN.removeCallbacks(TIMEOUT_RUNNABLE);
            stopBluetoothMicSco(ctx);
            launchFallbackActivity(ctx);
        }
    }

    private static boolean isInlineRecognitionSupported(Context ctx, ComponentName resolvedService) {
        if (resolvedService != null) return true;
        try {
            return SpeechRecognizer.isRecognitionAvailable(ctx);
        } catch (Throwable ignored) {
            return false;
        }
    }

    private static ComponentName resolveRecognitionService(Context ctx) {
        try {
            String secure = Settings.Secure.getString(ctx.getContentResolver(), "voice_recognition_service");
            if (secure != null && !secure.trim().isEmpty()) {
                ComponentName cn = ComponentName.unflattenFromString(secure.trim());
                if (cn != null) {
                    Intent probe = new Intent(RecognitionService.SERVICE_INTERFACE).setComponent(cn);
                    List<ResolveInfo> ris = ctx.getPackageManager().queryIntentServices(probe, 0);
                    if (ris != null && !ris.isEmpty()) return cn;
                }
            }
        } catch (Throwable ignored) { }

        try {
            List<ResolveInfo> services = ctx.getPackageManager().queryIntentServices(
                    new Intent(RecognitionService.SERVICE_INTERFACE), 0);
            if (services != null && !services.isEmpty()) {
                ComponentName fallback = null;
                for (ResolveInfo ri : services) {
                    if (ri == null || ri.serviceInfo == null) continue;
                    ServiceInfo si = ri.serviceInfo;
                    ComponentName cn = new ComponentName(si.packageName, si.name);
                    if (si.packageName.contains("googlequicksearchbox")
                            || si.packageName.contains("katniss")
                            || si.packageName.contains("as")) {
                        return cn;
                    }
                    if (fallback == null) fallback = cn;
                }
                return fallback;
            }
        } catch (Throwable ignored) { }
        return null;
    }

    private static boolean launchFallbackActivity(Context ctx) {
        try {
            Intent probe = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);
            if (probe.resolveActivity(ctx.getPackageManager()) == null) {
                if (!triedInlineOnce) {
                    updateHudState(false, "Voice Unavailable", "No speech recognition engine found on this TV.");
                    MAIN.postDelayed(HIDE_HUD_RUNNABLE, 3000);
                }
                return false;
            }
            hideHud();
            Intent act = new Intent(ctx, VoiceCaptureActivity.class);
            if (!(ctx instanceof Activity)) {
                act.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            }
            ctx.startActivity(act);
            return true;
        } catch (Throwable t) {
            updateHudState(false, "Voice Error", "Speech recognition could not start: " + t.getMessage());
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 2800);
            return false;
        }
    }

    static void onFallbackRecognizerResult(Context ctx, String spoken) {
        isListening = false;
        stopBluetoothMicSco(ctx);
        if (spoken != null && !spoken.trim().isEmpty()) {
            handleCommand(ctx, spoken);
        } else {
            updateHudState(false, "Didn't hear anything", "Try speaking again.");
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 2200);
        }
    }

    static void onFallbackRecognizerFailed(Context ctx, String msg) {
        isListening = false;
        stopBluetoothMicSco(ctx);
        if (msg != null && !msg.isEmpty()) {
            updateHudState(false, "Voice Assistant", msg);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 2500);
        } else {
            hideHud();
        }
    }

    private static void startBluetoothMicSco(Context ctx) {
        if (ctx == null) return;
        try {
            AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
            if (am != null && am.isBluetoothScoAvailableOffCall() && !am.isBluetoothScoOn()) {
                am.startBluetoothSco();
                scoStarted = true;
            }
        } catch (Throwable ignored) { }
    }

    private static void stopBluetoothMicSco(Context ctx) {
        if (!scoStarted || ctx == null) return;
        scoStarted = false;
        try {
            AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
            if (am != null && am.isBluetoothScoOn()) {
                am.stopBluetoothSco();
            }
        } catch (Throwable ignored) { }
    }

    private static String mapError(int err) {
        switch (err) {
            case SpeechRecognizer.ERROR_AUDIO: return "Microphone audio error (check remote battery/BT)";
            case SpeechRecognizer.ERROR_NETWORK:
            case SpeechRecognizer.ERROR_NETWORK_TIMEOUT: return "Network unavailable for voice recognition";
            case SpeechRecognizer.ERROR_NO_MATCH: return "Didn't catch that — try speaking clearly";
            case SpeechRecognizer.ERROR_SPEECH_TIMEOUT: return "No speech heard";
            case SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS: return "Microphone permission denied";
            case SpeechRecognizer.ERROR_RECOGNIZER_BUSY: return "Speech recognizer busy, try again";
            case SpeechRecognizer.ERROR_SERVER: return "Speech service error";
            default: return "Speech recognition unavailable (code " + err + ")";
        }
    }

    public static void handleCommand(final Context rawCtx, final String rawText) {
        final Context ctx = rawCtx.getApplicationContext();
        final String query = rawText == null ? "" : rawText.trim();
        final String lower = query.toLowerCase(Locale.US);
        if (query.isEmpty()) {
            hideHud();
            return;
        }

        // Fast launcher & control center commands
        if (lower.matches("^(open )?(control cent(er|re)|quick settings)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening Control Center");
            MainActivity.openControlCenter(ctx, null);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(open |connect )?(wi-?fi|wifi settings|network)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening Wi-Fi in Control Center");
            MainActivity.openControlCenter(ctx, "wifi");
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(open |connect |pair )?(bluetooth|bluetooth devices)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening Bluetooth in Control Center");
            MainActivity.openControlCenter(ctx, "bluetooth");
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(open )?(audio|sound settings|volume settings)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening Audio in Control Center");
            MainActivity.openControlCenter(ctx, "audio");
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(open )?(recent apps|recents|app switcher)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening Recent Apps");
            MainActivity.openRecentApps(ctx);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(open )?(inputs|hdmi|hdmi inputs|tv inputs)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening Inputs");
            MainActivity.openInputs(ctx);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(open )?(settings|home settings)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening Home Settings");
            MainActivity.openSettings(ctx, "");
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(open )?(weather|forecast)$")) {
            updateHudState(false, "\"" + query + "\"", "Opening 5-Day Weather");
            MainActivity.openWeather(ctx);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1100);
            return;
        }
        if (lower.matches("^(ambient mode|screensaver|lock screen)$")) {
            updateHudState(false, "\"" + query + "\"", "Starting Ambient Mode");
            ControlPanelOverlay.startAmbientMode(ctx);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 900);
            return;
        }
        if (lower.matches("^(turn off (the )?(screen|tv)|power off|sleep|sleep now)$")) {
            updateHudState(false, "\"" + query + "\"", "Turning display off");
            MAIN.postDelayed(() -> {
                hideHud();
                SleepReceiver.sleepNow(ctx);
            }, 600);
            return;
        }
        if (lower.matches("^(clean|free|boost|clear) (ram|memory)$")) {
            ControlCenterBridge.CleanResult cr = ControlCenterBridge.cleanMemory(ctx);
            String resp = "Closed " + cr.closedCount + " background apps, freed " + cr.freedMb + " MB.";
            updateHudState(false, "Memory Boost", resp);
            speak(ctx, resp);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 3000);
            return;
        }

        // Volume / Media controls
        AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
        if (am != null) {
            if (lower.contains("volume up") || lower.contains("louder") || lower.contains("increase volume")) {
                am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_RAISE, AudioManager.FLAG_SHOW_UI);
                am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_RAISE, AudioManager.FLAG_SHOW_UI);
                updateHudState(false, "\"" + query + "\"", "Turned volume up");
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1500);
                return;
            }
            if (lower.contains("volume down") || lower.contains("quieter") || lower.contains("decrease volume")) {
                am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_LOWER, AudioManager.FLAG_SHOW_UI);
                am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_LOWER, AudioManager.FLAG_SHOW_UI);
                updateHudState(false, "\"" + query + "\"", "Turned volume down");
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1500);
                return;
            }
            if (lower.equals("mute") || lower.contains("mute audio") || lower.contains("mute volume")) {
                am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_MUTE, AudioManager.FLAG_SHOW_UI);
                updateHudState(false, "\"" + query + "\"", "Audio muted");
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1500);
                return;
            }
            if (lower.contains("unmute")) {
                am.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_UNMUTE, AudioManager.FLAG_SHOW_UI);
                updateHudState(false, "\"" + query + "\"", "Audio unmuted");
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1500);
                return;
            }
        }

        if (lower.equals("pause") || lower.equals("play") || lower.contains("resume playback")) {
            sendMediaKey(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE);
            updateHudState(false, "\"" + query + "\"", "Toggled playback");
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1500);
            return;
        }
        if (lower.equals("home") || lower.contains("go home")) {
            Intent home = new Intent(ctx, MainActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
            ctx.startActivity(home);
            hideHud();
            return;
        }

        // Search inside FerroDeck's Liquid Glass Search
        if (lower.startsWith("search for ") || lower.startsWith("search ") || lower.startsWith("find ") || lower.startsWith("watch ")) {
            String term = query.replaceFirst("(?i)^(search for |search |find |watch )", "").trim();
            if (!term.isEmpty()) {
                updateHudState(false, "Searching \"" + term + "\"", "Opening Universal Search");
                MainActivity.openSearchWithQuery(ctx, term);
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1000);
                return;
            }
        }

        // Play / search on YouTube explicitly
        if (lower.startsWith("play ") && !lower.equals("play")) {
            String media = query.substring(5).trim();
            updateHudState(false, "Playing on YouTube", media);
            speak(ctx, "Searching YouTube for " + media);
            try {
                Intent yt = new Intent(Intent.ACTION_SEARCH);
                yt.setPackage("com.google.android.youtube.tv");
                yt.putExtra(SearchManager.QUERY, media);
                yt.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                if (yt.resolveActivity(ctx.getPackageManager()) != null) {
                    ctx.startActivity(yt);
                    MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1800);
                    return;
                }
            } catch (Throwable ignored) { }
            try {
                Intent webYt = new Intent(Intent.ACTION_VIEW,
                        Uri.parse("https://www.youtube.com/results?search_query=" + URLEncoder.encode(media, "UTF-8")));
                webYt.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                ctx.startActivity(webYt);
            } catch (Throwable ignored) { }
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1800);
            return;
        }

        // Open installed app by name
        if (lower.startsWith("open ") || lower.startsWith("launch ") || lower.startsWith("start ")) {
            String target = lower.replaceFirst("^(open|launch|start) ", "").trim();
            if (tryLaunchAppByVoice(ctx, target)) {
                updateHudState(false, "Launching " + target, "");
                speak(ctx, "Opening " + target);
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1600);
                return;
            }
        }

        // Built-in Weather voice query using FerroDeck live telemetry
        if (lower.contains("weather") || lower.contains("temperature") || lower.contains("forecast")) {
            Weather.Data w = Weather.cached(ctx);
            if (w != null && w.place != null && !w.place.isEmpty()) {
                String desc = Weather.describe(ctx, w.code, w.day);
                String ans = "In " + w.place + ", it's currently " + Weather.formatTemp(ctx, w.temp)
                        + (desc.isEmpty() ? "." : (" and " + desc.toLowerCase(Locale.US) + "."));
                updateHudState(false, "\"" + query + "\"", ans);
                speak(ctx, ans);
                MAIN.postDelayed(HIDE_HUD_RUNNABLE, 6000);
                return;
            }
        }

        // Time / Date
        if (lower.contains("what time") || lower.equals("time")) {
            String t = java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT).format(new java.util.Date());
            String ans = "It is currently " + t + ".";
            updateHudState(false, "\"" + query + "\"", ans);
            speak(ctx, ans);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 4500);
            return;
        }
        if (lower.contains("what day") || lower.contains("date today") || lower.equals("date")) {
            String d = java.text.DateFormat.getDateInstance(java.text.DateFormat.FULL).format(new java.util.Date());
            String ans = "Today is " + d + ".";
            updateHudState(false, "\"" + query + "\"", ans);
            speak(ctx, ans);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 4500);
            return;
        }

        // Math eval
        Double mathAns = tryEvalMath(lower);
        if (mathAns != null) {
            String fmt = (mathAns == Math.floor(mathAns) && !Double.isInfinite(mathAns))
                    ? String.valueOf((long) mathAns.doubleValue())
                    : String.format(Locale.US, "%.2f", mathAns);
            String ans = "The answer is " + fmt + ".";
            updateHudState(false, "\"" + query + "\"", ans);
            speak(ctx, ans);
            MAIN.postDelayed(HIDE_HUD_RUNNABLE, 5000);
            return;
        }

        // Web Knowledge Q&A (DuckDuckGo + Wikipedia)
        updateHudState(true, "\"" + query + "\"", "Searching knowledge...");
        EXEC.execute(() -> {
            String answer = fetchWebAnswer(query);
            MAIN.post(() -> {
                if (answer != null && !answer.isEmpty()) {
                    updateHudState(false, "\"" + query + "\"", answer);
                    speak(ctx, answer);
                    MAIN.postDelayed(HIDE_HUD_RUNNABLE, 7500);
                } else {
                    if (tryLaunchAppByVoice(ctx, lower)) {
                        updateHudState(false, "Opening " + query, "");
                        MAIN.postDelayed(HIDE_HUD_RUNNABLE, 1800);
                    } else {
                        String fallback = "Searching FerroDeck for \"" + query + "\"";
                        updateHudState(false, "\"" + query + "\"", fallback);
                        MainActivity.openSearchWithQuery(ctx, query);
                        MAIN.postDelayed(HIDE_HUD_RUNNABLE, 2200);
                    }
                }
            });
        });
    }

    private static boolean tryLaunchAppByVoice(Context ctx, String target) {
        if (target == null || target.isEmpty()) return false;
        PackageManager pm = ctx.getPackageManager();
        for (MainActivity.AppEntry e : MainActivity.getCachedApps()) {
            if (e == null || e.label == null) continue;
            String lbl = e.label.toLowerCase(Locale.US);
            if (lbl.equals(target) || lbl.contains(target) || target.contains(lbl)) {
                return MainActivity.launchEntry(ctx, e);
            }
        }
        Intent[] probes = {
            new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LEANBACK_LAUNCHER),
            new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        };
        for (Intent q : probes) {
            List<ResolveInfo> list = pm.queryIntentActivities(q, 0);
            if (list == null) continue;
            for (ResolveInfo ri : list) {
                if (ri == null || ri.activityInfo == null) continue;
                String lbl = ri.loadLabel(pm).toString().toLowerCase(Locale.US);
                if (lbl.equals(target) || lbl.contains(target)) {
                    Intent launch = pm.getLeanbackLaunchIntentForPackage(ri.activityInfo.packageName);
                    if (launch == null) launch = pm.getLaunchIntentForPackage(ri.activityInfo.packageName);
                    if (launch != null) {
                        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                        ctx.startActivity(launch);
                        return true;
                    }
                }
            }
        }
        return false;
    }

    private static void sendMediaKey(int keyCode) {
        EXEC.execute(() -> {
            try {
                new Instrumentation().sendKeyDownUpSync(keyCode);
            } catch (Throwable ignored) { }
        });
    }

    private static String fetchWebAnswer(String query) {
        try {
            String u = "https://api.duckduckgo.com/?q=" + URLEncoder.encode(query, "UTF-8")
                    + "&format=json&no_html=1&skip_disambig=1";
            String ddg = httpGet(u);
            if (ddg != null) {
                JSONObject j = new JSONObject(ddg);
                String abs = j.optString("AbstractText", "").trim();
                if (!abs.isEmpty()) return abs;
                String ans = j.optString("Answer", "").trim();
                if (!ans.isEmpty()) return ans;
                String def = j.optString("Definition", "").trim();
                if (!def.isEmpty()) return def;
            }
            String cleanTopic = query.toLowerCase(Locale.US)
                    .replaceAll("^(who is|who was|what is|what was|where is|tell me about|define) ", "")
                    .trim().replace(" ", "_");
            if (!cleanTopic.isEmpty()) {
                String wiki = httpGet("https://en.wikipedia.org/api/rest_v1/page/summary/"
                        + URLEncoder.encode(cleanTopic, "UTF-8"));
                if (wiki != null) {
                    JSONObject w = new JSONObject(wiki);
                    String ext = w.optString("extract", "").trim();
                    if (!ext.isEmpty()) {
                        int firstDot = ext.indexOf(". ");
                        if (firstDot > 20 && ext.length() > 210) {
                            int secondDot = ext.indexOf(". ", firstDot + 2);
                            if (secondDot > firstDot && secondDot < 280) {
                                return ext.substring(0, secondDot + 1);
                            }
                            return ext.substring(0, firstDot + 1);
                        }
                        return ext;
                    }
                }
            }
        } catch (Throwable ignored) { }
        return "";
    }

    private static String httpGet(String urlStr) {
        HttpURLConnection conn = null;
        try {
            conn = (HttpURLConnection) new URL(urlStr).openConnection();
            conn.setConnectTimeout(4500);
            conn.setReadTimeout(4500);
            conn.setRequestProperty("User-Agent", "FerroDeck/2.3 (Android TV)");
            if (conn.getResponseCode() != 200) return null;
            BufferedReader br = new BufferedReader(new InputStreamReader(conn.getInputStream(), StandardCharsets.UTF_8));
            StringBuilder sb = new StringBuilder();
            String line;
            while ((line = br.readLine()) != null) sb.append(line);
            return sb.toString();
        } catch (Throwable t) {
            return null;
        } finally {
            if (conn != null) conn.disconnect();
        }
    }

    private static Double tryEvalMath(String s) {
        try {
            String expr = s.replaceAll("^(what is|calculate|compute|solve) ", "")
                    .replace("plus", "+").replace("minus", "-")
                    .replace("times", "*").replace("multiplied by", "*").replace("x", "*")
                    .replace("divided by", "/").replace("over", "/")
                    .replaceAll("[^0-9.+\\-*/() ]", "").trim();
            if (!expr.matches(".*[0-9].*[+\\-*/].*[0-9].*")) return null;
            return evalBasicExpr(expr);
        } catch (Throwable t) {
            return null;
        }
    }

    private static double evalBasicExpr(final String str) {
        return new Object() {
            int pos = -1, ch;
            void nextChar() { ch = (++pos < str.length()) ? str.charAt(pos) : -1; }
            boolean eat(int charToEat) {
                while (ch == ' ') nextChar();
                if (ch == charToEat) { nextChar(); return true; }
                return false;
            }
            double parse() {
                nextChar();
                double x = parseExpression();
                if (pos < str.length()) throw new RuntimeException("Unexpected");
                return x;
            }
            double parseExpression() {
                double x = parseTerm();
                for (;;) {
                    if (eat('+')) x += parseTerm();
                    else if (eat('-')) x -= parseTerm();
                    else return x;
                }
            }
            double parseTerm() {
                double x = parseFactor();
                for (;;) {
                    if (eat('*')) x *= parseFactor();
                    else if (eat('/')) x /= parseFactor();
                    else return x;
                }
            }
            double parseFactor() {
                if (eat('+')) return parseFactor();
                if (eat('-')) return -parseFactor();
                double x;
                int startPos = this.pos;
                if (eat('(')) { x = parseExpression(); eat(')'); }
                else if ((ch >= '0' && ch <= '9') || ch == '.') {
                    while ((ch >= '0' && ch <= '9') || ch == '.') nextChar();
                    x = Double.parseDouble(str.substring(startPos, this.pos));
                } else throw new RuntimeException("Unexpected");
                return x;
            }
        }.parse();
    }

    private static void updateHudState(final boolean listening, final String title, final String body) {
        hudShowing = true;
        // Primary: drive GPU Slint Voice HUD inside MainActivity when foregrounded
        MainActivity.nativeSetVoiceHud(true, listening, title != null ? title : "", body != null ? body : "");

        // Secondary: show system overlay HUD ONLY when user invoked Voice over another app
        boolean fgSelf = MainActivity.activeInstance != null && MainActivity.activeInstance.resumed;
        if (fgSelf) {
            hideOverlayHud();
            return;
        }
        MAIN.post(() -> {
            Context host = PowerService.instance != null ? PowerService.instance
                    : (MainActivity.activeInstance != null ? MainActivity.activeInstance : null);
            if (host == null) return;
            ensureOverlayHud(host);
            if (hudTitleView != null) hudTitleView.setText(title != null ? title : "");
            if (hudBodyView != null) {
                String b = body != null ? body : "";
                hudBodyView.setText(b);
                hudBodyView.setVisibility(b.isEmpty() ? View.GONE : View.VISIBLE);
            }
        });
    }

    private static void ensureOverlayHud(Context ctx) {
        MAIN.removeCallbacks(HIDE_HUD_RUNNABLE);
        if (hudRoot != null) return;
        boolean canOverlay = (PowerService.instance != null)
                || (Build.VERSION.SDK_INT < 23 || Settings.canDrawOverlays(ctx));
        if (!canOverlay) return;

        wm = (WindowManager) ctx.getSystemService(Context.WINDOW_SERVICE);
        if (wm == null) return;

        hudRoot = new LinearLayout(ctx);
        hudRoot.setOrientation(LinearLayout.VERTICAL);
        hudRoot.setPadding(44, 30, 44, 30);

        GradientDrawable gd = new GradientDrawable();
        gd.setColor(0xEA181A22);
        gd.setCornerRadius(34);
        gd.setStroke(2, 0x55FFFFFF);
        hudRoot.setBackground(gd);

        hudTitleView = new TextView(ctx);
        hudTitleView.setTextColor(Color.WHITE);
        hudTitleView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 19);
        hudTitleView.setTypeface(Ui.font(ctx, "semibold"));
        hudRoot.addView(hudTitleView);

        hudBodyView = new TextView(ctx);
        hudBodyView.setTextColor(0xD8E4E7EB);
        hudBodyView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15);
        hudBodyView.setTypeface(Ui.font(ctx, "regular"));
        hudBodyView.setPadding(0, 10, 0, 0);
        hudBodyView.setMaxLines(4);
        hudRoot.addView(hudBodyView);

        int overlayType;
        if (PowerService.instance != null && Build.VERSION.SDK_INT >= 22) {
            overlayType = WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY;
        } else if (Build.VERSION.SDK_INT >= 26) {
            overlayType = WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY;
        } else {
            @SuppressWarnings("deprecation")
            int legacy = WindowManager.LayoutParams.TYPE_PHONE;
            overlayType = legacy;
        }

        WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                WindowManager.LayoutParams.WRAP_CONTENT,
                WindowManager.LayoutParams.WRAP_CONTENT,
                overlayType,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
                PixelFormat.TRANSLUCENT);
        lp.gravity = Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL;
        lp.y = 76;
        lp.width = 760;

        try {
            wm.addView(hudRoot, lp);
        } catch (Throwable t) {
            Log.w(TAG, "Overlay HUD attach skipped: " + t.getMessage());
            hudRoot = null;
        }
    }

    private static void hideOverlayHud() {
        MAIN.post(() -> {
            if (hudRoot != null && wm != null) {
                try { wm.removeView(hudRoot); } catch (Throwable ignored) { }
                hudRoot = null;
                hudTitleView = null;
                hudBodyView = null;
            }
        });
    }

    public static void hideHud() {
        hudShowing = false;
        MainActivity.nativeSetVoiceHud(false, false, "", "");
        hideOverlayHud();
    }
}
