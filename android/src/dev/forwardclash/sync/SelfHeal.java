package dev.forwardclash.sync;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;

/**
 * Keeps the bridge armed without asking the user to flip toggles again.
 *
 * Some ROMs (vivo in particular) switch background services off on their own:
 * the accessibility entry disappears from settings, and the sync service is
 * stopped. If the app was granted WRITE_SECURE_SETTINGS once over adb, it can
 * put its own accessibility entry back, so the switch only has to be turned on
 * one time.
 */
final class SelfHeal {
    private static final String TAG = "ForwardClashHeal";

    private SelfHeal() {
    }

    static boolean canWriteSecureSettings(Context ctx) {
        return ctx.checkSelfPermission(android.Manifest.permission.WRITE_SECURE_SETTINGS)
                == PackageManager.PERMISSION_GRANTED;
    }

    /** Checks the system setting that controls the accessibility bridge. */
    static boolean accessibilityArmed(Context ctx) {
        // vivo resets accessibility_enabled to 0 on boot while leaving our
        // component in the list, so both parts have to be checked.
        int enabled = Settings.Secure.getInt(
                ctx.getContentResolver(), "accessibility_enabled", 0);
        if (enabled == 0) {
            return false;
        }
        String flat = Settings.Secure.getString(
                ctx.getContentResolver(), "enabled_accessibility_services");
        if (flat == null || flat.isEmpty()) {
            return false;
        }
        String ours = new ComponentName(ctx, ClipAccessibilityService.class).flattenToString();
        return flat.contains(ours);
    }

    /**
     * Re-arms the bridge after the ROM switched the master flag off. Never
     * adds the component again: if the user turned ForwardClash off in
     * Android Settings, that decision sticks, and so does the UPI unblock.
     * Returns true when the setting changed.
     */
    static boolean restoreAccessibility(Context ctx) {
        Config cfg = new Config(ctx);
        if (!cfg.a11yKeepAlive() || cfg.a11yPausedForUpi()) {
            return false;
        }
        if (accessibilityArmed(ctx)) {
            return false;
        }
        if (!canWriteSecureSettings(ctx)) {
            Log.w(TAG, "accessibility bridge missing; grant WRITE_SECURE_SETTINGS over adb to self-heal");
            return false;
        }
        try {
            ComponentName ours = new ComponentName(ctx, ClipAccessibilityService.class);
            String oursFlat = ours.flattenToString();
            String enabled = Settings.Secure.getString(
                    ctx.getContentResolver(), "enabled_accessibility_services");
            if (enabled == null || !enabled.contains(oursFlat)) {
                // The user switched it off in Settings. Respect that.
                return false;
            }
            Settings.Secure.putInt(ctx.getContentResolver(), "accessibility_enabled", 1);
            Log.w(TAG, "re-armed the accessibility bridge after the ROM cleared the flag");
            return true;
        } catch (Exception e) {
            Log.w(TAG, "could not restore the accessibility bridge: " + e);
            return false;
        }
    }

    /**
     * Enables our own accessibility service in place without dropping any other
     * enabled services. Used on opt-in and one-tap resume after UPI payments.
     */
    static boolean enableAccessibility(Context ctx) {
        Config cfg = new Config(ctx);
        cfg.setA11yKeepAlive(true);
        cfg.setA11yPausedForUpi(false);
        if (!canWriteSecureSettings(ctx)) {
            return false;
        }
        try {
            ComponentName ours = new ComponentName(ctx, ClipAccessibilityService.class);
            String oursFlat = ours.flattenToString();
            String flat = Settings.Secure.getString(
                    ctx.getContentResolver(), "enabled_accessibility_services");
            String next;
            if (flat == null || flat.isEmpty()) {
                next = oursFlat;
            } else if (flat.contains(oursFlat)) {
                next = flat;
            } else {
                next = flat + ":" + oursFlat;
            }
            Settings.Secure.putString(
                    ctx.getContentResolver(), "enabled_accessibility_services", next);
            Settings.Secure.putInt(ctx.getContentResolver(), "accessibility_enabled", 1);
            Log.w(TAG, "accessibility bridge enabled");
            return true;
        } catch (Exception e) {
            Log.w(TAG, "could not enable accessibility bridge: " + e);
            return false;
        }
    }

    /**
     * Turns our accessibility bridge off again (used when the user opts out,
     * e.g. to make UPI apps work). Only our own component is removed.
     */
    static void disableAccessibility(Context ctx) {
        if (!canWriteSecureSettings(ctx)) {
            return;
        }
        try {
            ComponentName ours = new ComponentName(ctx, ClipAccessibilityService.class);
            String oursFlat = ours.flattenToString();
            String flat = Settings.Secure.getString(
                    ctx.getContentResolver(), "enabled_accessibility_services");
            if (flat == null || !flat.contains(oursFlat)) {
                return;
            }
            StringBuilder next = new StringBuilder();
            for (String part : flat.split(":")) {
                if (part.isEmpty() || part.equals(oursFlat)) {
                    continue;
                }
                if (next.length() > 0) {
                    next.append(':');
                }
                next.append(part);
            }
            Settings.Secure.putString(
                    ctx.getContentResolver(), "enabled_accessibility_services", next.toString());
            if (next.length() == 0) {
                Settings.Secure.putInt(ctx.getContentResolver(), "accessibility_enabled", 0);
            }
            Log.w(TAG, "accessibility bridge switched off so UPI apps can run");
        } catch (Exception e) {
            Log.w(TAG, "could not switch the bridge off: " + e);
        }
    }

    /**
     * Makes sure sync is scheduled and running. Safe to call from any entry
     * point; it does nothing when the user paused sync or never set it up.
     */
    static void ensureSync(Context ctx) {
        Config cfg = new Config(ctx);
        if (!cfg.configured() || cfg.syncPaused()) {
            return;
        }
        // The alarm alone does not survive a reboot, and some ROMs drop the
        // BOOT_COMPLETED broadcast. A persisted job is re-armed by the system
        // itself, so sync comes back without the user opening the app.
        KeepAliveJobService.schedule(ctx);
        SyncService.scheduleWatchdog(ctx);
        if (SyncService.running) {
            return;
        }
        try {
            Intent starter = new Intent(ctx, SyncService.class).setAction(SyncService.ACTION_START);
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                ctx.startForegroundService(starter);
            } else {
                ctx.startService(starter);
            }
        } catch (Exception e) {
            // Android blocks background foreground-service starts. An alarm tick
            // is an allowed window, so retry through the watchdog in a moment.
            Log.w(TAG, "direct start refused (" + e.getClass().getSimpleName() + "), asking the watchdog");
            SyncService.scheduleWatchdogSoon(ctx, 5000L);
        }
    }

    /** Full pass: accessibility bridge plus sync service. */
    static void ensureEverything(Context ctx) {
        enforcePreference(ctx);
        ensureSync(ctx);
    }

    /**
     * The user's opt-out wins over anything that re-arms the bridge: some ROMs
     * re-bind accessibility services on an app update, which silently brings
     * back the UPI block. Enabling is never automatic, so turning the bridge
     * off in Android Settings also stays respected.
     */
    static void enforcePreference(Context ctx) {
        Config cfg = new Config(ctx);
        if (cfg.consumeA11yDefaultMigration()) {
            enableAccessibility(ctx);
            return;
        }
        if (cfg.a11yKeepAlive() && !cfg.a11yPausedForUpi()) {
            restoreAccessibility(ctx);
        } else {
            disableAccessibility(ctx);
        }
    }

    private static long lastCheckMs;

    /**
     * Cheap guard for hot paths: at most one settings check per minute, used
     * to switch the bridge back off if something re-armed it.
     */
    static void maybeHeal(Context ctx) {
        long now = android.os.SystemClock.elapsedRealtime();
        if (now - lastCheckMs < 60_000L) {
            return;
        }
        lastCheckMs = now;
        enforcePreference(ctx);
    }
}
