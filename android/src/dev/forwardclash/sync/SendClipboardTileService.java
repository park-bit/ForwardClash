package dev.forwardclash.sync;

import android.content.Intent;
import android.os.Build;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;

/** Quick Settings tile: tap to send the current phone clipboard straight to the PC. */
public class SendClipboardTileService extends TileService {
    @Override
    public void onStartListening() {
        super.onStartListening();
        Tile tile = getQsTile();
        if (tile == null) {
            return;
        }
        Config cfg = new Config(this);
        tile.setState(cfg.configured() ? Tile.STATE_ACTIVE : Tile.STATE_INACTIVE);
        if (Build.VERSION.SDK_INT >= 29) {
            tile.setSubtitle(cfg.configured() ? "Ready" : "Not paired");
        }
        tile.updateTile();
    }

    @Override
    public void onClick() {
        super.onClick();
        Config cfg = new Config(this);
        Class<?> target = cfg.configured() ? ClipCaptureActivity.class : SetupActivity.class;
        Intent intent = new Intent(this, target).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        MirrorTileService.open(this, intent, 12);
    }
}
