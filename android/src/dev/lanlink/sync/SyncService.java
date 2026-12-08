package dev.lanlink.sync;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Build;
import android.os.IBinder;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.InputStream;
import java.io.OutputStream;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Always-on bridge: polls the PC for clipboard and file changes, saves new
 * files from the PC, and uploads new camera photos/videos. Runs as a dataSync
 * foreground service so it survives leaving the app.
 */
public class SyncService extends Service {
    static final String TAG = "LanLinkSync";
    static final String CHANNEL = "sync";
    static final int NOTIF_ID = 1001;
    static final String ACTION_SEND = "dev.lanlink.sync.SEND";
    static final String ACTION_STOP = "dev.lanlink.sync.STOP";
    static final String ACTION_START = "dev.lanlink.sync.START";
    static final int PAUSED_ID = 1002;

    static volatile String status = "Starting";
    static volatile boolean running = false;
    private static volatile SyncService instance;

    private Config cfg;
    private ClipboardManager clipboard;
    private Thread worker;
    private volatile boolean alive;
    private String lastImageId = "";
    private long lastNotifyAt = 0;
    private int transferred = 0;
    private boolean hadError = false;

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        cfg = new Config(this);
        clipboard = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) {
            NotificationChannel channel = new NotificationChannel(
                    CHANNEL, "Background sync", NotificationManager.IMPORTANCE_LOW);
            channel.setDescription("Clipboard and file sync with your PC");
            channel.setShowBadge(false);
            nm.createNotificationChannel(channel);
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? null : intent.getAction();
        if (ACTION_STOP.equals(action)) {
            pause();
            return START_NOT_STICKY;
        }

        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) {
            nm.cancel(PAUSED_ID);
        }
        startForeground(NOTIF_ID, buildNotification(status), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);

        if (ACTION_SEND.equals(action)) {
            new Thread(this::sendCurrentClipboard, "lanlink-send").start();
            return START_STICKY;
        }

        if (!running) {
            running = true;
            alive = true;
            worker = new Thread(this::loop, "lanlink-loop");
            worker.start();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        alive = false;
        running = false;
        if (instance == this) {
            instance = null;
        }
        if (worker != null) {
            worker.interrupt();
        }
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }

    @Override
    public void onTaskRemoved(Intent rootIntent) {
        // Swiping the app away should not stop syncing.
        Intent restart = new Intent(this, SyncService.class);
        PendingIntent pending = PendingIntent.getService(
                this, 9, restart, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        AlarmManager alarms = getSystemService(AlarmManager.class);
        if (alarms != null) {
            alarms.set(AlarmManager.ELAPSED_REALTIME, SystemClock.elapsedRealtime() + 1000, pending);
        }
        super.onTaskRemoved(rootIntent);
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    /** Stops syncing but leaves a notification that can bring it back. */
    private void pause() {
        alive = false;
        running = false;
        if (worker != null) {
            worker.interrupt();
        }
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) {
            PendingIntent resume = PendingIntent.getService(this, 5,
                    new Intent(this, SyncService.class).setAction(ACTION_START),
                    PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
            Notification paused = new Notification.Builder(this, CHANNEL)
                    .setSmallIcon(R.drawable.ic_notify)
                    .setContentTitle("LanLink Sync paused")
                    .setContentText("Tap Resume to keep clipboard and files in sync")
                    .setContentIntent(resume)
                    .setAutoCancel(true)
                    .addAction(new Notification.Action.Builder(
                            Icon.createWithResource(this, R.drawable.ic_notify), "Resume", resume).build())
                    .build();
            nm.notify(PAUSED_ID, paused);
        }
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    private void loop() {
        boolean announced = false;
        while (alive) {
            boolean ok = true;
            try {
                if (!cfg.configured()) {
                    publish("Waiting for setup", true);
                    sleep(5000);
                    continue;
                }
                if (!announced) {
                    announced = true;
                    Log.w(TAG, "sync loop running against " + cfg.base());
                }
                boolean changed = false;
                if (cfg.clipboard()) {
                    changed |= syncClipboard();
                }
                if (cfg.files()) {
                    changed |= syncFiles();
                }
                if (cfg.camera()) {
                    changed |= uploadMedia();
                }
                String count = transferred > 0 ? " · " + transferred + " files" : "";
                publish("In sync · " + clock() + count, hadError && !changed);
                hadError = false;
            } catch (Exception e) {
                ok = false;
                hadError = true;
                Log.w(TAG, "sync failed: " + e.getMessage());
                publish("PC unreachable — retrying", false);
            }
            sleep(ok ? 2000 : 6000);
        }
    }

    // ---------------------------------------------------------------- clipboard

    private boolean syncClipboard() throws Exception {
        JSONObject clip = new JSONObject(Api.get(cfg, "/api/clip"));
        String kind = clip.optString("kind", "");
        if ("text".equals(kind)) {
            lastImageId = "";
            String text = clip.optString("text", "");
            if (text.isEmpty() || text.equals(ClipState.lastApplied) || text.equals(ClipState.lastPushed)) {
                return false;
            }
            ClipState.lastApplied = text;
            ClipState.lastPushed = "";
            try {
                clipboard.setPrimaryClip(ClipData.newPlainText("LanLink", text));
                Log.w(TAG, "applied " + text.length() + " chars from PC");
                note("Clipboard from PC: " + preview(text));
            } catch (Exception e) {
                ClipState.lastApplied = "";
                Log.e(TAG, "clipboard write blocked", e);
                return false;
            }
            return true;
        }
        if ("image".equals(kind)) {
            String key = clip.optString("key", "");
            if (key.isEmpty() || key.equals(lastImageId)) {
                return false;
            }
            savePcImage(key);
            lastImageId = key;
            return true;
        }
        lastImageId = "";
        return false;
    }

    private void savePcImage(String key) throws Exception {
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, "clip-" + key + ".png");
        values.put(MediaStore.MediaColumns.MIME_TYPE, "image/png");
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, "Pictures/LanLink");
        values.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri uri = getContentResolver().insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values);
        if (uri == null) {
            return;
        }
        try (OutputStream out = getContentResolver().openOutputStream(uri)) {
            Api.download(cfg, "/api/clip/image", out);
        } catch (Exception e) {
            getContentResolver().delete(uri, null, null);
            throw e;
        }
        values.clear();
        values.put(MediaStore.MediaColumns.IS_PENDING, 0);
        getContentResolver().update(uri, values, null, null);
        transferred++;
        publish("Picture from the PC saved to Pictures/LanLink", true);
    }

    private void sendCurrentClipboard() {
        if (!cfg.configured()) {
            publish("Set the PC address first", true);
            return;
        }
        ClipData clip = clipboard.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) {
            publish("The phone clipboard is empty", true);
            return;
        }
        ClipData.Item item = clip.getItemAt(0);
        Uri uri = item.getUri();
        if (uri != null && isImage(uri)) {
            try {
                sendClipboardImage(uri);
                publish("Clipboard picture sent to the PC", true);
            } catch (Exception e) {
                publish("Could not send the picture", true);
            }
            return;
        }
        CharSequence text = item.coerceToText(this);
        try {
            if (text != null && text.length() > 0) {
                String value = text.toString();
                Api.postText(cfg, value);
                ClipState.lastPushed = value;
                ClipState.lastApplied = "";
                publish("Clipboard sent to the PC", true);
            }
        } catch (Exception e) {
            publish("Could not reach the PC", true);
        }
    }

    private boolean isImage(Uri uri) {
        String type = getContentResolver().getType(uri);
        return type != null && type.startsWith("image/");
    }

    private void sendClipboardImage(Uri uri) throws Exception {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            BitmapFactory.decodeStream(in, null, options);
        }
        int sample = 1;
        while (options.outWidth / sample > 4096 || options.outHeight / sample > 4096) {
            sample *= 2;
        }
        BitmapFactory.Options decode = new BitmapFactory.Options();
        decode.inSampleSize = sample;
        Bitmap bitmap;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            bitmap = BitmapFactory.decodeStream(in, null, decode);
        }
        if (bitmap == null) {
            throw new Exception("could not read the picture");
        }
        java.io.ByteArrayOutputStream png = new java.io.ByteArrayOutputStream();
        bitmap.compress(Bitmap.CompressFormat.PNG, 100, png);
        bitmap.recycle();
        Api.postImage(cfg, png.toByteArray());
    }

    // -------------------------------------------------------------------- files

    private boolean syncFiles() throws Exception {
        JSONArray files = new JSONArray(Api.get(cfg, "/api/files"));
        Set<String> done = cfg.doneFiles();
        boolean changed = false;
        for (int i = 0; i < files.length(); i++) {
            JSONObject file = files.getJSONObject(i);
            String name = file.optString("name", "");
            long size = file.optLong("size", -1);
            if (name.isEmpty() || name.startsWith(".") || name.contains("/") || name.contains("\\")) {
                continue;
            }
            String id = name + "|" + size;
            if (done.contains(id)) {
                continue;
            }
            if (saveDownload(name)) {
                cfg.addDoneFile(id);
                transferred++;
                changed = true;
                publish("Saved " + name, true);
            }
        }
        return changed;
    }

    private boolean saveDownload(String name) throws Exception {
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        values.put(MediaStore.MediaColumns.MIME_TYPE, "application/octet-stream");
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, "Download/LanLink");
        values.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri uri = getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
        if (uri == null) {
            return false;
        }
        try (OutputStream out = getContentResolver().openOutputStream(uri)) {
            Api.download(cfg, "/api/download?name=" + Uri.encode(name), out);
        } catch (Exception e) {
            getContentResolver().delete(uri, null, null);
            throw e;
        }
        values.clear();
        values.put(MediaStore.MediaColumns.IS_PENDING, 0);
        getContentResolver().update(uri, values, null, null);
        return true;
    }

    // ------------------------------------------------------------------- media

    private boolean uploadMedia() {
        if (!hasMediaPermission()) {
            return false;
        }
        long baseline = cfg.mediaBaseline();
        if (baseline == 0) {
            // First run: only new photos/videos from now on, never the old gallery.
            cfg.setMediaBaseline(System.currentTimeMillis() / 1000);
            return false;
        }
        Set<String> done = cfg.doneMedia();
        boolean changed = false;
        int sent = 0;
        for (Uri uri : recentMedia(baseline)) {
            String id = uri.toString();
            if (done.contains(id)) {
                continue;
            }
            try {
                if (uploadOne(uri)) {
                    cfg.addDoneMedia(id);
                    transferred++;
                    changed = true;
                    sent++;
                    publish("Uploaded a new photo/video", true);
                }
            } catch (Exception e) {
                Log.w(TAG, "media upload failed: " + e.getMessage());
            }
            if (sent >= 3) {
                break;
            }
        }
        return changed;
    }

    private List<Uri> recentMedia(long since) {
        List<Uri> items = new ArrayList<>();
        String selection = MediaStore.MediaColumns.DATE_ADDED + " > ? AND "
                + MediaStore.MediaColumns.RELATIVE_PATH + " LIKE ?";
        String[] args = {String.valueOf(since), "DCIM/%"};
        String order = MediaStore.MediaColumns.DATE_ADDED + " ASC";
        queryMedia(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, selection, args, order, items);
        queryMedia(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, selection, args, order, items);
        return items;
    }

    private void queryMedia(Uri collection, String selection, String[] args, String order, List<Uri> into) {
        String[] columns = {MediaStore.MediaColumns._ID};
        try (Cursor cursor = getContentResolver().query(collection, columns, selection, args, order)) {
            if (cursor == null) {
                return;
            }
            int id = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns._ID);
            while (cursor.moveToNext()) {
                into.add(ContentUris.withAppendedId(collection, cursor.getLong(id)));
            }
        } catch (Exception e) {
            Log.w(TAG, "media query failed: " + e.getMessage());
        }
    }

    private boolean uploadOne(Uri uri) throws Exception {
        String name = null;
        String type = null;
        long size = -1;
        ContentResolver resolver = getContentResolver();
        try (Cursor cursor = resolver.query(uri, new String[]{
                MediaStore.MediaColumns.DISPLAY_NAME,
                MediaStore.MediaColumns.SIZE,
                MediaStore.MediaColumns.MIME_TYPE}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                name = cursor.getString(0);
                size = cursor.getLong(1);
                type = cursor.getString(2);
            }
        }
        if (name == null || size <= 0) {
            return false;
        }
        try (InputStream in = resolver.openInputStream(uri)) {
            if (in == null) {
                return false;
            }
            Api.postFile(cfg, name, in, size, type == null ? "application/octet-stream" : type);
        }
        return true;
    }

    private boolean hasMediaPermission() {
        if (Build.VERSION.SDK_INT >= 33) {
            return checkSelfPermission(android.Manifest.permission.READ_MEDIA_IMAGES) == PackageManager.PERMISSION_GRANTED
                    || checkSelfPermission(android.Manifest.permission.READ_MEDIA_VIDEO) == PackageManager.PERMISSION_GRANTED;
        }
        return checkSelfPermission(android.Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED;
    }

    // -------------------------------------------------------------- notification

    private Notification buildNotification(String text) {
        PendingIntent setup = PendingIntent.getActivity(this, 2,
                new Intent(this, SetupActivity.class), PendingIntent.FLAG_IMMUTABLE);

        PendingIntent open = setup;
        if (cfg.configured()) {
            Intent browse = new Intent(Intent.ACTION_VIEW,
                    Uri.parse(cfg.base() + "/#" + cfg.token()));
            open = PendingIntent.getActivity(this, 3, browse, PendingIntent.FLAG_IMMUTABLE);
        }

        PendingIntent send = PendingIntent.getService(this, 1,
                new Intent(this, SyncService.class).setAction(ACTION_SEND),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent stop = PendingIntent.getService(this, 4,
                new Intent(this, SyncService.class).setAction(ACTION_STOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);

        Icon icon = Icon.createWithResource(this, R.drawable.ic_notify);
        return new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_notify)
                .setContentTitle("LanLink Sync")
                .setContentText(text)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setShowWhen(false)
                .setContentIntent(setup)
                .addAction(new Notification.Action.Builder(icon, "Send clipboard", send).build())
                .addAction(new Notification.Action.Builder(icon, "Open page", open).build())
                .addAction(new Notification.Action.Builder(icon, "Stop", stop).build())
                .build();
    }

    private void publish(String text, boolean force) {
        long now = SystemClock.elapsedRealtime();
        if (!force && now - lastNotifyAt < 15000) {
            return;
        }
        status = text;
        lastNotifyAt = now;
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) {
            nm.notify(NOTIF_ID, buildNotification(text));
        }
    }

    /** Lets the accessibility bridge report progress in the same notification. */
    static void note(String text) {
        SyncService service = instance;
        if (service != null) {
            service.publish(text, true);
        }
    }

    static String preview(String text) {
        String flat = text.replace('\n', ' ').replace('\r', ' ').trim();
        return flat.length() > 40 ? flat.substring(0, 40) + "…" : flat;
    }

    private static String clock() {
        return new SimpleDateFormat("HH:mm", Locale.getDefault()).format(new Date());
    }

    private static void sleep(long millis) {
        try {
            Thread.sleep(millis);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        }
    }
}
