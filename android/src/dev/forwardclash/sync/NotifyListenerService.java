package dev.forwardclash.sync;

import android.app.Notification;
import android.app.PendingIntent;
import android.app.RemoteInput;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.media.MediaMetadata;
import android.media.session.MediaController;
import android.media.session.MediaSessionManager;
import android.media.session.PlaybackState;
import android.os.Bundle;
import android.os.Parcelable;
import android.provider.Settings;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;
import android.text.TextUtils;
import android.view.KeyEvent;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

/**
 * Mirrors active notifications, supports inline RemoteInput replies, action
 * buttons, 2-way dismissal, Unified MessagingStyle chat snapshots, and phone
 * MediaSession playback controls.
 */
public class NotifyListenerService extends NotificationListenerService {
    private static volatile NotifyListenerService instance;

    @Override
    public void onListenerConnected() {
        super.onListenerConnected();
        instance = this;
        // The system binds this listener right after boot, even on phones that
        // block BOOT_COMPLETED, so it is the most reliable place to heal state.
        if (!SyncService.running) {
            SelfHeal.ensureEverything(this);
        } else {
            SelfHeal.enforcePreference(this);
        }
    }

    @Override
    public void onListenerDisconnected() {
        instance = null;
        super.onListenerDisconnected();
    }

    @Override
    public void onNotificationPosted(StatusBarNotification sbn) {
        SelfHeal.maybeHeal(this);
        SyncService.triggerImmediateSync();
    }

    @Override
    public void onNotificationRemoved(StatusBarNotification sbn) {
        SyncService.triggerImmediateSync();
    }

    static boolean isEnabled(Context ctx) {
        String flat = Settings.Secure.getString(
                ctx.getContentResolver(), "enabled_notification_listeners");
        if (flat == null) {
            return false;
        }
        String target = new ComponentName(ctx, NotifyListenerService.class).flattenToString();
        return flat.contains(target);
    }

    static JSONArray snapshot(Context ctx, List<JSONObject> chatThreadsOut) {
        JSONArray out = new JSONArray();
        NotifyListenerService svc = instance;
        if (svc == null) {
            return out;
        }
        StatusBarNotification[] active;
        try {
            active = svc.getActiveNotifications();
        } catch (Exception e) {
            return out;
        }
        if (active == null) {
            return out;
        }
        PackageManager pm = ctx.getPackageManager();
        for (StatusBarNotification sbn : active) {
            if (sbn == null) {
                continue;
            }
            if (ctx.getPackageName().equals(sbn.getPackageName())) {
                continue;
            }
            Notification n = sbn.getNotification();
            if (n == null) {
                continue;
            }
            Bundle extras = n.extras;
            if (extras == null) {
                extras = new Bundle();
            }
            String appName = sbn.getPackageName();
            try {
                CharSequence lbl = pm.getApplicationLabel(pm.getApplicationInfo(appName, 0));
                if (!TextUtils.isEmpty(lbl)) {
                    appName = lbl.toString();
                }
            } catch (Exception ignored) {
            }

            String title = charSeq(extras.getCharSequence(Notification.EXTRA_TITLE));
            String text = charSeq(extras.getCharSequence(Notification.EXTRA_TEXT));
            if (text.isEmpty()) {
                text = charSeq(extras.getCharSequence(Notification.EXTRA_BIG_TEXT));
            }
            if (title.isEmpty() && text.isEmpty()) {
                continue;
            }

            boolean canReply = false;
            JSONArray actTitles = new JSONArray();
            if (n.actions != null) {
                for (Notification.Action act : n.actions) {
                    if (act == null) {
                        continue;
                    }
                    actTitles.put(act.title == null ? "Action" : act.title.toString());
                    if (act.getRemoteInputs() != null && act.getRemoteInputs().length > 0) {
                        canReply = true;
                    }
                }
            }

            int prog = extras.getInt(Notification.EXTRA_PROGRESS, 0);
            int progMax = extras.getInt(Notification.EXTRA_PROGRESS_MAX, 0);

            try {
                JSONObject row = new JSONObject()
                        .put("key", sbn.getKey())
                        .put("pkg", sbn.getPackageName())
                        .put("app", appName)
                        .put("title", title)
                        .put("text", text)
                        .put("ts", sbn.getPostTime() / 1000L)
                        .put("ongoing", sbn.isOngoing())
                        .put("progress", prog)
                        .put("progressMax", progMax)
                        .put("canReply", canReply)
                        .put("actions", actTitles);
                out.put(row);

                if (canReply && chatThreadsOut != null && !"com.google.android.apps.messaging".equals(sbn.getPackageName())) {
                    chatThreadsOut.add(new JSONObject()
                            .put("threadId", "chat:" + sbn.getKey())
                            .put("notifKey", sbn.getKey())
                            .put("name", title.isEmpty() ? appName : title)
                            .put("address", "")
                            .put("snippet", text)
                            .put("app", appName)
                            .put("ts", sbn.getPostTime() / 1000L));
                }
            } catch (Exception ignored) {
            }
        }
        return out;
    }

    static List<JSONObject> readChatThread(String key) {
        List<JSONObject> out = new ArrayList<>();
        NotifyListenerService svc = instance;
        if (svc == null || key == null) {
            return out;
        }
        try {
            StatusBarNotification[] list = svc.getActiveNotifications(new String[]{key});
            if (list == null || list.length == 0) {
                return out;
            }
            Notification n = list[0].getNotification();
            if (n == null || n.extras == null) {
                return out;
            }
            Parcelable[] raw = n.extras.getParcelableArray(Notification.EXTRA_MESSAGES);
            if (raw != null && raw.length > 0) {
                for (Parcelable p : raw) {
                    if (p instanceof Bundle) {
                        Bundle b = (Bundle) p;
                        String sender = charSeq(b.getCharSequence("sender"));
                        String body = charSeq(b.getCharSequence("text"));
                        long ts = b.getLong("time", System.currentTimeMillis()) / 1000L;
                        out.add(new JSONObject()
                                .put("text", (sender.isEmpty() ? "" : sender + ": ") + body)
                                .put("ts", ts)
                                .put("outgoing", false));
                    }
                }
            } else {
                String text = charSeq(n.extras.getCharSequence(Notification.EXTRA_TEXT));
                if (!text.isEmpty()) {
                    out.add(new JSONObject()
                            .put("text", text)
                            .put("ts", list[0].getPostTime() / 1000L)
                            .put("outgoing", false));
                }
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    static void dismiss(String key) {
        NotifyListenerService svc = instance;
        if (svc == null || key == null || key.isEmpty()) {
            return;
        }
        try {
            svc.cancelNotification(key);
        } catch (Exception ignored) {
        }
    }

    static void clearAllNotifs() {
        NotifyListenerService svc = instance;
        if (svc == null) {
            return;
        }
        try {
            svc.cancelAllNotifications();
        } catch (Exception ignored) {
        }
    }

    static boolean triggerAction(Context ctx, String key, int idx) {
        StatusBarNotification sbn = findByKey(key);
        if (sbn == null || sbn.getNotification() == null || sbn.getNotification().actions == null) {
            return false;
        }
        Notification.Action[] acts = sbn.getNotification().actions;
        if (idx < 0 || idx >= acts.length || acts[idx] == null || acts[idx].actionIntent == null) {
            return false;
        }
        try {
            acts[idx].actionIntent.send();
            return true;
        } catch (PendingIntent.CanceledException e) {
            return false;
        }
    }

    static boolean sendInlineReply(Context ctx, String key, String replyText) {
        if (replyText == null || replyText.trim().isEmpty()) {
            return false;
        }
        StatusBarNotification sbn = findByKey(key);
        if (sbn == null || sbn.getNotification() == null || sbn.getNotification().actions == null) {
            return false;
        }
        for (Notification.Action act : sbn.getNotification().actions) {
            if (act == null || act.getRemoteInputs() == null || act.getRemoteInputs().length == 0) {
                continue;
            }
            RemoteInput[] inputs = act.getRemoteInputs();
            Intent intent = new Intent();
            Bundle bundle = new Bundle();
            bundle.putCharSequence(inputs[0].getResultKey(), replyText);
            RemoteInput.addResultsToIntent(inputs, intent, bundle);
            try {
                act.actionIntent.send(ctx, 0, intent);
                return true;
            } catch (Exception ignored) {
            }
        }
        return false;
    }

    static JSONObject readMediaState(Context ctx) {
        JSONObject out = new JSONObject();
        try {
            if (!isEnabled(ctx)) {
                return out;
            }
            MediaSessionManager mgr = (MediaSessionManager) ctx.getSystemService(Context.MEDIA_SESSION_SERVICE);
            if (mgr == null) {
                return out;
            }
            List<MediaController> list = mgr.getActiveSessions(new ComponentName(ctx, NotifyListenerService.class));
            if (list == null || list.isEmpty()) {
                return out;
            }
            MediaController best = list.get(0);
            for (MediaController mc : list) {
                PlaybackState st = mc.getPlaybackState();
                if (st != null && st.getState() == PlaybackState.STATE_PLAYING) {
                    best = mc;
                    break;
                }
            }
            MediaMetadata meta = best.getMetadata();
            PlaybackState st = best.getPlaybackState();
            String title = meta != null ? charSeq(meta.getString(MediaMetadata.METADATA_KEY_TITLE)) : "";
            String artist = meta != null ? charSeq(meta.getString(MediaMetadata.METADATA_KEY_ARTIST)) : "";
            boolean playing = st != null && st.getState() == PlaybackState.STATE_PLAYING;
            out.put("title", title.isEmpty() ? "Active audio" : title);
            out.put("artist", artist);
            out.put("package", best.getPackageName());
            out.put("playing", playing);
        } catch (Exception ignored) {
        }
        return out;
    }

    static void sendMediaCommand(Context ctx, String action) {
        try {
            if (isEnabled(ctx)) {
                MediaSessionManager mgr = (MediaSessionManager) ctx.getSystemService(Context.MEDIA_SESSION_SERVICE);
                if (mgr != null) {
                    List<MediaController> list = mgr.getActiveSessions(
                            new ComponentName(ctx, NotifyListenerService.class));
                    if (list != null && !list.isEmpty()) {
                        MediaController mc = list.get(0);
                        MediaController.TransportControls tc = mc.getTransportControls();
                        if ("next".equals(action)) {
                            tc.skipToNext();
                            return;
                        } else if ("prev".equals(action)) {
                            tc.skipToPrevious();
                            return;
                        } else if ("stop".equals(action)) {
                            tc.stop();
                            return;
                        } else {
                            PlaybackState st = mc.getPlaybackState();
                            if (st != null && st.getState() == PlaybackState.STATE_PLAYING) {
                                tc.pause();
                            } else {
                                tc.play();
                            }
                            return;
                        }
                    }
                }
            }
            android.media.AudioManager am = (android.media.AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
            if (am != null) {
                int keyCode = "next".equals(action) ? KeyEvent.KEYCODE_MEDIA_NEXT
                        : "prev".equals(action) ? KeyEvent.KEYCODE_MEDIA_PREVIOUS
                        : KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE;
                am.dispatchMediaKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, keyCode));
                am.dispatchMediaKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, keyCode));
            }
        } catch (Exception ignored) {
        }
    }

    private static StatusBarNotification findByKey(String key) {
        NotifyListenerService svc = instance;
        if (svc == null || key == null) {
            return null;
        }
        try {
            StatusBarNotification[] list = svc.getActiveNotifications(new String[]{key});
            return (list != null && list.length > 0) ? list[0] : null;
        } catch (Exception e) {
            return null;
        }
    }

    private static String charSeq(CharSequence cs) {
        return cs == null ? "" : cs.toString().trim();
    }
}
