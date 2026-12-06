package com.eadxmz.ferrodeck;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

/**
 * Global search overlay entry point triggered by Button Mapper over external apps;
 * hands off directly to MainActivity's GPU-accelerated Slint Liquid Glass Search.
 */
public final class SearchOverlayActivity extends Activity {
    private static volatile SearchOverlayActivity active;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        active = this;
        MainActivity.openSearchFromOverlay(this);
        finish();
        overridePendingTransition(0, 0);
    }

    @Override
    protected void onDestroy() {
        if (active == this) active = null;
        super.onDestroy();
    }

    public static void dismissActive() {
        if (active != null) {
            try { active.finish(); } catch (Throwable ignored) { }
            active = null;
        }
    }

    public static void launch(Context c) {
        if (c == null) return;
        MainActivity.openSearchFromOverlay(c);
    }
}
