package dev.forwardclash.sync;

import android.content.Intent;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;

/** Quick Settings tile in Android's notification tray to pick and send files to the PC. */
public class SendFilesTileService extends TileService {
    @Override
    public void onStartListening() {
        super.onStartListening();
        Tile tile = getQsTile();
        if (tile == null) {
            return;
        }
        Config cfg = new Config(this);
        tile.setState(cfg.configured() ? Tile.STATE_INACTIVE : Tile.STATE_UNAVAILABLE);
        tile.setSubtitle(cfg.configured() ? "Send to PC" : "Setup needed");
        tile.updateTile();
    }

    @Override
    public void onClick() {
        super.onClick();
        Config cfg = new Config(this);
        Class<?> target = cfg.configured() ? PickFilesActivity.class : SetupActivity.class;
        Intent intent = new Intent(this, target).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        MirrorTileService.open(this, intent, 11);
    }
}
