package com.eadxmz.ferrodeck;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Thin sleep trigger receiver calling PowerService lock-screen global action. */
public class SleepReceiver extends BroadcastReceiver {
    static void sleepNow(Context c) {
        PowerService.sleep();
    }

    @Override
    public void onReceive(Context c, Intent i) {
        sleepNow(c);
    }
}
