package com.eadxmz.ferrodeck;

import android.accessibilityservice.AccessibilityService;
import android.os.Build;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.accessibility.AccessibilityEvent;

/** Thin AccessibilityService hook: forwards raw remote keys to Rust and executes sleep action. */
public class PowerService extends AccessibilityService {
    private static volatile PowerService instance;

    static boolean isActive() { return instance != null; }

    static boolean sleep() {
        if (instance != null && Build.VERSION.SDK_INT >= 28) {
            return instance.performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN);
        }
        return false;
    }

    @Override
    protected void onServiceConnected() {
        super.onServiceConnected();
        instance = this;
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) { }

    @Override
    public void onInterrupt() { }

    @Override
    protected boolean onKeyEvent(KeyEvent e) {
        if (e != null && MainActivity.active != null && MainActivity.active.isResumed) {
            InputDevice d = e.getDevice();
            int vid = d != null ? d.getVendorId() : 0;
            MainActivity.nativeOnKey(e.getKeyCode(), e.getScanCode(), e.getAction(), e.getRepeatCount(),
                    e.getSource(), vid, e.getMetaState(), e.getEventTime());
        }
        return false;
    }

    @Override
    public void onDestroy() {
        if (instance == this) instance = null;
        super.onDestroy();
    }
}
