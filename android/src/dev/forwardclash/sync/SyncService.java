package dev.forwardclash.sync;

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
import android.content.res.AssetFileDescriptor;
import android.database.Cursor;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.util.Log;
import android.webkit.MimeTypeMap;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Always-on bridge: polls the PC for clipboard and file changes, saves new
 * files from the PC, and uploads new camera photos/videos. Runs as a dataSync
 * foreground service so it survives leaving the app.
 */
public class SyncService extends Service {
    static final String TAG = "ForwardClashSync";
    /** Visible, silent foreground notice. It must stay visible: phones kill apps
     *  whose foreground notice is hidden, which silently breaks reconnects. */
    static final String CHANNEL = "sync_live";
    static final int NOTIF_ID = 1001;
    static final String ACTION_SEND = "dev.forwardclash.sync.SEND";
    static final String ACTION_MIRROR = "dev.forwardclash.sync.MIRROR";
    static final String ACTION_STOP = "dev.forwardclash.sync.STOP";
    static final String ACTION_START = "dev.forwardclash.sync.START";
    static final String ACTION_RESUME_BRIDGE = "dev.forwardclash.sync.RESUME_BRIDGE";
    static final String ACTION_SHARE_URIS = "dev.forwardclash.sync.SHARE_URIS";
    static final String ACTION_SHARE_TEXT = "dev.forwardclash.sync.SHARE_TEXT";
    static final String EXTRA_URIS = "uris";
    static final int PAUSED_ID = 1002;
    static final int UPI_PAUSED_ID = 1003;
    private static final int WATCHDOG_ID = 11;
    /** How often the safety net checks that sync is still alive. */
    private static final long WATCHDOG_INTERVAL_MS = 4 * 60 * 1000L;

    static volatile String status = "Starting";
    static volatile boolean running = false;
    private static volatile SyncService instance;

    private final ExecutorService uploads = Executors.newSingleThreadExecutor();
    private final ExecutorService cmdExec = Executors.newCachedThreadPool();
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ClipboardManager.OnPrimaryClipChangedListener clipListener = this::onPrimaryClipChanged;
    private Config cfg;
    private ClipboardManager clipboard;
    private Thread worker;
    private Thread cmdWorker;
    private volatile boolean alive;
    private volatile boolean clipPrimed = false;
    private String lastImageId = "";
    private String lastNotifiedText = "";
    private long lastNotifyAt = 0;
    private long lastSlowSyncAt = 0;
    private boolean appsSynced = false;
    private int transferred = 0;
    private boolean hadError = false;

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        cfg = new Config(this);
        SelfHeal.enforcePreference(this);
        scheduleWatchdog(this);
        KeepAliveJobService.schedule(this);
        clipboard = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        if (clipboard != null) {
            try {
                clipboard.addPrimaryClipChangedListener(clipListener);
                primeLocalClipboard();
            } catch (Exception e) {
                Log.w(TAG, "clipboard listener register failed", e);
            }
        }
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) {
            // Drop legacy channels: the old one was "silent by default" and many
            // phones then treat the app as a background app and kill it.
            nm.deleteNotificationChannel("sync");
            nm.deleteNotificationChannel("sync_quiet");
            NotificationChannel channel = new NotificationChannel(
                    CHANNEL, "Background sync", NotificationManager.IMPORTANCE_LOW);
            channel.setDescription("Keeps ForwardClash connected. Leave this notice on for reliable reconnects.");
            channel.setShowBadge(false);
            channel.setSound(null, null);
            channel.enableVibration(false);
            nm.createNotificationChannel(channel);
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? null : intent.getAction();
        if (ACTION_STOP.equals(action)) {
            cfg.setSyncPaused(true);
            pause();
            return START_NOT_STICKY;
        }

        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) {
            nm.cancel(PAUSED_ID);
        }
        startForeground(NOTIF_ID, buildNotification(status), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);

        if (ACTION_START.equals(action)) {
            cfg.setSyncPaused(false);
            scheduleWatchdog(this);
        } else if (action == null && cfg.syncPaused()) {
            stopForeground(STOP_FOREGROUND_REMOVE);
            stopSelf();
            return START_NOT_STICKY;
        }

        if (ACTION_SEND.equals(action)) {
            new Thread(this::sendCurrentClipboard, "forwardclash-send").start();
        } else if (ACTION_RESUME_BRIDGE.equals(action)) {
            resumeClipboardBridge();
        } else if (ACTION_MIRROR.equals(action)) {
            new Thread(this::triggerMirror, "forwardclash-mirror").start();
        } else if (ACTION_SHARE_URIS.equals(action)) {
            @SuppressWarnings("deprecation")
            ArrayList<Uri> uris = intent.getParcelableArrayListExtra(EXTRA_URIS);
            if (uris != null && !uris.isEmpty()) {
                uploads.execute(() -> uploadShared(uris));
            }
        } else if (ACTION_SHARE_TEXT.equals(action)) {
            String text = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (text != null && !text.isEmpty()) {
                uploads.execute(() -> pushSharedText(text));
            }
        }

        if (!running) {
            running = true;
            alive = true;
            worker = new Thread(this::loop, "forwardclash-loop");
            worker.start();
            cmdWorker = new Thread(this::commandLoop, "forwardclash-cmd");
            cmdWorker.start();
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
        if (clipboard != null) {
            try {
                clipboard.removePrimaryClipChangedListener(clipListener);
            } catch (Exception ignored) {
            }
        }
        if (worker != null) {
            worker.interrupt();
        }
        if (cmdWorker != null) {
            cmdWorker.interrupt();
        }
        uploads.shutdownNow();
        cmdExec.shutdownNow();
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
        cancelWatchdog(this);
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
                    .setContentTitle("ForwardClash paused")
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
                SelfHeal.maybeHeal(this);
                if (cfg.clipboard()) {
                    changed |= pushLocalClipboardIfChanged();
                    changed |= syncClipboard();
                }
                if (cfg.files()) {
                    changed |= syncFiles();
                }
                if (cfg.camera()) {
                    changed |= uploadMedia();
                }
                syncTelemetryAndState();
                String count = transferred > 0 ? " (" + transferred + " files)" : "";
                publish("Connected" + count, hadError && !changed);
                hadError = false;
            } catch (Exception e) {
                ok = false;
                hadError = true;
                Log.w(TAG, "sync failed: " + e.getMessage());
                Api.PcEndpoint found = Api.discoverPc(cfg, 2);
                if (found != null && (!found.host.equals(cfg.host()) || found.port != cfg.port())) {
                    cfg.setEndpoint(found.host, found.port);
                    Log.w(TAG, "rediscovered PC at " + cfg.base());
                    continue;
                }
                publish("PC unreachable - retrying", false);
            }
            sleep(ok ? 2000 : 6000);
        }
    }

    static void triggerImmediateSync() {
        SyncService svc = instance;
        if (svc == null || !svc.cfg.configured()) {
            return;
        }
        svc.cmdExec.execute(() -> {
            try {
                svc.pushNotificationsAndCallsNow();
            } catch (Exception ignored) {
            }
        });
    }

    private void syncTelemetryAndState() throws Exception {
        Api.postJson(cfg, "/api/phone/telemetry", PhoneBridge.collectTelemetry(this, cfg));
        // Each part is guarded on its own: one failing source (a media session
        // without metadata, a revoked permission, ...) must not stop the rest.
        if (cfg.mediaCtrl()) {
            try {
                Api.postJson(cfg, "/api/phone/media", NotifyListenerService.readMediaState(this));
            } catch (Exception ignored) {
            }
        }
        try {
            pushNotificationsAndCallsNow();
        } catch (Exception ignored) {
        }
        long now = SystemClock.elapsedRealtime();
        if (now - lastSlowSyncAt < 15000) {
            return;
        }
        lastSlowSyncAt = now;
        if (cfg.calls() || cfg.contacts()) {
            try {
                Api.postJson(cfg, "/api/phone/calls", PhoneBridge.readCallSnapshot(this, cfg));
            } catch (Exception ignored) {
            }
        }
        if (cfg.messages() || cfg.notifications()) {
            try {
                List<JSONObject> chats = new ArrayList<>();
                NotifyListenerService.snapshot(this, chats);
                JSONArray threads = PhoneBridge.readSmsThreads(this, chats);
                if (threads.length() > 0) {
                    Api.postJson(cfg, "/api/phone/messages", new JSONObject().put("threads", threads));
                }
            } catch (Exception ignored) {
            }
        }
        if (!appsSynced) {
            try {
                appsSynced = true;
                JSONArray apps = PhoneBridge.listInstalledApps(this);
                if (apps.length() > 0) {
                    Api.postJson(cfg, "/api/phone/apps", new JSONObject().put("apps", apps));
                }
            } catch (Exception e) {
                appsSynced = false;
            }
        }
    }

    private void pushNotificationsAndCallsNow() throws Exception {
        if (cfg.notifications() && NotifyListenerService.isEnabled(this)) {
            List<JSONObject> chats = new ArrayList<>();
            JSONArray notifs = NotifyListenerService.snapshot(this, chats);
            Api.postJson(cfg, "/api/phone/notifications", new JSONObject().put("notifications", notifs));
        }
    }

    private void commandLoop() {
        while (alive) {
            try {
                if (!cfg.configured()) {
                    sleep(3000);
                    continue;
                }
                String raw = Api.get(cfg, "/api/phone/poll?wait=2000", 6000);
                JSONObject res = new JSONObject(raw);
                JSONArray cmds = res.optJSONArray("commands");
                if (cmds != null) {
                    for (int i = 0; i < cmds.length(); i++) {
                        JSONObject cmd = cmds.optJSONObject(i);
                        if (cmd != null) {
                            cmdExec.execute(() -> executeCommand(cmd));
                        }
                    }
                }
            } catch (Exception e) {
                sleep(1500);
            }
        }
    }

    private void executeCommand(JSONObject cmd) {
        String op = cmd.optString("op", "");
        JSONObject p = cmd.optJSONObject("params");
        if (p == null) {
            p = new JSONObject();
        }
        String rpcId = p.optString("rpcId", "");
        try {
            if ("notify.dismiss".equals(op)) {
                NotifyListenerService.dismiss(p.optString("key", ""));
            } else if ("notify.clear_all".equals(op)) {
                NotifyListenerService.clearAllNotifs();
            } else if ("notify.reply".equals(op) || "chat.reply".equals(op)) {
                NotifyListenerService.sendInlineReply(this, p.optString("key", ""), p.optString("text", ""));
            } else if ("notify.action".equals(op)) {
                NotifyListenerService.triggerAction(this, p.optString("key", ""), p.optInt("actionIndex", 0));
            } else if ("notify.show".equals(op)) {
                publish(p.optString("title", "PC Alert") + ": " + p.optString("text", ""), true);
            } else if ("sms.send".equals(op)) {
                PhoneBridge.sendSms(this, p.optString("address", ""), p.optString("text", ""));
            } else if ("sms.sync".equals(op)) {
                lastSlowSyncAt = 0;
                syncTelemetryAndState();
            } else if ("sms.thread".equals(op)) {
                JSONArray msgs = PhoneBridge.readSmsThreadMessages(this, p.optString("threadId", ""));
                replyRpcJson(rpcId, new JSONObject().put("messages", msgs));
            } else if ("call.ring".equals(op)) {
                Intent ri = new Intent(this, RingActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP)
                        .putExtra("durationMs", p.optLong("durationMs", 12000L));
                startActivity(ri);
            } else if ("call.stop_ring".equals(op)) {
                RingActivity.stopActive();
            } else if ("call.sync".equals(op)) {
                lastSlowSyncAt = 0;
                syncTelemetryAndState();
            } else if (op.startsWith("call.")) {
                PhoneBridge.handleCallCommand(this, op, p);
            } else if ("toggle.set".equals(op)) {
                PhoneBridge.applyToggle(this, p);
            } else if ("media.cmd".equals(op)) {
                NotifyListenerService.sendMediaCommand(this, p.optString("action", "play_pause"));
            } else if ("link.open".equals(op)) {
                String url = p.optString("url", "").trim();
                if (url.startsWith("http://") || url.startsWith("https://") || url.startsWith("geo:")) {
                    Intent view = new Intent(Intent.ACTION_VIEW, Uri.parse(url))
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    startActivity(view);
                }
            } else if ("clip.push".equals(op)) {
                String text = p.optString("text", "");
                if (!text.isEmpty()) {
                    main.post(() -> {
                        try {
                            clipboard.setPrimaryClip(ClipData.newPlainText("ForwardClash", text));
                        } catch (Exception ignored) {
                        }
                    });
                }
            } else if ("type.text".equals(op)) {
                ClipAccessibilityService.injectText(p.optString("text", ""), p.optBoolean("enter", false));
            } else if ("camera.photo".equals(op) || "camera.scan".equals(op)) {
                Intent ci = new Intent(this, ContinuityCameraActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP)
                        .putExtra("mode", "camera.scan".equals(op) ? "scan" : "photo");
                startActivity(ci);
            } else if ("voice.record".equals(op)) {
                Intent vi = new Intent(this, VoiceRecorderActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
                startActivity(vi);
            } else if ("webcam.start".equals(op)) {
                Intent wi = new Intent(this, WebcamActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
                startActivity(wi);
            } else if ("webcam.stop".equals(op)) {
                WebcamActivity.stopActive();
            } else if ("photos.list".equals(op)) {
                JSONObject res = PhoneBridge.listPhotos(this, p.optString("album", "all"), p.optInt("limit", 60));
                replyRpcJson(rpcId, res);
            } else if ("photos.thumb".equals(op)) {
                byte[] jpg = PhoneBridge.readPhotoThumb(this, p.optString("id", ""));
                replyRpcBlob(rpcId, jpg, "image/jpeg");
            } else if ("photos.full".equals(op)) {
                byte[] raw = PhoneBridge.readPhotoFull(this, p.optString("id", ""));
                replyRpcBlob(rpcId, raw, "image/jpeg");
            } else if ("photos.action".equals(op)) {
                boolean ok = PhoneBridge.deletePhoto(this, p.optString("id", ""));
                replyRpcJson(rpcId, new JSONObject().put("ok", ok));
            } else if ("storage.list".equals(op)) {
                requireStorage();
                replyRpcJson(rpcId, PhoneBridge.listStorage(p.optString("path", "")));
            } else if ("storage.read".equals(op)) {
                requireStorage();
                byte[] data = PhoneBridge.readStorageFile(p.optString("path", ""));
                replyRpcBlob(rpcId, data, "application/octet-stream");
            } else if ("storage.action".equals(op)) {
                requireStorage();
                replyRpcJson(rpcId, PhoneBridge.storageAction(p.optString("op", ""), p.optString("path", "")));
            }
        } catch (Exception e) {
            if (!rpcId.isEmpty()) {
                try {
                    Api.postJson(cfg, "/api/phone/rpc/reply",
                            new JSONObject().put("rpcId", rpcId).put("error", String.valueOf(e.getMessage())));
                } catch (Exception ignored) {
                }
            }
        }
    }

    /**
     * Storage browsing is the one phone feature with a plain opt-in toggle in
     * the app, so enforce it instead of trusting the PC to ask nicely.
     */
    private void requireStorage() {
        if (!cfg.storage()) {
            throw new IllegalStateException(
                    "Phone storage browsing is off. Turn on 'Allow PC to browse phone storage' in the phone app.");
        }
    }

    private void replyRpcJson(String rpcId, JSONObject result) throws Exception {
        if (rpcId == null || rpcId.isEmpty()) {
            return;
        }
        Api.postJson(cfg, "/api/phone/rpc/reply", new JSONObject().put("rpcId", rpcId).put("result", result));
    }

    private void replyRpcBlob(String rpcId, byte[] bytes, String contentType) throws Exception {
        if (rpcId == null || rpcId.isEmpty()) {
            return;
        }
        if (bytes == null) {
            Api.postJson(cfg, "/api/phone/rpc/reply", new JSONObject().put("rpcId", rpcId).put("error", "not found"));
            return;
        }
        Api.postBytes(cfg, "/api/phone/rpc/blob?id=" + Uri.encode(rpcId), bytes, contentType);
    }

    // ---------------------------------------------------------------- clipboard

    private void primeLocalClipboard() {
        if (clipboard == null) {
            return;
        }
        try {
            ClipData clip = clipboard.getPrimaryClip();
            if (clip != null) {
                ClipState.lastSeenTimestamp = ClipState.clipTimestamp(clip);
                clipPrimed = true;
            }
        } catch (SecurityException ignored) {
        } catch (Exception e) {
            Log.w(TAG, "clipboard prime failed", e);
        }
    }

    private void onPrimaryClipChanged() {
        if (cfg == null || !cfg.configured() || !cfg.clipboard() || clipboard == null) {
            return;
        }
        if (SystemClock.elapsedRealtime() - ClipState.lastSelfWriteAt < 1200) {
            return;
        }
        try {
            ClipData clip = clipboard.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) {
                return;
            }
            ClipState.lastSeenTimestamp = ClipState.clipTimestamp(clip);
            clipPrimed = true;
            ClipState.pushAuto(this, cfg, clip, null);
        } catch (SecurityException ignored) {
        } catch (Exception e) {
            Log.w(TAG, "clipboard listener read failed", e);
        }
    }

    private boolean pushLocalClipboardIfChanged() {
        if (clipboard == null || SystemClock.elapsedRealtime() - ClipState.lastSelfWriteAt < 1200) {
            return false;
        }
        try {
            ClipData clip = clipboard.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) {
                return false;
            }
            long ts = ClipState.clipTimestamp(clip);
            if (!clipPrimed) {
                ClipState.lastSeenTimestamp = ts;
                clipPrimed = true;
                return false;
            }
            if (ts != 0 && ts == ClipState.lastSeenTimestamp) {
                return false;
            }
            ClipState.lastSeenTimestamp = ts;
            return ClipState.pushNow(this, cfg, clip);
        } catch (SecurityException ignored) {
            // Expected on devices without ADB READ_CLIPBOARD grant; foreground/tile/bridge still pushes.
            return false;
        } catch (Exception e) {
            Log.w(TAG, "clipboard poll failed", e);
            return false;
        }
    }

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
            ClipState.lastAppliedImageUri = "";
            ClipState.lastPushedImageHash = "";
            ClipState.lastPushedImageKey = "";
            ClipState.lastSelfWriteAt = SystemClock.elapsedRealtime();
            try {
                clipboard.setPrimaryClip(ClipData.newPlainText("ForwardClash", text));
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
            if (key.isEmpty() || key.equals(lastImageId) || key.equals(ClipState.lastPushedImageKey)) {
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
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, "Pictures/ForwardClash");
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
        ClipState.lastApplied = "";
        ClipState.lastPushed = "";
        ClipState.lastPushedImageHash = "";
        ClipState.lastPushedImageKey = "";
        ClipState.lastAppliedImageUri = uri.toString();
        ClipState.lastSelfWriteAt = SystemClock.elapsedRealtime();
        main.post(() -> {
            try {
                clipboard.setPrimaryClip(ClipData.newUri(getContentResolver(), "ForwardClash", uri));
            } catch (Exception e) {
                Log.w(TAG, "clipboard image write blocked", e);
            }
        });
        transferred++;
        publish("Picture from the PC saved to Pictures/ForwardClash", true);
    }

    static void clearLastImage() {
        SyncService service = instance;
        if (service != null) {
            service.lastImageId = "";
        }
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
        if (uri != null && ClipState.isImage(this, clip, uri)) {
            try {
                byte[] png = ClipState.encodeImage(this, uri);
                String resp = Api.postImage(cfg, png);
                ClipState.recordPushedImageKey(resp);
                ClipState.lastApplied = "";
                ClipState.lastAppliedImageUri = "";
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
                ClipState.lastSeenTimestamp = ClipState.clipTimestamp(clip);
                ClipState.lastPushed = value;
                ClipState.lastApplied = "";
                publish("Clipboard sent to the PC", true);
            }
        } catch (Exception e) {
            publish("Could not reach the PC", true);
        }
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
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, "Download/ForwardClash");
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
                if (uploadOne(uri, true)) {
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

    private void pushSharedText(String text) {
        try {
            Api.postText(cfg, text);
            ClipState.lastPushed = text;
            ClipState.lastApplied = "";
            publish("Sent to PC clipboard: " + preview(text), true);
        } catch (Exception e) {
            Log.w(TAG, "shared text failed: " + e.getMessage());
            publish("Could not send text to PC", true);
        }
    }

    private void uploadShared(List<Uri> uris) {
        int sent = 0;
        String lastName = "";
        for (Uri uri : uris) {
            try {
                String name = resolveName(uri, getContentResolver().getType(uri));
                lastName = name;
                publish("Sending " + name + "...", true);
                if (uploadOne(uri, false)) {
                    transferred++;
                    sent++;
                }
            } catch (Exception e) {
                Log.w(TAG, "shared upload failed: " + e.getMessage());
            }
        }
        if (sent == uris.size() && sent > 0) {
            publish(sent == 1 ? "Sent " + lastName + " to PC" : "Sent " + sent + " files to PC", true);
        } else if (sent > 0) {
            publish("Sent " + sent + " of " + uris.size() + " files to PC", true);
        } else {
            publish("Could not send file to PC", true);
        }
    }

    private String resolveName(Uri uri, String type) {
        String name = null;
        try (Cursor cursor = getContentResolver().query(uri, new String[]{
                OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                name = cursor.getString(0);
            }
        } catch (Exception ignored) {
        }
        if (name == null || name.trim().isEmpty()) {
            String segment = uri.getLastPathSegment();
            if (segment != null && !segment.trim().isEmpty()) {
                int slash = segment.lastIndexOf('/');
                name = slash >= 0 ? segment.substring(slash + 1) : segment;
            }
        }
        if (name == null || name.trim().isEmpty()) {
            name = "shared-file";
        }
        if (!name.contains(".") && type != null) {
            String ext = MimeTypeMap.getSingleton().getExtensionFromMimeType(type);
            if (ext != null && !ext.isEmpty()) {
                name = name + "." + ext;
            }
        }
        return name;
    }

    private boolean uploadOne(Uri uri, boolean backup) throws Exception {
        ContentResolver resolver = getContentResolver();
        String type = resolver.getType(uri);
        String name = resolveName(uri, type);
        long size = -1;
        try (Cursor cursor = resolver.query(uri, new String[]{OpenableColumns.SIZE}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) {
                size = cursor.getLong(0);
            }
        } catch (Exception ignored) {
        }
        if (size <= 0) {
            try (AssetFileDescriptor afd = resolver.openAssetFileDescriptor(uri, "r")) {
                if (afd != null && afd.getLength() > 0) {
                    size = afd.getLength();
                }
            } catch (Exception ignored) {
            }
        }
        String mime = type == null ? "application/octet-stream" : type;
        if (size > 0) {
            try (InputStream in = resolver.openInputStream(uri)) {
                if (in == null) {
                    return false;
                }
                Api.postFile(cfg, name, in, size, mime, backup);
            }
            return true;
        }
        File temp = File.createTempFile("share-", ".tmp", getCacheDir());
        try {
            try (InputStream in = resolver.openInputStream(uri);
                 OutputStream out = new FileOutputStream(temp)) {
                if (in == null) {
                    return false;
                }
                Api.copy(in, out);
            }
            long tempLen = temp.length();
            if (tempLen <= 0) {
                return false;
            }
            try (InputStream in = new FileInputStream(temp)) {
                Api.postFile(cfg, name, in, tempLen, mime, backup);
            }
            return true;
        } finally {
            //noinspection ResultOfMethodCallIgnored
            temp.delete();
        }
    }

    private boolean hasMediaPermission() {
        if (Build.VERSION.SDK_INT >= 33) {
            return checkSelfPermission(android.Manifest.permission.READ_MEDIA_IMAGES) == PackageManager.PERMISSION_GRANTED
                    || checkSelfPermission(android.Manifest.permission.READ_MEDIA_VIDEO) == PackageManager.PERMISSION_GRANTED;
        }
        return checkSelfPermission(android.Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED;
    }

    // -------------------------------------------------------------- notification

    private void triggerMirror() {
        if (!cfg.configured()) {
            main.post(() -> Toast.makeText(this, "Connect to PC first", Toast.LENGTH_SHORT).show());
            return;
        }
        try {
            Api.postMirror(cfg);
            main.post(() -> Toast.makeText(this, "Mirroring started on PC", Toast.LENGTH_SHORT).show());
        } catch (Exception e) {
            String msg = e.getMessage() == null ? "PC unreachable" : e.getMessage();
            main.post(() -> Toast.makeText(this, "Mirror failed: " + msg, Toast.LENGTH_LONG).show());
        }
    }

    private void resumeClipboardBridge() {
        clearUpiPausedNotice(this);
        if (SelfHeal.enableAccessibility(this)) {
            publish("Clipboard bridge resumed", true);
            main.post(() -> Toast.makeText(this, "Clipboard bridge resumed", Toast.LENGTH_SHORT).show());
            return;
        }
        Intent intent = new Intent(android.provider.Settings.ACTION_ACCESSIBILITY_SETTINGS)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        startActivity(intent);
        main.post(() -> Toast.makeText(this, "Turn on ForwardClash in Accessibility", Toast.LENGTH_LONG).show());
    }

    static void notifyUpiPaused(Context ctx) {
        NotificationManager nm = ctx.getSystemService(NotificationManager.class);
        if (nm == null) {
            return;
        }
        Intent resumeIntent = new Intent(ctx, SyncService.class).setAction(ACTION_RESUME_BRIDGE);
        int flags = PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT;
        PendingIntent resume = Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                ? PendingIntent.getForegroundService(ctx, 13, resumeIntent, flags)
                : PendingIntent.getService(ctx, 13, resumeIntent, flags);
        Icon clipIcon = Icon.createWithResource(ctx, R.drawable.ic_clip_tile);
        Notification notice = new Notification.Builder(ctx, CHANNEL)
                .setSmallIcon(R.drawable.ic_notify)
                .setContentTitle("Clipboard bridge paused for UPI")
                .setContentText("Tap to resume copy-from-phone when finished paying")
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .setContentIntent(resume)
                .addAction(new Notification.Action.Builder(clipIcon, "Resume bridge", resume).build())
                .build();
        nm.notify(UPI_PAUSED_ID, notice);
    }

    static void clearUpiPausedNotice(Context ctx) {
        NotificationManager nm = ctx.getSystemService(NotificationManager.class);
        if (nm != null) {
            nm.cancel(UPI_PAUSED_ID);
        }
    }

    private Notification buildNotification(String text) {
        PendingIntent setup = PendingIntent.getActivity(this, 2,
                new Intent(this, SetupActivity.class), PendingIntent.FLAG_IMMUTABLE);

        PendingIntent mirror = PendingIntent.getService(this, 3,
                new Intent(this, SyncService.class).setAction(ACTION_MIRROR),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent sendFiles = PendingIntent.getActivity(this, 6,
                new Intent(this, PickFilesActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop = PendingIntent.getService(this, 4,
                new Intent(this, SyncService.class).setAction(ACTION_STOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);

        Icon sendIcon = Icon.createWithResource(this, R.drawable.ic_notify);
        Icon mirrorIcon = Icon.createWithResource(this, R.drawable.ic_mirror);
        Icon filesIcon = Icon.createWithResource(this, R.drawable.ic_send_tile);
        return new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_notify)
                .setContentTitle("ForwardClash")
                .setContentText(text)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setShowWhen(false)
                .setContentIntent(setup)
                .addAction(new Notification.Action.Builder(mirrorIcon, "Mirror screen", mirror).build())
                .addAction(new Notification.Action.Builder(filesIcon, "Send files", sendFiles).build())
                .addAction(new Notification.Action.Builder(sendIcon, "Stop", stop).build())
                .build();
    }

    private void publish(String text, boolean force) {
        status = text;
        if (text.equals(lastNotifiedText)) {
            return;
        }
        long now = SystemClock.elapsedRealtime();
        if (!force && now - lastNotifyAt < 15000) {
            return;
        }
        lastNotifiedText = text;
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
        return flat.length() > 40 ? flat.substring(0, 40) + "..." : flat;
    }

    // ---------------------------------------------------------------- watchdog

    /** Arms the reminder alarm that restarts sync if an OEM kills the process. */
    static void scheduleWatchdog(Context context) {
        AlarmManager alarms = context.getSystemService(AlarmManager.class);
        if (alarms == null) {
            return;
        }
        long triggerAt = SystemClock.elapsedRealtime() + WATCHDOG_INTERVAL_MS;
        PendingIntent intent = watchdogIntent(context);
        if (Build.VERSION.SDK_INT >= 31 && !alarms.canScheduleExactAlarms()) {
            alarms.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, triggerAt, intent);
        } else if (Build.VERSION.SDK_INT >= 23) {
            alarms.setExactAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, triggerAt, intent);
        } else {
            alarms.setExact(AlarmManager.ELAPSED_REALTIME_WAKEUP, triggerAt, intent);
        }
    }

    /** One quick watchdog tick, used when a background start was refused. */
    static void scheduleWatchdogSoon(Context context, long delayMs) {
        AlarmManager alarms = context.getSystemService(AlarmManager.class);
        if (alarms == null) {
            return;
        }
        long triggerAt = SystemClock.elapsedRealtime() + Math.max(1000L, delayMs);
        PendingIntent intent = watchdogIntent(context);
        if (Build.VERSION.SDK_INT >= 23) {
            alarms.setExactAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, triggerAt, intent);
        } else {
            alarms.setExact(AlarmManager.ELAPSED_REALTIME_WAKEUP, triggerAt, intent);
        }
    }

    static void cancelWatchdog(Context context) {
        AlarmManager alarms = context.getSystemService(AlarmManager.class);
        if (alarms != null) {
            alarms.cancel(watchdogIntent(context));
        }
    }

    private static PendingIntent watchdogIntent(Context context) {
        Intent intent = new Intent(context, WatchdogReceiver.class)
                .setAction(WatchdogReceiver.ACTION_WATCHDOG);
        return PendingIntent.getBroadcast(context, WATCHDOG_ID, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static void sleep(long millis) {
        try {
            Thread.sleep(millis);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        }
    }
}
