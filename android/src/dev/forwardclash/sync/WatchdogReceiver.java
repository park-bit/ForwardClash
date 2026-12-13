package dev.forwardclash.sync;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Build;

/**
 * Safety net for phones that kill background apps aggressively. The sync service
 * is already sticky, but some OEMs stop the whole process and never bring it
 * back. A repeating alarm wakes this receiver, which puts the service back
 * without the user touching the app.
 */
public class WatchdogReceiver extends BroadcastReceiver {
    static final String ACTION_WATCHDOG = "dev.forwardclash.sync.WATCHDOG";

    @Override
    public void onReceive(Context context, Intent intent) {
        Config cfg = new Config(context);
        if (!cfg.configured() || cfg.syncPaused()) {
            SyncService.cancelWatchdog(context);
            return;
        }
        SyncService.scheduleWatchdog(context);
        KeepAliveJobService.schedule(context);
        SelfHeal.enforcePreference(context);
        try {
            Intent service = new Intent(context, SyncService.class);
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(service);
            } else {
                context.startService(service);
            }
        } catch (Exception ignored) {
            // Android may refuse a background foreground-service start; the next
            // alarm tick tries again, and the sticky service still restarts.
        }
    }
}
