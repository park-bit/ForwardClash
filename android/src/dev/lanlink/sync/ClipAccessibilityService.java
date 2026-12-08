package dev.lanlink.sync;

import android.accessibilityservice.AccessibilityService;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.util.Log;
import android.view.accessibility.AccessibilityEvent;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Android 10+ only lets the focused app or an accessibility service read the
 * clipboard, so this binding is what makes background phone-to-PC sync work.
 * It never inspects screen content: it only watches clipboard changes.
 */
public class ClipAccessibilityService extends AccessibilityService {
    private static final String TAG = "LanLinkClip";

    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final ClipboardManager.OnPrimaryClipChangedListener listener = this::onClipChanged;

    private ClipboardManager clipboard;
    private Config cfg;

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
        if (clipboard != null) {
            clipboard.removePrimaryClipChangedListener(listener);
        }
        io.shutdownNow();
        super.onDestroy();
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {
        // Clipboard listening does not need events.
    }

    @Override
    public void onInterrupt() {
    }

    private void onClipChanged() {
        if (cfg == null || !cfg.configured() || !cfg.clipboard()) {
            return;
        }
        ClipData clip = clipboard.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) {
            return;
        }
        ClipData.Item item = clip.getItemAt(0);
        Uri uri = item.getUri();
        if (uri != null && isImage(uri)) {
            // coerceToText() would turn a picture URI into its content:// path.
            io.execute(() -> sendImage(uri));
            return;
        }
        CharSequence text = item.coerceToText(this);
        if (text != null && text.length() > 0) {
            String value = text.toString();
            if (value.equals(ClipState.lastApplied) || value.equals(ClipState.lastPushed)) {
                return;
            }
            ClipState.lastPushed = value;
            io.execute(() -> {
                try {
                    Api.postText(cfg, value);
                    ClipState.lastApplied = "";
                    Log.w(TAG, "sent " + value.length() + " clipboard chars");
                    SyncService.note("Clipboard sent to PC: " + SyncService.preview(value));
                } catch (Exception e) {
                    Log.w(TAG, "text send failed: " + e.getMessage());
                    ClipState.lastPushed = "";
                }
            });
            return;
        }
    }

    private boolean isImage(Uri uri) {
        String type = getContentResolver().getType(uri);
        return type != null && type.startsWith("image/");
    }

    private void sendImage(Uri uri) {
        try {
            BitmapFactory.Options bounds = new BitmapFactory.Options();
            bounds.inJustDecodeBounds = true;
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                BitmapFactory.decodeStream(in, null, bounds);
            }
            int sample = 1;
            while (bounds.outWidth / sample > 4096 || bounds.outHeight / sample > 4096) {
                sample *= 2;
            }
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inSampleSize = sample;
            Bitmap bitmap;
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                bitmap = BitmapFactory.decodeStream(in, null, options);
            }
            if (bitmap == null) {
                return;
            }
            ByteArrayOutputStream png = new ByteArrayOutputStream();
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, png);
            bitmap.recycle();
            Api.postImage(cfg, png.toByteArray());
            Log.i(TAG, "sent clipboard image");
        } catch (Exception e) {
            Log.w(TAG, "image send failed: " + e.getMessage());
        }
    }
}
