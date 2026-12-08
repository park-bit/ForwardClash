package dev.forwardclash.sync;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.provider.Settings;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

/** One-time setup screen. After saving, sync runs entirely in the background. */
public class SetupActivity extends Activity {
    private Config cfg;
    private EditText hostField;
    private EditText portField;
    private EditText tokenField;
    private EditText testField;
    private CheckBox clipToggle;
    private CheckBox fileToggle;
    private CheckBox mediaToggle;
    private TextView statusView;
    private TextView clipboardView;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        cfg = new Config(this);
        setContentView(buildUi());
        fillFromConfig();
        applyIntent(getIntent());
        requestNeededPermissions();
    }

    @Override
    protected void onResume() {
        super.onResume();
        refreshStatus();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            refreshStatus();
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        applyIntent(intent);
    }

    // ----------------------------------------------------------------------- UI

    private View buildUi() {
        ScrollView scroll = new ScrollView(this);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int pad = dp(22);
        root.setPadding(pad, pad, pad, pad);
        scroll.addView(root);

        TextView title = new TextView(this);
        title.setText("ForwardClash");
        title.setTextSize(26);
        title.setTypeface(title.getTypeface(), android.graphics.Typeface.BOLD);
        root.addView(title);

        TextView intro = new TextView(this);
        intro.setText("Runs in the background: phone â†” PC clipboard, files from the PC, "
                + "and new camera photos/videos. Set it up once; nothing else to open.");
        intro.setTextSize(15);
        intro.setPadding(0, dp(8), 0, dp(18));
        root.addView(intro);

        hostField = field(root, "PC address", "192.168.1.11", InputType.TYPE_CLASS_TEXT);
        portField = field(root, "Port", "8765", InputType.TYPE_CLASS_NUMBER);
        tokenField = field(root, "Pairing token (32 hex)", "from the PC console", InputType.TYPE_CLASS_TEXT);

        clipToggle = check(root, "Clipboard both ways");
        fileToggle = check(root, "Save new PC files to Download/ForwardClash");
        mediaToggle = check(root, "Upload new camera photos/videos to the PC");

        Button save = new Button(this);
        save.setText("Save and start");
        save.setOnClickListener(v -> save(true));
        root.addView(save, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        Button refresh = new Button(this);
        refresh.setText("Refresh status");
        refresh.setOnClickListener(v -> {
            refreshStatus();
            Toast.makeText(this, "Status refreshed", Toast.LENGTH_SHORT).show();
        });
        root.addView(refresh);

        Button accessibility = new Button(this);
        accessibility.setText("Enable clipboard bridge");
        accessibility.setOnClickListener(v -> openAccessibilitySettings());
        root.addView(accessibility);

        Button battery = new Button(this);
        battery.setText("Allow background (battery)");
        battery.setOnClickListener(v -> requestBatteryExemption());
        root.addView(battery);

        statusView = new TextView(this);
        statusView.setTextSize(14);
        statusView.setPadding(0, dp(18), 0, dp(10));
        root.addView(statusView);

        TextView testLabel = new TextView(this);
        testLabel.setText("Test");
        testLabel.setTextSize(17);
        testLabel.setTypeface(testLabel.getTypeface(), android.graphics.Typeface.BOLD);
        root.addView(testLabel);

        testField = field(root, "Test text", "hello from the phone", InputType.TYPE_CLASS_TEXT);
        testField.setText("hello from the phone");
        Button setTest = new Button(this);
        setTest.setText("Copy test text on the phone");
        setTest.setOnClickListener(v -> {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            String text = testField.getText().toString();
            try {
                cm.setPrimaryClip(ClipData.newPlainText("ForwardClash test", text));
                android.util.Log.w("ForwardClashSetup", "test clip set: " + text.length() + " chars");
            } catch (Exception e) {
                android.util.Log.e("ForwardClashSetup", "test clip failed", e);
            }
            Toast.makeText(this, "Copied â€” the bridge should send it", Toast.LENGTH_SHORT).show();
            refreshStatus();
        });
        root.addView(setTest);

        clipboardView = new TextView(this);
        clipboardView.setTextSize(14);
        clipboardView.setPadding(0, dp(14), 0, 0);
        clipboardView.setTextIsSelectable(true);
        root.addView(clipboardView);

        return scroll;
    }

    private EditText field(LinearLayout root, String label, String hint, int inputType) {
        TextView caption = new TextView(this);
        caption.setText(label);
        caption.setTextSize(13);
        caption.setPadding(0, dp(10), 0, dp(2));
        root.addView(caption);

        EditText input = new EditText(this);
        input.setHint(hint);
        input.setSingleLine(true);
        input.setInputType(inputType);
        root.addView(input);
        return input;
    }

    private CheckBox check(LinearLayout root, String label) {
        CheckBox box = new CheckBox(this);
        box.setText(label);
        box.setChecked(true);
        root.addView(box);
        return box;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    // -------------------------------------------------------------------- state

    private void fillFromConfig() {
        hostField.setText(cfg.host());
        portField.setText(String.valueOf(cfg.port()));
        tokenField.setText(cfg.token());
        clipToggle.setChecked(cfg.clipboard());
        fileToggle.setChecked(cfg.files());
        mediaToggle.setChecked(cfg.camera());
    }

    private void refreshStatus() {
        boolean bridge = isBridgeEnabled();
        PowerManager pm = getSystemService(PowerManager.class);
        boolean battery = pm != null && pm.isIgnoringBatteryOptimizations(getPackageName());
        String text = "Service: " + (SyncService.running ? "running" : "stopped")
                + "\nClipboard bridge: " + (bridge ? "on" : "OFF â€” tap the button above")
                + "\nBattery: " + (battery ? "unrestricted" : "may be limited â€” tap the button above")
                + "\n\n" + SyncService.status;
        statusView.setText(text);

        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        ClipData clip = cm.getPrimaryClip();
        CharSequence value = clip != null && clip.getItemCount() > 0
                ? clip.getItemAt(0).coerceToText(this) : "";
        String preview = value == null ? "" : value.toString().replace('\n', ' ');
        if (preview.length() > 300) {
            preview = preview.substring(0, 300) + "â€¦";
        }
        clipboardView.setText("Phone clipboard right now:\n" + preview);
        android.util.Log.w("ForwardClashSetup", "status readback: " + preview.length() + " chars, service=" + SyncService.running);
    }

    private boolean isBridgeEnabled() {
        String enabled = Settings.Secure.getString(getContentResolver(),
                Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES);
        return enabled != null && enabled.contains(getPackageName());
    }

    private void applyIntent(Intent intent) {
        if (intent == null) {
            return;
        }
        String pc = intent.getStringExtra("pc");
        String token = intent.getStringExtra("token");
        if (pc != null && !pc.trim().isEmpty()) {
            String value = pc.trim();
            if (value.startsWith("http://")) {
                value = value.substring(7);
            } else if (value.startsWith("https://")) {
                value = value.substring(8);
            }
            int slash = value.indexOf('/');
            if (slash >= 0) {
                value = value.substring(0, slash);
            }
            String host = value;
            int port = Config.DEFAULT_PORT;
            int colon = value.lastIndexOf(':');
            if (colon > 0) {
                host = value.substring(0, colon);
                try {
                    port = Integer.parseInt(value.substring(colon + 1));
                } catch (NumberFormatException ignored) {
                }
            }
            hostField.setText(host);
            portField.setText(String.valueOf(port));
        }
        if (token != null) {
            tokenField.setText(token.trim());
        }
        if (pc != null && token != null) {
            save(true);
        }
    }

    private void save(boolean start) {
        String host = hostField.getText().toString().trim();
        String token = tokenField.getText().toString().trim();
        int port = Config.DEFAULT_PORT;
        try {
            port = Integer.parseInt(portField.getText().toString().trim());
        } catch (NumberFormatException ignored) {
        }
        if (host.isEmpty() || port <= 0 || port > 65535) {
            Toast.makeText(this, "Enter the PC address and a valid port", Toast.LENGTH_LONG).show();
            return;
        }
        if (token.length() != 32) {
            Toast.makeText(this, "The pairing token is 32 hex characters", Toast.LENGTH_LONG).show();
            return;
        }
        cfg.save(host, port, token, clipToggle.isChecked(), fileToggle.isChecked(), mediaToggle.isChecked());
        if (start) {
            startSync();
        }
        refreshStatus();
        Toast.makeText(this, start ? "Saved â€” syncing in the background" : "Saved", Toast.LENGTH_SHORT).show();
    }

    private void startSync() {
        Intent service = new Intent(this, SyncService.class);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(service);
        } else {
            startService(service);
        }
    }

    // --------------------------------------------------------------- settings

    private void openAccessibilitySettings() {
        Toast.makeText(this, "Find ForwardClash in the list and turn it on", Toast.LENGTH_LONG).show();
        try {
            startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS));
        } catch (Exception ignored) {
            startActivity(new Intent(Settings.ACTION_SETTINGS));
        }
    }

    private void requestBatteryExemption() {
        try {
            Intent intent = new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                    Uri.parse("package:" + getPackageName()));
            startActivity(intent);
        } catch (Exception e) {
            try {
                startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS));
            } catch (Exception ignored) {
            }
        }
    }

    private void requestNeededPermissions() {
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(new String[]{
                    "android.permission.POST_NOTIFICATIONS",
                    "android.permission.READ_MEDIA_IMAGES",
                    "android.permission.READ_MEDIA_VIDEO"}, 1);
        } else if (Build.VERSION.SDK_INT >= 29) {
            requestPermissions(new String[]{
                    android.Manifest.permission.READ_EXTERNAL_STORAGE}, 1);
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(requestCode, permissions, results);
        boolean media = false;
        for (int i = 0; i < results.length; i++) {
            if (permissions[i].startsWith("android.permission.READ_")
                    && results[i] == PackageManager.PERMISSION_GRANTED) {
                media = true;
            }
        }
        if (!media) {
            Toast.makeText(this, "Media permission is needed to auto-upload new photos", Toast.LENGTH_LONG).show();
        }
        refreshStatus();
    }
}
