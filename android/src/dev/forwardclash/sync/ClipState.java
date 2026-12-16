package dev.forwardclash.sync;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.util.Log;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.security.MessageDigest;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Shared clipboard state and upload helpers used across service, bridge, and capture helper. */
final class ClipState {
    private static final String TAG = "ForwardClashClip";
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();

    /** Text this app wrote to the phone clipboard, so its own event is ignored. */
    static volatile String lastApplied = "";
    /** Last text the phone copied and we sent to the PC. */
    static volatile String lastPushed = "";
    /** MediaStore URI this app wrote from the PC clipboard, to avoid echoing it back. */
    static volatile String lastAppliedImageUri = "";
    /** SHA-256 of the last image pushed to the PC, so reused FileProvider URIs still sync new images. */
    static volatile String lastPushedImageHash = "";
    /** Key returned by PC /api/clip/image so the phone does not re-download its own upload. */
    static volatile String lastPushedImageKey = "";
    /** Elapsed realtime when this app last wrote to the phone clipboard. */
    static volatile long lastSelfWriteAt = 0;
    /** Wall-clock timestamp of the most recently observed local phone clipboard item. */
    static volatile long lastSeenTimestamp = 0;

    private ClipState() {
    }

    static long clipTimestamp(ClipData clip) {
        if (clip == null || clip.getDescription() == null) {
            return 0;
        }
        return clip.getDescription().getTimestamp();
    }

    static boolean isImage(Context context, ClipData clip, Uri uri) {
        if (uri == null) {
            return false;
        }
        String type = context.getContentResolver().getType(uri);
        if (type != null && type.startsWith("image/")) {
            return true;
        }
        if (clip != null) {
            ClipDescription desc = clip.getDescription();
            if (desc != null) {
                for (int i = 0; i < desc.getMimeTypeCount(); i++) {
                    String mime = desc.getMimeType(i);
                    if (mime != null && mime.startsWith("image/")) {
                        return true;
                    }
                }
            }
        }
        String path = uri.getPath();
        if (path != null) {
            String lower = path.toLowerCase(java.util.Locale.US);
            if (lower.endsWith(".png") || lower.endsWith(".jpg") || lower.endsWith(".jpeg")
                    || lower.endsWith(".webp") || lower.endsWith(".gif")) {
                return true;
            }
        }
        return false;
    }

    static void pushAuto(Context context, Config cfg, ClipData clip, Runnable afterLocalRead) {
        if (cfg == null || !cfg.configured() || !cfg.clipboard() || clip == null || clip.getItemCount() == 0) {
            if (afterLocalRead != null) {
                afterLocalRead.run();
            }
            return;
        }
        Context appContext = context.getApplicationContext();
        ClipData.Item item = clip.getItemAt(0);
        Uri uri = item.getUri();
        if (uri != null && isImage(appContext, clip, uri)) {
            if (uri.toString().equals(lastAppliedImageUri)) {
                if (afterLocalRead != null) {
                    afterLocalRead.run();
                }
                return;
            }
            IO.execute(() -> {
                byte[] png = null;
                Exception lastErr = null;
                for (int attempt = 0; attempt < 2; attempt++) {
                    try {
                        png = encodeImage(appContext, uri);
                        break;
                    } catch (Exception e) {
                        lastErr = e;
                        try {
                            Thread.sleep(250);
                        } catch (InterruptedException ignored) {
                            Thread.currentThread().interrupt();
                            break;
                        }
                    }
                }
                if (afterLocalRead != null) {
                    afterLocalRead.run();
                }
                if (png == null) {
                    Log.w(TAG, "image read failed: " + (lastErr == null ? "unknown" : lastErr.getMessage()));
                    return;
                }
                pushPreparedImage(cfg, png);
            });
            return;
        }
        CharSequence text = item.coerceToText(appContext);
        if (afterLocalRead != null) {
            afterLocalRead.run();
        }
        if (text == null || text.length() == 0) {
            return;
        }
        String value = text.toString();
        if (value.equals(lastApplied) || value.equals(lastPushed)) {
            return;
        }
        IO.execute(() -> pushPreparedText(cfg, value));
    }

    /** Reads and uploads a new clipboard item synchronously on a background thread. */
    static boolean pushNow(Context context, Config cfg, ClipData clip) {
        if (cfg == null || !cfg.configured() || !cfg.clipboard() || clip == null || clip.getItemCount() == 0) {
            return false;
        }
        Context appContext = context.getApplicationContext();
        ClipData.Item item = clip.getItemAt(0);
        Uri uri = item.getUri();
        if (uri != null && isImage(appContext, clip, uri)) {
            if (uri.toString().equals(lastAppliedImageUri)) {
                return false;
            }
            try {
                byte[] png = encodeImage(appContext, uri);
                return pushPreparedImage(cfg, png);
            } catch (Exception e) {
                Log.w(TAG, "image read failed: " + e.getMessage());
                return false;
            }
        }
        CharSequence text = item.coerceToText(appContext);
        if (text == null || text.length() == 0) {
            return false;
        }
        return pushPreparedText(cfg, text.toString());
    }

    private static boolean pushPreparedImage(Config cfg, byte[] png) {
        String hash = sha256(png);
        if (!hash.isEmpty() && hash.equals(lastPushedImageHash)) {
            return false;
        }
        try {
            String resp = Api.postImage(cfg, png);
            lastPushedImageHash = hash;
            lastApplied = "";
            lastAppliedImageUri = "";
            SyncService.clearLastImage();
            recordPushedImageKey(resp);
            Log.w(TAG, "sent clipboard image (" + png.length + " bytes)");
            SyncService.note("Clipboard picture sent to PC");
            return true;
        } catch (Exception e) {
            Log.w(TAG, "image send failed: " + e.getMessage());
            return false;
        }
    }

    private static boolean pushPreparedText(Config cfg, String value) {
        if (value == null || value.isEmpty() || value.equals(lastApplied) || value.equals(lastPushed)) {
            return false;
        }
        lastPushed = value;
        try {
            Api.postText(cfg, value);
            lastApplied = "";
            lastAppliedImageUri = "";
            lastPushedImageHash = "";
            lastPushedImageKey = "";
            SyncService.clearLastImage();
            Log.w(TAG, "sent " + value.length() + " clipboard chars");
            SyncService.note("Clipboard sent to PC: " + SyncService.preview(value));
            return true;
        } catch (Exception e) {
            lastPushed = "";
            Log.w(TAG, "text send failed: " + e.getMessage());
            return false;
        }
    }

    static byte[] encodeImage(Context context, Uri uri) throws Exception {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        try (InputStream in = context.getContentResolver().openInputStream(uri)) {
            if (in == null) {
                throw new Exception("cannot open picture stream");
            }
            BitmapFactory.decodeStream(in, null, bounds);
        }
        int sample = 1;
        while (bounds.outWidth / sample > 2048 || bounds.outHeight / sample > 2048) {
            sample *= 2;
        }
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inSampleSize = sample;
        Bitmap bitmap;
        try (InputStream in = context.getContentResolver().openInputStream(uri)) {
            if (in == null) {
                throw new Exception("cannot open picture stream");
            }
            bitmap = BitmapFactory.decodeStream(in, null, options);
        }
        if (bitmap == null) {
            throw new Exception("could not read the picture");
        }
        ByteArrayOutputStream png = new ByteArrayOutputStream();
        bitmap.compress(Bitmap.CompressFormat.PNG, 100, png);
        bitmap.recycle();
        return png.toByteArray();
    }

    static void recordPushedImageKey(String responseJson) {
        if (responseJson == null || responseJson.isEmpty()) {
            return;
        }
        try {
            String key = new JSONObject(responseJson).optString("key", "");
            if (!key.isEmpty()) {
                lastPushedImageKey = key;
            }
        } catch (Exception ignored) {
        }
    }

    private static String sha256(byte[] data) {
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256").digest(data);
            StringBuilder sb = new StringBuilder(digest.length * 2);
            for (byte b : digest) {
                sb.append(Character.forDigit((b >> 4) & 0xf, 16));
                sb.append(Character.forDigit(b & 0xf, 16));
            }
            return sb.toString();
        } catch (Exception e) {
            return "";
        }
    }
}
