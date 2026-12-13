package dev.forwardclash.sync;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.UserManager;

/** Brings the sync service back after a reboot or an app update. */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        // Re-arm the persisted job first: it is the only part that still works
        // when the ROM filters this broadcast, and it needs no stored settings.
        KeepAliveJobService.schedule(context);

        UserManager um = context.getSystemService(UserManager.class);
        if (um != null && !um.isUserUnlocked()) {
            // Credential-encrypted prefs are not readable before the first
            // unlock; the persisted job does the rest a moment later.
            return;
        }

        Config cfg = new Config(context);
        if (!cfg.configured() || cfg.syncPaused()) {
            return;
        }
        SelfHeal.ensureEverything(context);
    }
}
