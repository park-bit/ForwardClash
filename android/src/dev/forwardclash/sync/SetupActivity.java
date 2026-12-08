package dev.forwardclash.sync;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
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
    private static final int COLOR_BG = 0xFF0B0D10;
    private static final int COLOR_CARD = 0xFF13161C;
    private static final int COLOR_SURFACE = 0xFF1A1E26;
    private static final int COLOR_BORDER = 0xFF262B36;
    private static final int COLOR_TEXT = 0xFFF1F3F5;
    private static final int COLOR_MUTED = 0xFF8C95A6;
    private static final int COLOR_ACCENT = 0xFF2563EB;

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
        getWindow().setStatusBarColor(COLOR_BG);
        getWindow().setNavigationBarColor(COLOR_BG);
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
        scroll.setBackgroundColor(COLOR_BG);
        scroll.setFillViewport(true);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(COLOR_BG);
        int pad = dp(18);
        root.setPadding(pad, dp(22), pad, dp(28));
        scroll.addView(root);

        TextView title = new TextView(this);
        title.setText("ForwardClash");
        title.setTextColor(COLOR_TEXT);
        title.setTextSize(23);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(title);

        TextView intro = new TextView(this);
        intro.setText("Runs in the background: phone <-> PC clipboard, files from the PC, "
                + "and new camera photos/videos. Set it up once.");
        intro.setTextColor(COLOR_MUTED);
        intro.setTextSize(13);
        intro.setLineSpacing(dp(2), 1.0f);
        intro.setPadding(0, dp(6), 0, dp(16));
        root.addView(intro);

        LinearLayout connCard = card(root, "Connection");
        hostField = field(connCard, "PC address", "192.168.1.11", InputType.TYPE_CLASS_TEXT);
        portField = field(connCard, "Port", "8765", InputType.TYPE_CLASS_NUMBER);
        tokenField = field(connCard, "Pairing token (32 hex)", "from the PC console", InputType.TYPE_CLASS_TEXT);

        clipToggle = check(connCard, "Clipboard both ways");
        fileToggle = check(connCard, "Save new PC files to Download/ForwardClash");
        mediaToggle = check(connCard, "Upload new camera photos/videos to the PC");

        Button save = button(connCard, "Save and start", true, dp(14));
        save.setOnClickListener(v -> save(true));

        LinearLayout statusCard = card(root, "Status & permissions");
        statusView = new TextView(this);
        statusView.setTextColor(COLOR_TEXT);
        statusView.setTextSize(13);
        statusView.setLineSpacing(dp(2), 1.0f);
        statusView.setBackground(box(COLOR_SURFACE, COLOR_BORDER, dp(6)));
        statusView.setPadding(dp(12), dp(10), dp(12), dp(10));
        LinearLayout.LayoutParams statusParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        statusParams.bottomMargin = dp(10);
        statusCard.addView(statusView, statusParams);

        Button refresh = button(statusCard, "Refresh status", false, dp(8));
        refresh.setOnClickListener(v -> {
            refreshStatus();
            Toast.makeText(this, "Status refreshed", Toast.LENGTH_SHORT).show();
        });

        Button accessibility = button(statusCard, "Enable clipboard bridge", false, dp(8));
        accessibility.setOnClickListener(v -> openAccessibilitySettings());

        Button battery = button(statusCard, "Allow background (battery)", false, 0);
        battery.setOnClickListener(v -> requestBatteryExemption());

        LinearLayout testCard = card(root, "Test");
        testField = field(testCard, "Test text", "hello from the phone", InputType.TYPE_CLASS_TEXT);
        testField.setText("hello from the phone");

        Button setTest = button(testCard, "Copy test text on the phone", false, dp(10));
        setTest.setOnClickListener(v -> {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            String text = testField.getText().toString();
            try {
                cm.setPrimaryClip(ClipData.newPlainText("ForwardClash test", text));
                android.util.Log.w("ForwardClashSetup", "test clip set: " + text.length() + " chars");
            } catch (Exception e) {
                android.util.Log.e("ForwardClashSetup", "test clip failed", e);
            }
            Toast.makeText(this, "Copied - the bridge should send it", Toast.LENGTH_SHORT).show();
            refreshStatus();
        });

        clipboardView = new TextView(this);
        clipboardView.setTextColor(COLOR_MUTED);
        clipboardView.setTextSize(13);
        clipboardView.setPadding(0, dp(10), 0, 0);
        clipboardView.setTextIsSelectable(true);
        testCard.addView(clipboardView);

        return scroll;
    }

    private LinearLayout card(LinearLayout root, String heading) {
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setBackground(box(COLOR_CARD, COLOR_BORDER, dp(8)));
        int pad = dp(14);
        panel.setPadding(pad, pad, pad, pad);

        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.bottomMargin = dp(12);
        root.addView(panel, params);

        TextView label = new TextView(this);
        label.setText(heading.toUpperCase());
        label.setTextColor(COLOR_MUTED);
        label.setTextSize(11);
        label.setLetterSpacing(0.06f);
        label.setTypeface(Typeface.DEFAULT_BOLD);
        label.setPadding(0, 0, 0, dp(8));
        panel.addView(label);
        return panel;
    }

    private EditText field(LinearLayout parent, String label, String hint, int inputType) {
        TextView caption = new TextView(this);
        caption.setText(label);
        caption.setTextColor(COLOR_MUTED);
        caption.setTextSize(12);
        caption.setPadding(0, dp(8), 0, dp(4));
        parent.addView(caption);

        EditText input = new EditText(this);
        input.setHint(hint);
        input.setHintTextColor(COLOR_MUTED);
        input.setTextColor(COLOR_TEXT);
        input.setTextSize(14);
        input.setSingleLine(true);
        input.setInputType(inputType);
        input.setBackground(box(COLOR_SURFACE, COLOR_BORDER, dp(6)));
        input.setPadding(dp(12), dp(10), dp(12), dp(10));
        parent.addView(input, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        return input;
    }

    private CheckBox check(LinearLayout parent, String label) {
        CheckBox boxView = new CheckBox(this);
        boxView.setText(label);
        boxView.setTextColor(COLOR_TEXT);
        boxView.setTextSize(14);
        boxView.setButtonTintList(ColorStateList.valueOf(COLOR_ACCENT));
        boxView.setChecked(true);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.topMargin = dp(8);
        parent.addView(boxView, params);
        return boxView;
    }

    private Button button(LinearLayout parent, String label, boolean primary, int gapTopOrBottom) {
        Button btn = new Button(this);
        btn.setText(label);
        btn.setAllCaps(false);
        btn.setTextSize(14);
        btn.setTypeface(primary ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
        btn.setTextColor(primary ? 0xFFFFFFFF : COLOR_TEXT);
        btn.setGravity(Gravity.CENTER);
        btn.setStateListAnimator(null);
        btn.setBackground(box(primary ? COLOR_ACCENT : COLOR_SURFACE,
                primary ? COLOR_ACCENT : COLOR_BORDER, dp(6)));
        btn.setPadding(dp(14), dp(11), dp(14), dp(11));

        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        if (primary) {
            params.topMargin = gapTopOrBottom;
        } else {
            params.bottomMargin = gapTopOrBottom;
        }
        parent.addView(btn, params);
        return btn;
    }

    private GradientDrawable box(int fill, int stroke, int radiusPx) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setStroke(dp(1), stroke);
        d.setCornerRadius(radiusPx);
        return d;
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
                + "\nClipboard bridge: " + (bridge ? "on" : "OFF - tap the button below")
                + "\nBattery: " + (battery ? "unrestricted" : "may be limited - tap the button below")
                + "\n\n" + SyncService.status;
        statusView.setText(text);

        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        ClipData clip = cm.getPrimaryClip();
        CharSequence value = clip != null && clip.getItemCount() > 0
                ? clip.getItemAt(0).coerceToText(this) : "";
        String preview = value == null ? "" : value.toString().replace('\n', ' ');
        if (preview.length() > 300) {
            preview = preview.substring(0, 300) + "...";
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
        Toast.makeText(this, start ? "Saved - syncing in the background" : "Saved", Toast.LENGTH_SHORT).show();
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
