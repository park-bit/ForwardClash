package dev.forwardclash.sync;

import android.app.Activity;
import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.widget.Toast;

import java.util.ArrayList;

/**
 * Receives Android Share / "Send to" intents from Gallery, Files, WhatsApp,
 * Chrome, or any app and forwards files to Downloads/ForwardClash/received or text
 * to the PC clipboard via SyncService.
 */
public class ShareActivity extends Activity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        overridePendingTransition(0, 0);

        Config cfg = new Config(this);
        if (!cfg.configured()) {
            Toast.makeText(this, "Set up ForwardClash first", Toast.LENGTH_LONG).show();
            startActivity(new Intent(this, SetupActivity.class));
            finishQuietly();
            return;
        }

        Intent incoming = getIntent();
        if (incoming == null) {
            finishQuietly();
            return;
        }

        String action = incoming.getAction();
        ArrayList<Uri> uris = collectUris(incoming, action);
        if (!uris.isEmpty()) {
            forwardUris(this, uris);
            finishQuietly();
            return;
        }

        String text = incoming.getStringExtra(Intent.EXTRA_TEXT);
        if (text != null && !text.isEmpty()) {
            Intent service = new Intent(this, SyncService.class)
                    .setAction(SyncService.ACTION_SHARE_TEXT)
                    .putExtra(Intent.EXTRA_TEXT, text);
            startSync(this, service);
            Toast.makeText(this, "Sending text to PC clipboard", Toast.LENGTH_SHORT).show();
        } else {
            Toast.makeText(this, "Nothing to send", Toast.LENGTH_SHORT).show();
        }
        finishQuietly();
    }

    static void forwardUris(Context context, ArrayList<Uri> uris) {
        if (uris == null || uris.isEmpty()) {
            return;
        }
        Intent service = new Intent(context, SyncService.class)
                .setAction(SyncService.ACTION_SHARE_URIS)
                .putParcelableArrayListExtra(SyncService.EXTRA_URIS, uris)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        ClipData clip = ClipData.newRawUri("ForwardClash share", uris.get(0));
        for (int i = 1; i < uris.size(); i++) {
            clip.addItem(new ClipData.Item(uris.get(i)));
        }
        service.setClipData(clip);
        startSync(context, service);
        Toast.makeText(
                context,
                uris.size() == 1 ? "Sending file to PC" : "Sending " + uris.size() + " files to PC",
                Toast.LENGTH_SHORT).show();
    }

    @SuppressWarnings("deprecation")
    private ArrayList<Uri> collectUris(Intent incoming, String action) {
        ArrayList<Uri> out = new ArrayList<>();
        if (Intent.ACTION_SEND.equals(action)) {
            Uri uri = incoming.getParcelableExtra(Intent.EXTRA_STREAM);
            if (uri != null) {
                out.add(uri);
            }
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            ArrayList<Uri> list = incoming.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (list != null) {
                for (Uri uri : list) {
                    if (uri != null) {
                        out.add(uri);
                    }
                }
            }
        }
        if (out.isEmpty() && incoming.getClipData() != null) {
            ClipData clip = incoming.getClipData();
            for (int i = 0; i < clip.getItemCount(); i++) {
                Uri uri = clip.getItemAt(i).getUri();
                if (uri != null) {
                    out.add(uri);
                }
            }
        }
        return out;
    }

    private static void startSync(Context context, Intent service) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            context.startForegroundService(service);
        } else {
            context.startService(service);
        }
    }

    private void finishQuietly() {
        finish();
        overridePendingTransition(0, 0);
    }
}
