package com.eadxmz.ferrodeck;

import android.app.Activity;
import android.graphics.Color;
import android.net.Uri;
import android.os.Bundle;
import android.view.KeyEvent;
import android.widget.MediaController;
import android.widget.VideoView;

/** Thin platform VideoView host for trailer playback. */
public final class TrailerActivity extends Activity {
    private VideoView video;

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        String url = getIntent() != null ? getIntent().getStringExtra("url") : null;
        if (url == null || url.isEmpty()) { finish(); return; }
        video = new VideoView(this);
        video.setBackgroundColor(Color.BLACK);
        video.setMediaController(new MediaController(this));
        video.setOnPreparedListener(mp -> video.start());
        video.setOnCompletionListener(mp -> finish());
        video.setOnErrorListener((mp, w, e) -> { finish(); return true; });
        video.setVideoURI(Uri.parse(url));
        setContentView(video);
    }

    @Override
    public boolean onKeyDown(int code, KeyEvent e) {
        if (code == KeyEvent.KEYCODE_BACK) { finish(); return true; }
        return super.onKeyDown(code, e);
    }

    @Override
    protected void onDestroy() {
        if (video != null) video.stopPlayback();
        super.onDestroy();
    }
}
