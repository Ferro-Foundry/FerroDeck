package com.eadxmz.ferrodeck;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.speech.RecognizerIntent;
import java.util.ArrayList;

/** Thin RecognizerIntent fallback Activity for STBs lacking inline SpeechRecognizer. */
public final class VoiceCaptureActivity extends Activity {
    private static final int REQ_SPEECH = 7711;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (savedInstanceState == null) {
            Intent i = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                    .putExtra(RecognizerIntent.EXTRA_PROMPT, "Speak to FerroDeck");
            try {
                startActivityForResult(i, REQ_SPEECH);
            } catch (Throwable t) {
                VoiceShim.onFallbackResult("");
                finish();
            }
        }
    }

    @Override
    protected void onActivityResult(int req, int res, Intent data) {
        super.onActivityResult(req, res, data);
        if (req == REQ_SPEECH) {
            String spoken = "";
            if (res == RESULT_OK && data != null) {
                ArrayList<String> m = data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
                if (m != null && !m.isEmpty()) spoken = m.get(0);
            }
            VoiceShim.onFallbackResult(spoken);
            finish();
            overridePendingTransition(0, 0);
        }
    }
}
