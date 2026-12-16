package dev.forwardclash.sync;

import android.Manifest;
import android.app.NotificationManager;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraManager;
import android.media.AudioManager;
import android.net.Uri;
import android.net.wifi.WifiInfo;
import android.net.wifi.WifiManager;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Environment;
import android.provider.CallLog;
import android.provider.ContactsContract;
import android.provider.MediaStore;
import android.provider.Settings;
import android.provider.Telephony;
import android.telecom.TelecomManager;
import android.telephony.SmsManager;
import android.telephony.TelephonyManager;
import android.util.Size;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Handles telemetry, phone toggles, SMS, Calls, Contacts, MediaStore gallery,
 * Phone storage explorer, and app listing on Android.
 */
final class PhoneBridge {
    private static volatile boolean torchOn = false;

    private PhoneBridge() {
    }

    static boolean hasPerm(Context ctx, String perm) {
        return ctx.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED;
    }

    static JSONObject collectTelemetry(Context ctx, Config cfg) {
        JSONObject out = new JSONObject();
        try {
            IntentFilter filter = new IntentFilter(Intent.ACTION_BATTERY_CHANGED);
            Intent bat = ctx.registerReceiver(null, filter);
            if (bat != null) {
                int level = bat.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
                int scale = bat.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
                int pct = (level >= 0 && scale > 0) ? (level * 100) / scale : 0;
                int status = bat.getIntExtra(BatteryManager.EXTRA_STATUS, 0);
                boolean charging = status == BatteryManager.BATTERY_STATUS_CHARGING
                        || status == BatteryManager.BATTERY_STATUS_FULL;
                out.put("battery", pct);
                out.put("charging", charging);
            }

            AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
            if (am != null) {
                int ringer = am.getRingerMode();
                String rName = ringer == AudioManager.RINGER_MODE_SILENT ? "silent"
                        : ringer == AudioManager.RINGER_MODE_VIBRATE ? "vibrate" : "normal";
                out.put("ringer", rName);
                out.put("volume", am.getStreamVolume(AudioManager.STREAM_MUSIC));
                out.put("maxVolume", am.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
            }

            NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm != null) {
                int dnd = nm.getCurrentInterruptionFilter();
                out.put("dnd", dnd != NotificationManager.INTERRUPTION_FILTER_ALL);
                out.put("dndAccess", nm.isNotificationPolicyAccessGranted());
            }
            out.put("writeSettings", Settings.System.canWrite(ctx));

            try {
                int bri = Settings.System.getInt(ctx.getContentResolver(), Settings.System.SCREEN_BRIGHTNESS);
                out.put("brightness", bri);
            } catch (Exception ignored) {
            }

            String wifiLabel = "";
            try {
                WifiManager wm = (WifiManager) ctx.getApplicationContext().getSystemService(Context.WIFI_SERVICE);
                if (wm != null && wm.isWifiEnabled()) {
                    WifiInfo wi = wm.getConnectionInfo();
                    if (wi != null && wi.getRssi() > -120) {
                        wifiLabel = wi.getRssi() + " dBm";
                    }
                }
            } catch (Exception ignored) {
            }
            out.put("wifi", wifiLabel);
            out.put("flashlight", torchOn);
            out.put("androidVer", Build.VERSION.RELEASE);

            boolean assist = ClipAccessibilityService.isEnabled(ctx);
            out.put("powerTier", assist ? "assist" : "standard");

            JSONArray missing = new JSONArray();
            if (!NotifyListenerService.isEnabled(ctx)) missing.put("notifications");
            // Accessibility is deliberately not reported as missing: keeping
            // it off is the correct state for UPI apps like Google Pay/BHIM.
            out.put("accessibility", assist);
            if (!hasPerm(ctx, Manifest.permission.READ_SMS)) missing.put("sms");
            if (!hasPerm(ctx, Manifest.permission.READ_CALL_LOG)) missing.put("calls");
            if (!hasPerm(ctx, Manifest.permission.READ_CONTACTS)) missing.put("contacts");
            out.put("missingPerms", missing);
            JSONObject flags = new JSONObject();
            flags.put("messages", cfg.messages());
            flags.put("calls", cfg.calls());
            flags.put("contacts", cfg.contacts());
            flags.put("storage", cfg.storage());
            flags.put("notifications", cfg.notifications());
            flags.put("clipboard", cfg.clipboard());
            flags.put("files", cfg.files());
            out.put("features", flags);
        } catch (Exception ignored) {
        }
        return out;
    }

    static void applyToggle(Context ctx, JSONObject params) {
        String kind = params.optString("kind", "");
        String val = params.optString("value", "");
        if ("flashlight".equals(kind)) {
            try {
                CameraManager cm = (CameraManager) ctx.getSystemService(Context.CAMERA_SERVICE);
                if (cm != null) {
                    for (String id : cm.getCameraIdList()) {
                        CameraCharacteristics cc = cm.getCameraCharacteristics(id);
                        Boolean hasFlash = cc.get(CameraCharacteristics.FLASH_INFO_AVAILABLE);
                        if (Boolean.TRUE.equals(hasFlash)) {
                            torchOn = "true".equals(val) || (!"false".equals(val) && !torchOn);
                            cm.setTorchMode(id, torchOn);
                            break;
                        }
                    }
                }
            } catch (Exception ignored) {
            }
        } else if ("dnd".equals(kind)) {
            NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm != null && nm.isNotificationPolicyAccessGranted()) {
                int cur = nm.getCurrentInterruptionFilter();
                boolean enable = "true".equals(val) || (!"false".equals(val) && cur == NotificationManager.INTERRUPTION_FILTER_ALL);
                nm.setInterruptionFilter(enable
                        ? NotificationManager.INTERRUPTION_FILTER_PRIORITY
                        : NotificationManager.INTERRUPTION_FILTER_ALL);
            }
        } else if ("ringer".equals(kind)) {
            AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
            if (am != null) {
                try {
                    int mode = "silent".equals(val) ? AudioManager.RINGER_MODE_SILENT
                            : "vibrate".equals(val) ? AudioManager.RINGER_MODE_VIBRATE
                            : AudioManager.RINGER_MODE_NORMAL;
                    am.setRingerMode(mode);
                } catch (Exception ignored) {
                }
            }
        } else if ("volume".equals(kind)) {
            AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
            if (am != null) {
                int target = params.optInt("value", -1);
                if (target >= 0) {
                    int max = am.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
                    am.setStreamVolume(AudioManager.STREAM_MUSIC, Math.min(max, target), 0);
                }
            }
        } else if ("brightness".equals(kind) && Settings.System.canWrite(ctx)) {
            int b = Math.max(10, Math.min(255, params.optInt("value", 128)));
            Settings.System.putInt(ctx.getContentResolver(), Settings.System.SCREEN_BRIGHTNESS, b);
        }
    }

    static JSONArray readContacts(Context ctx, int limit) {
        JSONArray out = new JSONArray();
        if (!hasPerm(ctx, Manifest.permission.READ_CONTACTS)) {
            return out;
        }
        try (Cursor cur = ctx.getContentResolver().query(
                ContactsContract.CommonDataKinds.Phone.CONTENT_URI,
                new String[]{
                        ContactsContract.CommonDataKinds.Phone.DISPLAY_NAME,
                        ContactsContract.CommonDataKinds.Phone.NUMBER
                },
                null,
                null,
                ContactsContract.CommonDataKinds.Phone.DISPLAY_NAME + " ASC")) {
            if (cur == null) {
                return out;
            }
            while (cur.moveToNext() && out.length() < limit) {
                String name = cur.getString(0);
                String num = cur.getString(1);
                if (num != null && !num.trim().isEmpty()) {
                    out.put(new JSONObject()
                            .put("name", name == null ? num : name)
                            .put("number", num.trim()));
                }
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    static JSONObject readCallSnapshot(Context ctx, Config cfg) {
        JSONObject out = new JSONObject();
        try {
            JSONObject active = new JSONObject();
            String state = "idle";
            if (hasPerm(ctx, Manifest.permission.READ_PHONE_STATE)) {
                TelephonyManager tm = (TelephonyManager) ctx.getSystemService(Context.TELEPHONY_SERVICE);
                if (tm != null) {
                    int cs = tm.getCallState();
                    if (cs == TelephonyManager.CALL_STATE_RINGING) {
                        state = "ringing";
                    } else if (cs == TelephonyManager.CALL_STATE_OFFHOOK) {
                        state = "offhook";
                    }
                }
            }
            active.put("state", state);
            out.put("active", active);

            if (cfg.calls() && hasPerm(ctx, Manifest.permission.READ_CALL_LOG)) {
                JSONArray logs = new JSONArray();
                try (Cursor cur = ctx.getContentResolver().query(
                        CallLog.Calls.CONTENT_URI,
                        new String[]{
                                CallLog.Calls.CACHED_NAME,
                                CallLog.Calls.NUMBER,
                                CallLog.Calls.TYPE,
                                CallLog.Calls.DATE,
                                CallLog.Calls.DURATION
                        },
                        null,
                        null,
                        CallLog.Calls.DATE + " DESC")) {
                    if (cur != null) {
                        while (cur.moveToNext() && logs.length() < 40) {
                            int tp = cur.getInt(2);
                            String kind = tp == CallLog.Calls.INCOMING_TYPE ? "incoming"
                                    : tp == CallLog.Calls.OUTGOING_TYPE ? "outgoing" : "missed";
                            logs.put(new JSONObject()
                                    .put("name", cur.getString(0) == null ? "" : cur.getString(0))
                                    .put("number", cur.getString(1) == null ? "" : cur.getString(1))
                                    .put("kind", kind)
                                    .put("ts", cur.getLong(3) / 1000L)
                                    .put("duration", cur.getLong(4)));
                        }
                    }
                }
                out.put("logs", logs);
            }

            if (cfg.contacts() && hasPerm(ctx, Manifest.permission.READ_CONTACTS)) {
                out.put("contacts", readContacts(ctx, 120));
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    @SuppressWarnings("deprecation")
    static void handleCallCommand(Context ctx, String op, JSONObject params) {
        try {
            if ("call.answer".equals(op) && hasPerm(ctx, Manifest.permission.ANSWER_PHONE_CALLS)) {
                TelecomManager tm = (TelecomManager) ctx.getSystemService(Context.TELECOM_SERVICE);
                if (tm != null) {
                    tm.acceptRingingCall();
                }
            } else if (("call.decline".equals(op) || "call.hangup".equals(op))
                    && hasPerm(ctx, Manifest.permission.ANSWER_PHONE_CALLS)) {
                TelecomManager tm = (TelecomManager) ctx.getSystemService(Context.TELECOM_SERVICE);
                if (tm != null) {
                    tm.endCall();
                }
            } else if ("call.dial".equals(op)) {
                String number = params.optString("number", "").trim();
                if (!number.isEmpty()) {
                    boolean canCall = hasPerm(ctx, Manifest.permission.CALL_PHONE);
                    Intent i = new Intent(canCall ? Intent.ACTION_CALL : Intent.ACTION_DIAL,
                            Uri.parse("tel:" + Uri.encode(number)));
                    i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    ctx.startActivity(i);
                }
            } else if ("call.speaker".equals(op)) {
                AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
                if (am != null) {
                    am.setSpeakerphoneOn(!am.isSpeakerphoneOn());
                }
            } else if ("call.mute".equals(op)) {
                AudioManager am = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
                if (am != null) {
                    am.setMicrophoneMute(!am.isMicrophoneMute());
                }
            }
        } catch (Exception ignored) {
        }
    }

    static JSONArray readSmsThreads(Context ctx, List<JSONObject> chatThreads) {
        JSONArray out = new JSONArray();
        Map<String, String> contactNames = new HashMap<>();
        if (hasPerm(ctx, Manifest.permission.READ_CONTACTS)) {
            JSONArray cs = readContacts(ctx, 250);
            for (int i = 0; i < cs.length(); i++) {
                JSONObject c = cs.optJSONObject(i);
                if (c != null) {
                    String digits = c.optString("number", "").replaceAll("[^0-9]", "");
                    if (digits.length() >= 7) {
                        contactNames.put(digits.substring(digits.length() - 7), c.optString("name", ""));
                    }
                }
            }
        }

        if (hasPerm(ctx, Manifest.permission.READ_SMS)) {
            Map<String, JSONObject> latestByThread = new HashMap<>();
            List<String> order = new ArrayList<>();
            try (Cursor cur = ctx.getContentResolver().query(
                    Telephony.Sms.CONTENT_URI,
                    new String[]{
                            Telephony.Sms.THREAD_ID,
                            Telephony.Sms.ADDRESS,
                            Telephony.Sms.BODY,
                            Telephony.Sms.DATE
                    },
                    null,
                    null,
                    Telephony.Sms.DATE + " DESC")) {
                if (cur != null) {
                    while (cur.moveToNext() && order.size() < 40) {
                        String tid = String.valueOf(cur.getLong(0));
                        if (latestByThread.containsKey(tid)) {
                            continue;
                        }
                        String addr = cur.getString(1) == null ? "" : cur.getString(1);
                        String body = cur.getString(2) == null ? "" : cur.getString(2);
                        long ts = cur.getLong(3) / 1000L;
                        String digits = addr.replaceAll("[^0-9]", "");
                        String lookup = digits.length() >= 7 ? digits.substring(digits.length() - 7) : "";
                        String name = contactNames.getOrDefault(lookup, addr);
                        latestByThread.put(tid, new JSONObject()
                                .put("threadId", tid)
                                .put("address", addr)
                                .put("name", name.isEmpty() ? addr : name)
                                .put("snippet", body)
                                .put("app", "SMS")
                                .put("ts", ts));
                        order.add(tid);
                    }
                }
            } catch (Exception ignored) {
            }
            for (String tid : order) {
                out.put(latestByThread.get(tid));
            }
        }

        if (chatThreads != null) {
            for (JSONObject chat : chatThreads) {
                out.put(chat);
            }
        }
        return out;
    }

    static JSONArray readSmsThreadMessages(Context ctx, String threadId) {
        if (threadId != null && threadId.startsWith("chat:")) {
            JSONArray arr = new JSONArray();
            for (JSONObject m : NotifyListenerService.readChatThread(threadId.substring(5))) {
                arr.put(m);
            }
            return arr;
        }
        JSONArray out = new JSONArray();
        if (!hasPerm(ctx, Manifest.permission.READ_SMS) || threadId == null) {
            return out;
        }
        List<JSONObject> rev = new ArrayList<>();
        try (Cursor cur = ctx.getContentResolver().query(
                Telephony.Sms.CONTENT_URI,
                new String[]{Telephony.Sms.BODY, Telephony.Sms.DATE, Telephony.Sms.TYPE},
                Telephony.Sms.THREAD_ID + " = ?",
                new String[]{threadId},
                Telephony.Sms.DATE + " DESC")) {
            if (cur != null) {
                while (cur.moveToNext() && rev.size() < 60) {
                    String body = cur.getString(0) == null ? "" : cur.getString(0);
                    long ts = cur.getLong(1) / 1000L;
                    int tp = cur.getInt(2);
                    rev.add(new JSONObject()
                            .put("text", body)
                            .put("ts", ts)
                            .put("outgoing", tp != Telephony.Sms.MESSAGE_TYPE_INBOX));
                }
            }
        } catch (Exception ignored) {
        }
        for (int i = rev.size() - 1; i >= 0; i--) {
            out.put(rev.get(i));
        }
        return out;
    }

    @SuppressWarnings("deprecation")
    static void sendSms(Context ctx, String address, String text) {
        if (!hasPerm(ctx, Manifest.permission.SEND_SMS) || address == null || text == null) {
            return;
        }
        String num = address.trim();
        String msg = text.trim();
        if (num.isEmpty() || msg.isEmpty()) {
            return;
        }
        try {
            SmsManager sm = SmsManager.getDefault();
            ArrayList<String> parts = sm.divideMessage(msg);
            if (parts.size() > 1) {
                sm.sendMultipartTextMessage(num, null, parts, null, null);
            } else {
                sm.sendTextMessage(num, null, msg, null, null);
            }
        } catch (Exception ignored) {
        }
    }

    static JSONObject listPhotos(Context ctx, String album, int limit) {
        JSONArray items = new JSONArray();
        try {
            String selection = null;
            String[] selArgs = null;
            if (album != null && !"all".equalsIgnoreCase(album) && !album.isEmpty()) {
                selection = MediaStore.Images.Media.BUCKET_DISPLAY_NAME + " = ?";
                selArgs = new String[]{album};
            }
            try (Cursor cur = ctx.getContentResolver().query(
                    MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                    new String[]{
                            MediaStore.Images.Media._ID,
                            MediaStore.Images.Media.DISPLAY_NAME,
                            MediaStore.Images.Media.BUCKET_DISPLAY_NAME,
                            MediaStore.Images.Media.DATE_ADDED,
                            MediaStore.Images.Media.SIZE
                    },
                    selection,
                    selArgs,
                    MediaStore.Images.Media.DATE_ADDED + " DESC")) {
                if (cur != null) {
                    while (cur.moveToNext() && items.length() < limit) {
                        items.put(new JSONObject()
                                .put("id", cur.getString(0))
                                .put("name", cur.getString(1) == null ? "photo.jpg" : cur.getString(1))
                                .put("album", cur.getString(2) == null ? "" : cur.getString(2))
                                .put("ts", cur.getLong(3))
                                .put("size", cur.getLong(4)));
                    }
                }
            }
            return new JSONObject().put("items", items);
        } catch (Exception e) {
            return new JSONObject();
        }
    }

    static byte[] readPhotoThumb(Context ctx, String id) {
        try {
            Uri uri = ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, Long.parseLong(id));
            Bitmap bmp = ctx.getContentResolver().loadThumbnail(uri, new Size(256, 256), null);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            bmp.compress(Bitmap.CompressFormat.JPEG, 82, out);
            bmp.recycle();
            return out.toByteArray();
        } catch (Exception e) {
            return null;
        }
    }

    static byte[] readPhotoFull(Context ctx, String id) {
        try {
            Uri uri = ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, Long.parseLong(id));
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            try (InputStream in = ctx.getContentResolver().openInputStream(uri)) {
                if (in == null) {
                    return null;
                }
                Api.copy(in, out);
            }
            return out.toByteArray();
        } catch (Exception e) {
            return null;
        }
    }

    static boolean deletePhoto(Context ctx, String id) {
        try {
            Uri uri = ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, Long.parseLong(id));
            return ctx.getContentResolver().delete(uri, null, null) > 0;
        } catch (Exception e) {
            return false;
        }
    }

    static JSONObject listStorage(String reqPath) {
        File root = Environment.getExternalStorageDirectory();
        File target = (reqPath == null || reqPath.trim().isEmpty() || "/sdcard".equals(reqPath.trim()))
                ? root
                : new File(reqPath);
        JSONArray entries = new JSONArray();
        try {
            File[] raw = target.listFiles();
            if (raw != null) {
                List<File> sorted = new ArrayList<>(Arrays.asList(raw));
                Collections.sort(sorted, new Comparator<File>() {
                    @Override
                    public int compare(File a, File b) {
                        if (a.isDirectory() != b.isDirectory()) {
                            return a.isDirectory() ? -1 : 1;
                        }
                        return a.getName().compareToIgnoreCase(b.getName());
                    }
                });
                for (File f : sorted) {
                    if (f.getName().startsWith(".")) {
                        continue;
                    }
                    entries.put(new JSONObject()
                            .put("name", f.getName())
                            .put("path", f.getAbsolutePath())
                            .put("isDir", f.isDirectory())
                            .put("size", f.isFile() ? f.length() : 0));
                    if (entries.length() >= 300) {
                        break;
                    }
                }
            }
            return new JSONObject()
                    .put("path", target.getAbsolutePath())
                    .put("entries", entries);
        } catch (Exception e) {
            JSONObject fallback = new JSONObject();
            try {
                fallback.put("entries", entries);
            } catch (Exception ignored) {
            }
            return fallback;
        }
    }

    static byte[] readStorageFile(String path) {
        File f = new File(path);
        if (!f.isFile() || f.length() > 50L * 1024L * 1024L) {
            return null;
        }
        try (FileInputStream in = new FileInputStream(f);
             ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            Api.copy(in, out);
            return out.toByteArray();
        } catch (Exception e) {
            return null;
        }
    }

    static JSONObject storageAction(String op, String path) {
        JSONObject out = new JSONObject();
        try {
            File f = new File(path);
            boolean ok = false;
            if ("mkdir".equals(op)) {
                ok = f.mkdirs();
            } else if ("delete".equals(op)) {
                ok = f.delete();
            }
            out.put("ok", ok);
        } catch (Exception ignored) {
        }
        return out;
    }

    static JSONArray listInstalledApps(Context ctx) {
        JSONArray out = new JSONArray();
        try {
            PackageManager pm = ctx.getPackageManager();
            List<ApplicationInfo> apps = pm.getInstalledApplications(0);
            for (ApplicationInfo info : apps) {
                if ((info.flags & ApplicationInfo.FLAG_SYSTEM) != 0) {
                    continue;
                }
                if (pm.getLaunchIntentForPackage(info.packageName) == null) {
                    continue;
                }
                out.put(new JSONObject()
                        .put("package", info.packageName)
                        .put("label", pm.getApplicationLabel(info).toString()));
            }
        } catch (Exception ignored) {
        }
        return out;
    }
}
