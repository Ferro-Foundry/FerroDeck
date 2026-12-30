package com.eadxmz.ferrodeck;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.media.AudioManager;
import android.os.Bundle;
import android.speech.RecognitionListener;
import android.speech.RecognizerIntent;
import android.speech.SpeechRecognizer;
import android.speech.tts.TextToSpeech;
import java.util.ArrayList;
import java.util.Locale;

/** Thin Voice JNI shim: SpeechRecognizer + VoiceCaptureActivity fallback + BT SCO + TTS only. */
final class VoiceShim {
    private static SpeechRecognizer recognizer;
    private static TextToSpeech tts;
    private static boolean ttsReady = false;

    private VoiceShim() { }

    static void startListening(final Activity act) {
        AudioManager am = act.getSystemService(AudioManager.class);
        if (am != null) {
            try { am.startBluetoothSco(); } catch (Throwable ignored) { }
        }
        if (!SpeechRecognizer.isRecognitionAvailable(act)) {
            act.startActivity(new Intent(act, VoiceCaptureActivity.class));
            return;
        }
        stopListening();
        recognizer = SpeechRecognizer.createSpeechRecognizer(act);
        recognizer.setRecognitionListener(new RecognitionListener() {
            @Override public void onReadyForSpeech(Bundle b) { MainActivity.nativeOnVoiceText("Listening...", false, true, 0.25f); }
            @Override public void onBeginningOfSpeech() { }
            @Override public void onRmsChanged(float rms) { MainActivity.nativeOnVoiceText("", false, true, Math.max(0.05f, Math.min(1f, rms / 10f))); }
            @Override public void onBufferReceived(byte[] b) { }
            @Override public void onEndOfSpeech() { }
            @Override public void onError(int err) {
                if (err == SpeechRecognizer.ERROR_CLIENT) {
                    act.startActivity(new Intent(act, VoiceCaptureActivity.class));
                } else {
                    MainActivity.nativeOnVoiceText("", false, false, 0f);
                }
            }
            @Override public void onResults(Bundle r) {
                ArrayList<String> list = r.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION);
                String text = (list != null && !list.isEmpty()) ? list.get(0) : "";
                MainActivity.nativeOnVoiceText(text, true, false, 0f);
            }
            @Override public void onPartialResults(Bundle p) {
                ArrayList<String> list = p.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION);
                if (list != null && !list.isEmpty()) MainActivity.nativeOnVoiceText(list.get(0), false, true, 0.6f);
            }
            @Override public void onEvent(int t, Bundle b) { }
        });
        Intent i = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true);
        recognizer.startListening(i);
    }

    static void stopListening() {
        if (recognizer != null) {
            try { recognizer.cancel(); recognizer.destroy(); } catch (Throwable ignored) { }
            recognizer = null;
        }
    }

    static void onFallbackResult(String spoken) {
        MainActivity.nativeOnVoiceText(spoken == null ? "" : spoken, true, false, 0f);
    }

    static void speak(Context c, String text) {
        if (text == null || text.isEmpty()) return;
        if (tts == null) {
            tts = new TextToSpeech(c.getApplicationContext(), s -> {
                ttsReady = (s == TextToSpeech.SUCCESS);
                if (ttsReady) {
                    tts.setLanguage(Locale.getDefault());
                    tts.speak(text, TextToSpeech.QUEUE_FLUSH, null, "fd_tts");
                }
            });
        } else if (ttsReady) {
            tts.speak(text, TextToSpeech.QUEUE_FLUSH, null, "fd_tts");
        }
    }

    static void release() {
        stopListening();
        if (tts != null) {
            try { tts.shutdown(); } catch (Throwable ignored) { }
            tts = null;
            ttsReady = false;
        }
    }
}
