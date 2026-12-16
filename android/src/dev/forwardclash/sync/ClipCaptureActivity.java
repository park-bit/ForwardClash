package dev.forwardclash.sync;

import android.app.Activity;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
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
        armTimeout();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handled = false;
        armTimeout();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (!hasFocus || handled) {
            return;
        }
        handled = true;
        handler.removeCallbacks(timeout);
        captureClip(true);
    }

    private void captureClip(boolean allowRetry) {
        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm == null) {
            finishQuietly();
            return;
        }
        android.content.ClipData clip = cm.getPrimaryClip();
        if (clip == null && allowRetry) {
            handler.postDelayed(() -> captureClip(false), 120);
            return;
        }
        // Finish only after local ContentProvider streams (for copied images) have been read.
        ClipState.pushAuto(this, new Config(this), clip, () -> runOnUiThread(this::finishQuietly));
    }

    @Override
    protected void onDestroy() {
        handler.removeCallbacks(timeout);
        super.onDestroy();
    }

    private void armTimeout() {
        handler.removeCallbacks(timeout);
        handler.postDelayed(timeout, 1800);
    }

    private void finishQuietly() {
        if (!isFinishing()) {
            finish();
            overridePendingTransition(0, 0);
        }
    }
}
