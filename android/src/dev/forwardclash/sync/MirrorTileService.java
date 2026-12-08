package dev.forwardclash.sync;

import android.app.PendingIntent;
import android.content.Intent;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;
import android.widget.Toast;

/** Quick Settings tile in Android's notification tray to start PC screen mirroring. */
public class MirrorTileService extends TileService {
    @Override
    public void onStartListening() {
        super.onStartListening();
        Tile tile = getQsTile();
        if (tile == null) {
            return;
        }
        Config cfg = new Config(this);
        tile.setState(cfg.configured() ? Tile.STATE_INACTIVE : Tile.STATE_UNAVAILABLE);
        tile.setSubtitle(cfg.configured() ? "Mirror to PC" : "Setup needed");
        tile.updateTile();
    }

    @Override
    public void onClick() {
        super.onClick();
        Config cfg = new Config(this);
        if (!cfg.configured()) {
            Intent intent = new Intent(this, SetupActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            open(this, intent, 10);
            return;
        }
        Tile tile = getQsTile();
        if (tile != null) {
            tile.setState(Tile.STATE_ACTIVE);
            tile.setSubtitle("Starting...");
            tile.updateTile();
        }
        Handler main = new Handler(Looper.getMainLooper());
        new Thread(() -> {
            try {
                Api.postMirror(cfg);
                main.post(() -> {
                    Toast.makeText(this, "Mirroring started on PC", Toast.LENGTH_SHORT).show();
                    resetTile("Mirrored to PC");
                });
            } catch (Exception e) {
                String msg = e.getMessage() == null ? "PC unreachable" : e.getMessage();
                main.post(() -> {
                    Toast.makeText(this, "Mirror failed: " + msg, Toast.LENGTH_LONG).show();
                    resetTile("Mirror to PC");
                });
            }
        }, "forwardclash-tile-mirror").start();
    }

    private void resetTile(String subtitle) {
        Tile tile = getQsTile();
        if (tile != null) {
            tile.setState(Tile.STATE_INACTIVE);
            tile.setSubtitle(subtitle);
            tile.updateTile();
        }
    }

    @SuppressWarnings("deprecation")
    static void open(TileService svc, Intent intent, int requestCode) {
        if (Build.VERSION.SDK_INT >= 34) {
            PendingIntent pending = PendingIntent.getActivity(
                    svc, requestCode, intent, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
            svc.startActivityAndCollapse(pending);
        } else {
            svc.startActivityAndCollapse(intent);
        }
    }
}
