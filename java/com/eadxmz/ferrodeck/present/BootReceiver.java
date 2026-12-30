package com.eadxmz.ferrodeck.present;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Minimal boot receiver hook (signage server lives in Rust src/signage.rs). */
public class BootReceiver extends BroadcastReceiver {
    @Override public void onReceive(Context c, Intent i) { }
}
