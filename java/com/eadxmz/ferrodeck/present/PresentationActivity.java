package com.eadxmz.ferrodeck.present;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Thin TV signage display host; HTTP server on port 8080 runs purely in Rust (src/signage.rs). */
public class PresentationActivity extends Activity {
    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        String pin = getIntent() != null ? getIntent().getStringExtra("pin") : "";
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setBackgroundColor(Color.parseColor("#08090B"));
        TextView title = new TextView(this);
        title.setText("FERRODECK SIGNAGE");
        title.setTextColor(Color.WHITE);
        title.setTextSize(28f);
        title.setGravity(Gravity.CENTER);
        TextView sub = new TextView(this);
        sub.setText("HTTP Server :8080  ·  PIN " + (pin == null || pin.isEmpty() ? "------" : pin));
        sub.setTextColor(Color.parseColor("#D71921"));
        sub.setTextSize(20f);
        sub.setGravity(Gravity.CENTER);
        root.addView(title);
        root.addView(sub);
        setContentView(root);
    }
}
