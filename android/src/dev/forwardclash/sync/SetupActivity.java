package dev.forwardclash.sync;

import android.app.Activity;
import android.app.StatusBarManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.Icon;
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

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.HttpURLConnection;
import java.net.InetAddress;
import java.net.InterfaceAddress;
import java.net.NetworkInterface;
import java.net.SocketTimeoutException;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Enumeration;
import java.util.List;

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
    private TextView pairHintView;
    private TextView statusView;
    private TextView clipboardView;
    private volatile boolean alive = true;
    private Thread discoveryThread;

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
        if (!cfg.configured()) {
            startAutoDiscovery();
        } else {
            pairHintView.setText("Paired as " + Config.deviceName() + ". Tap below to re-pair another PC.");
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        refreshStatus();
    }

    @Override
    protected void onDestroy() {
        alive = false;
        if (discoveryThread != null) {
            discoveryThread.interrupt();
        }
        super.onDestroy();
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
        intro.setText("Background clipboard, file sync, and camera uploads with your PC.");
        intro.setTextColor(COLOR_MUTED);
        intro.setTextSize(13);
        intro.setLineSpacing(dp(2), 1.0f);
        intro.setPadding(0, dp(6), 0, dp(16));
        root.addView(intro);

        LinearLayout pairCard = card(root, "Quick connect");
        pairHintView = new TextView(this);
        pairHintView.setText("Finding ForwardClash on your Wi-Fi...");
        pairHintView.setTextColor(COLOR_TEXT);
        pairHintView.setTextSize(13);
        pairHintView.setLineSpacing(dp(2), 1.0f);
        pairHintView.setBackground(box(COLOR_SURFACE, COLOR_BORDER, dp(6)));
        pairHintView.setPadding(dp(12), dp(10), dp(12), dp(10));
        LinearLayout.LayoutParams hintParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        hintParams.bottomMargin = dp(10);
        pairCard.addView(pairHintView, hintParams);

        Button findPc = button(pairCard, "Find PC on Wi-Fi", true, 0);
        findPc.setOnClickListener(v -> startAutoDiscovery());

        LinearLayout connCard = card(root, "Connection");
        hostField = field(connCard, "PC address", "auto-detected on Wi-Fi", InputType.TYPE_CLASS_TEXT);
        portField = field(connCard, "Port", "8765", InputType.TYPE_CLASS_NUMBER);
        tokenField = field(connCard, "Pairing token (auto-filled when you click this phone on PC)", "optional if auto-paired", InputType.TYPE_CLASS_TEXT);

        clipToggle = check(connCard, "Clipboard both ways");
        fileToggle = check(connCard, "Save new PC files to Download/ForwardClash");
        mediaToggle = check(connCard, "Upload new camera photos/videos to the PC");

        Button save = button(connCard, "Save and start", !cfg.configured() ? false : true, dp(14));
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

        Button battery = button(statusCard, "Allow background (battery)", false, dp(8));
        battery.setOnClickListener(v -> requestBatteryExemption());

        Button mirrorTile = button(statusCard, "Add Screen mirror to notification tray", false, dp(8));
        mirrorTile.setOnClickListener(v -> requestTile(
                new ComponentName(this, MirrorTileService.class), "Screen mirror", R.drawable.ic_mirror));

        Button sendTile = button(statusCard, "Add Send files to notification tray", false, dp(8));
        sendTile.setOnClickListener(v -> requestTile(
                new ComponentName(this, SendFilesTileService.class), "Send files", R.drawable.ic_send_tile));

        Button notifSettings = button(statusCard, "Notification settings (hide sync notification)", false, dp(8));
        notifSettings.setOnClickListener(v -> openNotificationSettings());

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

    private Button button(LinearLayout parent, String label, boolean primary, int gapTop) {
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
        params.topMargin = gapTop;
        if (!primary && gapTop == 0) {
            params.topMargin = dp(6);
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

    // ----------------------------------------------------------- auto-discovery

    private void startAutoDiscovery() {
        if (discoveryThread != null) {
            discoveryThread.interrupt();
        }
        setPairHint("Searching Wi-Fi for ForwardClash PC...");
        discoveryThread = new Thread(this::discoverLoop, "forwardclash-discover");
        discoveryThread.start();
    }

    private void setPairHint(String msg) {
        runOnUiThread(() -> {
            if (!isFinishing() && !isDestroyed() && pairHintView != null) {
                pairHintView.setText(msg);
            }
        });
    }

    private void discoverLoop() {
        String id = cfg.deviceId();
        String name = Config.deviceName();
        String host = null;
        int port = Config.DEFAULT_PORT;
        String pcName = "PC";

        try (DatagramSocket sock = new DatagramSocket()) {
            sock.setBroadcast(true);
            sock.setSoTimeout(1200);
            byte[] payload = new JSONObject()
                    .put("app", "ForwardClash")
                    .put("id", id)
                    .put("name", name)
                    .toString()
                    .getBytes(StandardCharsets.UTF_8);

            List<InetAddress> targets = broadcastAddresses();
            byte[] buf = new byte[2048];
            for (int attempt = 0; attempt < 4 && alive && !Thread.currentThread().isInterrupted(); attempt++) {
                for (InetAddress addr : targets) {
                    try {
                        DatagramPacket pkt = new DatagramPacket(payload, payload.length, addr, Config.DEFAULT_PORT + 1);
                        sock.send(pkt);
                    } catch (Exception ignored) {
                    }
                }
                try {
                    DatagramPacket resp = new DatagramPacket(buf, buf.length);
                    sock.receive(resp);
                    JSONObject json = new JSONObject(new String(resp.getData(), 0, resp.getLength(), StandardCharsets.UTF_8));
                    if ("ForwardClash".equals(json.optString("app"))) {
                        host = json.optString("host", resp.getAddress().getHostAddress());
                        port = json.optInt("port", Config.DEFAULT_PORT);
                        pcName = json.optString("pc", host);
                        break;
                    }
                } catch (SocketTimeoutException ignored) {
                }
            }
        } catch (Exception e) {
            setPairHint("Could not scan Wi-Fi: " + e.getMessage());
            return;
        }

        if (host == null || host.isEmpty()) {
            setPairHint("No ForwardClash PC found on this Wi-Fi. Make sure ForwardClash is running on your PC.");
            return;
        }

        final String foundHost = host;
        final int foundPort = port;
        final String foundPc = pcName;
        runOnUiThread(() -> {
            if (!isFinishing() && !isDestroyed()) {
                hostField.setText(foundHost);
                portField.setText(String.valueOf(foundPort));
            }
        });

        try {
            String base = "http://" + foundHost + ":" + foundPort;
            byte[] body = new JSONObject().put("id", id).put("name", name).toString().getBytes(StandardCharsets.UTF_8);
            httpCall(base + "/api/pair/request", "POST", body);
            setPairHint("Found " + foundPc + " (" + foundHost + "). Click \"" + name + "\" on your PC to connect.");

            for (int i = 0; i < 90 && alive && !Thread.currentThread().isInterrupted(); i++) {
                Thread.sleep(1200);
                String raw = httpCall(base + "/api/pair/poll?id=" + Uri.encode(id), "GET", null);
                JSONObject poll = new JSONObject(raw);
                if ("approved".equals(poll.optString("status"))) {
                    String tok = poll.optString("token", "");
                    if (tok.length() == 32) {
                        runOnUiThread(() -> {
                            if (!isFinishing() && !isDestroyed()) {
                                tokenField.setText(tok);
                                save(true);
                                pairHintView.setText("Connected to " + foundPc);
                            }
                        });
                        return;
                    }
                }
            }
            setPairHint("Timed out waiting for PC click. Tap \"Find PC on Wi-Fi\" to try again.");
        } catch (InterruptedException ignored) {
        } catch (Exception e) {
            setPairHint("PC found at " + foundHost + ", wait error: " + e.getMessage());
        }
    }

    private List<InetAddress> broadcastAddresses() {
        List<InetAddress> list = new ArrayList<>();
        try {
            list.add(InetAddress.getByName("255.255.255.255"));
            Enumeration<NetworkInterface> nics = NetworkInterface.getNetworkInterfaces();
            while (nics != null && nics.hasMoreElements()) {
                NetworkInterface nic = nics.nextElement();
                if (!nic.isUp() || nic.isLoopback()) {
                    continue;
                }
                for (InterfaceAddress ia : nic.getInterfaceAddresses()) {
                    InetAddress bcast = ia.getBroadcast();
                    if (bcast != null && !list.contains(bcast)) {
                        list.add(bcast);
                    }
                }
            }
        } catch (Exception ignored) {
        }
        return list;
    }

    private static String httpCall(String target, String method, byte[] body) throws Exception {
        HttpURLConnection conn = (HttpURLConnection) new URL(target).openConnection();
        conn.setConnectTimeout(4000);
        conn.setReadTimeout(4000);
        conn.setRequestMethod(method);
        conn.setUseCaches(false);
        try {
            if (body != null) {
                conn.setDoOutput(true);
                conn.setRequestProperty("Content-Type", "application/json");
                try (OutputStream out = conn.getOutputStream()) {
                    out.write(body);
                }
            }
            InputStream in = conn.getInputStream();
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int n;
            while ((n = in.read(buf)) >= 0) {
                out.write(buf, 0, n);
            }
            return new String(out.toByteArray(), StandardCharsets.UTF_8);
        } finally {
            conn.disconnect();
        }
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
            if (intent.getBooleanExtra("background", false)) {
                moveTaskToBack(true);
                finish();
            }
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

    private void requestTile(ComponentName component, String label, int iconRes) {
        if (Build.VERSION.SDK_INT >= 33) {
            StatusBarManager sbm = getSystemService(StatusBarManager.class);
            if (sbm != null) {
                sbm.requestAddTileService(
                        component,
                        label,
                        Icon.createWithResource(this, iconRes),
                        getMainExecutor(),
                        result -> Toast.makeText(
                                this,
                                result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED
                                        ? "Added " + label + " to Quick Settings"
                                        : "You can also add " + label + " from Quick Settings edit",
                                Toast.LENGTH_SHORT).show());
                return;
            }
        }
        Toast.makeText(this, "Swipe down Quick Settings, tap Edit, and drag " + label + " up", Toast.LENGTH_LONG).show();
    }

    private void openNotificationSettings() {
        try {
            Intent intent = new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName());
            startActivity(intent);
        } catch (Exception ignored) {
            startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.parse("package:" + getPackageName())));
        }
    }

    private void requestNeededPermissions() {
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(new String[]{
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
