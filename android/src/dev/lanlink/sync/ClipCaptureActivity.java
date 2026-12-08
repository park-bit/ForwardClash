package dev.lanlink.sync;

import android.app.Activity;
import android.content.ClipboardManager;
import android.content.Context;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;

/**
 * Android 10+ only lets the focused window or default IME read the clipboard.
 * When the accessibility bridge detects a copy in another app, it briefly
 * opens this invisible activity to read the new clipboard item and close.
 */
public class ClipCaptureActivity extends Activity {
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable timeout = this::finishQuietly;
    private boolean handled = false;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        overridePendingTransition(0, 0);
        handler.postDelayed(timeout, 450);
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (!hasFocus || handled) {
            return;
        }
        handled = true;
        handler.removeCallbacks(timeout);
        try {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null) {
                ClipState.pushAuto(this, new Config(this), cm.getPrimaryClip());
            }
        } finally {
            finishQuietly();
        }
    }

    @Override
    protected void onDestroy() {
        handler.removeCallbacks(timeout);
        super.onDestroy();
    }

    private void finishQuietly() {
        if (!isFinishing()) {
            finish();
            overridePendingTransition(0, 0);
        }
    }
}
