package dev.forwardclash.sync;

import android.accessibilityservice.AccessibilityService;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.view.accessibility.AccessibilityEvent;

import java.util.List;
import java.util.Locale;

/**
 * Watches for copy actions across Android. On Android 10+, background apps
 * cannot read the clipboard directly, so when a copy happens in another app
 * this service briefly launches ClipCaptureActivity to read and push it.
 */
public class ClipAccessibilityService extends AccessibilityService {
    private static final String TAG = "ForwardClashClip";

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final ClipboardManager.OnPrimaryClipChangedListener listener = this::onClipChanged;
    private final Runnable launchCapture = this::openCaptureActivity;

    private ClipboardManager clipboard;
    private Config cfg;
    private long lastSelectionAt = 0;
    private long lastClickCaptureAt = 0;
    private long lastSystemCaptureAt = 0;

    @Override
    protected void onServiceConnected() {
        super.onServiceConnected();
        cfg = new Config(this);
        clipboard = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        clipboard.addPrimaryClipChangedListener(listener);
        Log.w(TAG, "clipboard bridge connected");
        SyncService.status = "Clipboard bridge ready";
    }

    @Override
    public void onDestroy() {
        handler.removeCallbacks(launchCapture);
        if (clipboard != null) {
            clipboard.removePrimaryClipChangedListener(listener);
        }
        super.onDestroy();
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {
        if (event == null || cfg == null || !cfg.configured() || !cfg.clipboard()) {
            return;
        }
        CharSequence pkg = event.getPackageName();
        if (pkg != null && getPackageName().equals(pkg.toString())) {
            return;
        }

        int type = event.getEventType();
        long now = SystemClock.elapsedRealtime();

        if (type == AccessibilityEvent.TYPE_VIEW_TEXT_SELECTION_CHANGED) {
            int from = event.getFromIndex();
            int to = event.getToIndex();
            if (from >= 0 && to >= 0 && from != to) {
                lastSelectionAt = now;
            }
            return;
        }

        if (type == AccessibilityEvent.TYPE_VIEW_CLICKED) {
            boolean recentSelection = now - lastSelectionAt < 8000;
            if (looksLikeCopyAction(event) || recentSelection) {
                lastSelectionAt = 0;
                scheduleCapture(260, false);
            }
            return;
        }

        if (type == AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED) {
            if (containsKeyword(event, "copied") || containsKeyword(event, "clipboard")) {
                scheduleCapture(180, true);
            }
            return;
        }

        if (type == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) {
            if (pkg != null && "com.android.systemui".equals(pkg.toString())
                    && (containsKeyword(event, "clip")
                    || containsKeyword(event, "copied")
                    || containsKeyword(event, "image"))) {
                scheduleCapture(180, true);
            }
        }
    }

    @Override
    public void onInterrupt() {
    }

    private void scheduleCapture(long delayMs, boolean fromSystemUi) {
        long now = SystemClock.elapsedRealtime();
        if (fromSystemUi) {
            if (now - ClipState.lastSelfWriteAt < 5000 || now - lastSystemCaptureAt < 400) {
                return;
            }
            lastSystemCaptureAt = now;
        } else {
            if (now - lastClickCaptureAt < 650) {
                return;
            }
            lastClickCaptureAt = now;
        }
        handler.removeCallbacks(launchCapture);
        handler.postDelayed(launchCapture, delayMs);
    }

    private void openCaptureActivity() {
        if (cfg == null || !cfg.configured() || !cfg.clipboard()) {
            return;
        }
        Intent intent = new Intent(this, ClipCaptureActivity.class);
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_NO_ANIMATION);
        startActivity(intent);
    }

    private static boolean looksLikeCopyAction(AccessibilityEvent event) {
        return containsKeyword(event, "copy")
                || containsKeyword(event, "cut")
                || containsKeyword(event, "clipboard");
    }

    private static boolean containsKeyword(AccessibilityEvent event, String keyword) {
        CharSequence desc = event.getContentDescription();
        if (desc != null && desc.toString().toLowerCase(Locale.ROOT).contains(keyword)) {
            return true;
        }
        List<CharSequence> texts = event.getText();
        if (texts != null) {
            for (CharSequence t : texts) {
                if (t != null && t.toString().toLowerCase(Locale.ROOT).contains(keyword)) {
                    return true;
                }
            }
        }
        CharSequence cls = event.getClassName();
        return cls != null && cls.toString().toLowerCase(Locale.ROOT).contains(keyword);
    }

    private void onClipChanged() {
        if (clipboard != null) {
            ClipState.pushAuto(this, cfg, clipboard.getPrimaryClip(), null);
        }
    }
}
