package com.eadxmz.ferrodeck;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.speech.RecognizerIntent;

import java.util.ArrayList;

/**
 * Translucent speech-capture activity used as an automatic fallback when inline
 * SpeechRecognizer is unavailable or blocked on Jio STB / stripped Android TV firmwares.
 */
public final class VoiceCaptureActivity extends Activity {
    private static final int REQ_SPEECH = 7711;
    private boolean launched = false;

    @Override
    protected void attachBaseContext(android.content.Context base) {
        super.attachBaseContext(I18n.wrap(base));
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (savedInstanceState == null && !launched) {
            launched = true;
            launchRecognizer();
        }
    }

    private void launchRecognizer() {
        Intent intent = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);
        intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM);
        intent.putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true);
        intent.putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 5);
        intent.putExtra(RecognizerIntent.EXTRA_PROMPT, "Speak to FerroDeck");
        try {
            intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, I18n.locale(this).toLanguageTag());
        } catch (Throwable ignored) { }

        try {
            startActivityForResult(intent, REQ_SPEECH);
        } catch (Throwable t) {
            VoiceAssistant.onFallbackRecognizerFailed(this, "No system speech UI found (" + t.getClass().getSimpleName() + ")");
            finish();
            overridePendingTransition(0, 0);
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_SPEECH) {
            if (resultCode == RESULT_OK && data != null) {
                ArrayList<String> matches = data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
                String spoken = (matches != null && !matches.isEmpty()) ? matches.get(0) : "";
                VoiceAssistant.onFallbackRecognizerResult(this, spoken);
            } else {
                VoiceAssistant.onFallbackRecognizerFailed(this, resultCode == RESULT_CANCELED ? "" : "Cancelled");
            }
            finish();
            overridePendingTransition(0, 0);
        }
    }
}
