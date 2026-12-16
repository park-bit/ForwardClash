package dev.forwardclash.sync;

import android.accessibilityservice.AccessibilityService;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.Log;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Watches for copy actions across Android. On Android 10+, background apps
 * cannot read the clipboard directly, so when a copy happens in another app
 * this service briefly launches ClipCaptureActivity to read and push it.
 */
public class ClipAccessibilityService extends AccessibilityService {
    private static final String TAG = "ForwardClashClip";
    private static final Set<String> UPI_PACKAGES = Collections.unmodifiableSet(new HashSet<>(Arrays.asList(
            "com.google.android.apps.nbu.paisa.user",
            "com.phonepe.app",
            "com.phonepe.app.business",
            "net.one97.paytm",
            "com.paytm.merchants",
            "in.org.npci.upiapp",
            "com.dreamplug.androidapp",
            "in.amazon.mShop.android.shopping",
            "money.super.payments",
            "com.naviapp",
            "com.fampay.in",
            "in.fampay.app",
            "com.hdfcbank.payzapp",
            "com.csam.icici.bank.imobile",
            "com.axis.mobile",
            "com.sbi.lotusintouch"
    )));
    private static volatile ClipAccessibilityService instance;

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
        instance = this;
        cfg = new Config(this);
        cfg.setA11yPausedForUpi(false);
        SyncService.clearUpiPausedNotice(this);
        clipboard = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        clipboard.addPrimaryClipChangedListener(listener);
        Log.w(TAG, "clipboard bridge connected");
        SyncService.status = "Clipboard bridge ready";
        // The accessibility service is started by Android at boot and is rebound
        // whenever it is killed, so use that wake-up to make sure background sync
        // is up too - without the user opening the app.
        SyncService.scheduleWatchdog(this);
        if (cfg.configured() && !cfg.syncPaused() && !SyncService.running) {
            try {
                Context ctx = getApplicationContext();
                Intent service = new Intent(ctx, SyncService.class);
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    ctx.startForegroundService(service);
                } else {
                    ctx.startService(service);
                }
            } catch (Exception e) {
                Log.w(TAG, "could not restart sync after accessibility connect", e);
            }
        }
    }

    @Override
    public void onDestroy() {
        if (instance == this) {
            instance = null;
        }
        handler.removeCallbacks(launchCapture);
        if (clipboard != null) {
            clipboard.removePrimaryClipChangedListener(listener);
        }
        super.onDestroy();
    }

    static boolean isEnabled(Context ctx) {
        if (instance != null) {
            return true;
        }
        String enabled = Settings.Secure.getString(
                ctx.getContentResolver(), Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES);
        return enabled != null && enabled.contains(ctx.getPackageName());
    }

    static boolean injectText(String text, boolean pressEnter) {
        ClipAccessibilityService svc = instance;
        if (svc == null) {
            Log.w(TAG, "type-on-phone ignored: accessibility service is not connected");
            return false;
        }
        svc.handler.post(() -> {
            AccessibilityNodeInfo root = svc.getRootInActiveWindow();
            if (root == null) {
                Log.w(TAG, "type-on-phone ignored: no active window content");
                return;
            }
            AccessibilityNodeInfo focus = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
            if (focus == null) {
                Log.w(TAG, "type-on-phone ignored: no focused input field");
                return;
            }
            if (text != null && !text.isEmpty()) {
                CharSequence existing = focus.getText();
                String combined = (existing == null || existing.length() == 0)
                        ? text
                        : existing.toString() + text;
                Bundle args = new Bundle();
                args.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, combined);
                boolean ok = focus.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args);
                Log.w(TAG, "type-on-phone set text: " + ok + " (" + text.length() + " chars)");
            }
            if (pressEnter) {
                AccessibilityNodeInfo sendBtn = findSendButton(root);
                if (sendBtn != null) {
                    sendBtn.performAction(AccessibilityNodeInfo.ACTION_CLICK);
                } else if (Build.VERSION.SDK_INT >= 30) {
                    focus.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId());
                }
            }
        });
        return true;
    }

    private static AccessibilityNodeInfo findSendButton(AccessibilityNodeInfo root) {
        if (root == null) {
            return null;
        }
        List<AccessibilityNodeInfo> bySend = root.findAccessibilityNodeInfosByText("Send");
        if (bySend != null) {
            for (AccessibilityNodeInfo n : bySend) {
                if (n != null && n.isClickable()) {
                    return n;
                }
            }
        }
        return null;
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

        if (type == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED
                && pkg != null
                && cfg.a11yAutoPauseUpi()
                && UPI_PACKAGES.contains(pkg.toString())) {
            pauseForUpi();
            return;
        }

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
            if (looksLikeCopyAction(event) || hasCopyNode(event) || recentSelection) {
                lastSelectionAt = 0;
                scheduleCapture(260, false);
            }
            return;
        }

        if (type == AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED
                || type == AccessibilityEvent.TYPE_ANNOUNCEMENT) {
            if (containsKeyword(event, "copied") || containsKeyword(event, "clipboard")) {
                scheduleCapture(180, true);
            }
            return;
        }

        if (type == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED && pkg != null) {
            String pkgName = pkg.toString();
            if ("com.vivo.clipboard".equals(pkgName)
                    || ("com.android.systemui".equals(pkgName)
                    && (containsKeyword(event, "clip")
                    || containsKeyword(event, "copied")
                    || containsKeyword(event, "image")))) {
                scheduleCapture(180, true);
            }
        }
    }

    private void pauseForUpi() {
        cfg.setA11yPausedForUpi(true);
        SelfHeal.disableAccessibility(this);
        if (Build.VERSION.SDK_INT >= 24) {
            disableSelf();
        }
        SyncService.notifyUpiPaused(this);
        Log.w(TAG, "paused clipboard bridge for UPI app");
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

    private static boolean hasCopyNode(AccessibilityEvent event) {
        try {
            AccessibilityNodeInfo source = event.getSource();
            if (source == null) {
                return false;
            }
            return nodeMatchesCopy(source, 0);
        } catch (Exception ignored) {
            return false;
        }
    }

    private static boolean nodeMatchesCopy(AccessibilityNodeInfo node, int depth) {
        if (node == null || depth > 2) {
            return false;
        }
        String resId = node.getViewIdResourceName();
        if (matchesCopyText(resId)) {
            return true;
        }
        CharSequence desc = node.getContentDescription();
        if (desc != null && matchesCopyText(desc.toString())) {
            return true;
        }
        CharSequence text = node.getText();
        if (text != null && matchesCopyText(text.toString())) {
            return true;
        }
        int children = Math.min(node.getChildCount(), 4);
        for (int i = 0; i < children; i++) {
            if (nodeMatchesCopy(node.getChild(i), depth + 1)) {
                return true;
            }
        }
        return false;
    }

    private static boolean matchesCopyText(String raw) {
        if (raw == null || raw.isEmpty()) {
            return false;
        }
        String lower = raw.toLowerCase(Locale.ROOT);
        return lower.contains("copy") || lower.contains("cut") || lower.contains("clipboard");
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
