package dev.forwardclash.sync;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.Build;

import java.util.Collections;
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;
import java.util.UUID;

/** Small wrapper around SharedPreferences: PC address, token and sync switches. */
final class Config {
    static final int DEFAULT_PORT = 8765;
    private static final String PREFS = "forwardclash";

    private final SharedPreferences prefs;

    Config(Context context) {
        prefs = context.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    String host() {
        return prefs.getString("host", "").trim();
    }

    int port() {
        return prefs.getInt("port", DEFAULT_PORT);
    }

    String token() {
        return prefs.getString("token", "").trim();
    }

    String deviceId() {
        String id = prefs.getString("deviceId", "");
        if (id == null || id.isEmpty()) {
            id = "and-" + UUID.randomUUID().toString().replace("-", "").substring(0, 12);
            prefs.edit().putString("deviceId", id).apply();
        }
        return id;
    }

    static String deviceName() {
        String mfg = Build.MANUFACTURER == null ? "" : Build.MANUFACTURER.trim();
        String model = Build.MODEL == null ? "" : Build.MODEL.trim();
        if (!mfg.isEmpty() && !model.isEmpty()) {
            if (model.toLowerCase(Locale.US).startsWith(mfg.toLowerCase(Locale.US))) {
                return model;
            }
            return mfg + " " + model;
        }
        return model.isEmpty() ? "Android Phone" : model;
    }

    String base() {
        return "http://" + host() + ":" + port();
    }

    boolean syncPaused() {
        return prefs.getBoolean("syncPaused", false);
    }

    void setSyncPaused(boolean paused) {
        prefs.edit().putBoolean("syncPaused", paused).apply();
    }

    boolean configured() {
        return !host().isEmpty() && token().length() == 32;
    }

    boolean clipboard() {
        return prefs.getBoolean("clipboard", true);
    }

    boolean files() {
        return prefs.getBoolean("files", true);
    }

    boolean camera() {
        return prefs.getBoolean("camera", true);
    }

    boolean notifications() {
        return prefs.getBoolean("notifications", true);
    }

    boolean messages() {
        // On by default: the senders still check READ_SMS, so nothing is read
        // until the permission is granted.
        return prefs.getBoolean("messages", true);
    }

    boolean calls() {
        return prefs.getBoolean("calls", true);
    }

    boolean contacts() {
        return prefs.getBoolean("contacts", true);
    }

    boolean storage() {
        return prefs.getBoolean("storage", false);
    }

    boolean mediaCtrl() {
        return prefs.getBoolean("mediaCtrl", true);
    }

    /**
     * Kept active by default so copies anywhere on the phone reach the PC;
     * pauses automatically in UPI apps when auto-pause is enabled.
     */
    boolean a11yKeepAlive() {
        return prefs.getBoolean("a11yKeepAlive", true);
    }

    void setA11yKeepAlive(boolean on) {
        prefs.edit().putBoolean("a11yKeepAlive", on).apply();
    }

    boolean a11yAutoPauseUpi() {
        return prefs.getBoolean("a11yAutoPauseUpi", true);
    }

    void setA11yAutoPauseUpi(boolean on) {
        prefs.edit().putBoolean("a11yAutoPauseUpi", on).apply();
    }

    boolean a11yPausedForUpi() {
        return prefs.getBoolean("a11yPausedForUpi", false);
    }

    void setA11yPausedForUpi(boolean paused) {
        prefs.edit().putBoolean("a11yPausedForUpi", paused).apply();
    }

    boolean consumeA11yDefaultMigration() {
        if (prefs.getBoolean("a11yDefaultV2", false)) {
            return false;
        }
        prefs.edit().putBoolean("a11yDefaultV2", true).apply();
        return true;
    }

    void setFeature(String key, boolean enabled) {
        prefs.edit().putBoolean(key, enabled).apply();
    }

    void save(String host, int port, String token, boolean clipboard, boolean files, boolean camera) {
        prefs.edit()
                .putString("host", host.trim())
                .putInt("port", port)
                .putString("token", token.trim())
                .putBoolean("clipboard", clipboard)
                .putBoolean("files", files)
                .putBoolean("camera", camera)
                .apply();
    }

    void setEndpoint(String host, int port) {
        prefs.edit()
                .putString("host", host.trim())
                .putInt("port", port)
                .apply();
    }

    long mediaBaseline() {
        return prefs.getLong("mediaBaseline", 0);
    }

    void setMediaBaseline(long value) {
        prefs.edit().putLong("mediaBaseline", value).apply();
    }

    Set<String> doneFiles() {
        return new HashSet<>(prefs.getStringSet("doneFiles", Collections.emptySet()));
    }

    void addDoneFile(String id) {
        remember("doneFiles", id);
    }

    Set<String> doneMedia() {
        return new HashSet<>(prefs.getStringSet("doneMedia", Collections.emptySet()));
    }

    void addDoneMedia(String id) {
        remember("doneMedia", id);
    }

    /** Keeps the bookkeeping set bounded so prefs never grow without limit. */
    private void remember(String key, String id) {
        Set<String> set = new HashSet<>(prefs.getStringSet(key, Collections.emptySet()));
        if (set.size() >= 2000) {
            set.clear();
        }
        set.add(id);
        prefs.edit().putStringSet(key, set).apply();
    }
}
