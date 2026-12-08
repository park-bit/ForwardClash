package dev.lanlink.sync;

import android.content.ClipData;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.util.Log;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Shared clipboard state and upload helpers used across service, bridge, and capture helper. */
final class ClipState {
    private static final String TAG = "LanLinkClip";
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();

    /** Text this app wrote to the phone clipboard, so its own event is ignored. */
    static volatile String lastApplied = "";
    /** Last text the phone copied and we sent to the PC. */
    static volatile String lastPushed = "";
    /** Last clipboard image URI sent automatically, to avoid re-sending on unrelated events. */
    static volatile String lastImageUri = "";

    private ClipState() {
    }

    static boolean isImage(Context context, Uri uri) {
        String type = context.getContentResolver().getType(uri);
        return type != null && type.startsWith("image/");
    }

    static void pushAuto(Context context, Config cfg, ClipData clip) {
        if (cfg == null || !cfg.configured() || !cfg.clipboard() || clip == null || clip.getItemCount() == 0) {
            return;
        }
        Context appContext = context.getApplicationContext();
        ClipData.Item item = clip.getItemAt(0);
        Uri uri = item.getUri();
        if (uri != null && isImage(appContext, uri)) {
            String key = uri.toString();
            if (key.equals(lastImageUri)) {
                return;
            }
            lastImageUri = key;
            IO.execute(() -> {
                try {
                    sendImage(appContext, cfg, uri);
                    Log.w(TAG, "sent clipboard image");
                    SyncService.note("Clipboard picture sent to PC");
                } catch (Exception e) {
                    lastImageUri = "";
                    Log.w(TAG, "image send failed: " + e.getMessage());
                }
            });
            return;
        }
        CharSequence text = item.coerceToText(appContext);
        if (text == null || text.length() == 0) {
            return;
        }
        String value = text.toString();
        if (value.equals(lastApplied) || value.equals(lastPushed)) {
            return;
        }
        lastPushed = value;
        IO.execute(() -> {
            try {
                Api.postText(cfg, value);
                lastApplied = "";
                Log.w(TAG, "sent " + value.length() + " clipboard chars");
                SyncService.note("Clipboard sent to PC: " + SyncService.preview(value));
            } catch (Exception e) {
                lastPushed = "";
                Log.w(TAG, "text send failed: " + e.getMessage());
            }
        });
    }

    static void sendImage(Context context, Config cfg, Uri uri) throws Exception {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        try (InputStream in = context.getContentResolver().openInputStream(uri)) {
            BitmapFactory.decodeStream(in, null, bounds);
        }
        int sample = 1;
        while (bounds.outWidth / sample > 4096 || bounds.outHeight / sample > 4096) {
            sample *= 2;
        }
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inSampleSize = sample;
        Bitmap bitmap;
        try (InputStream in = context.getContentResolver().openInputStream(uri)) {
            bitmap = BitmapFactory.decodeStream(in, null, options);
        }
        if (bitmap == null) {
            throw new Exception("could not read the picture");
        }
        ByteArrayOutputStream png = new ByteArrayOutputStream();
        bitmap.compress(Bitmap.CompressFormat.PNG, 100, png);
        bitmap.recycle();
        Api.postImage(cfg, png.toByteArray());
    }
}
