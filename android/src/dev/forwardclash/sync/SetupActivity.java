package dev.forwardclash.sync;

import android.app.Activity;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.StatusBarManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.os.SystemClock;
import android.provider.Settings;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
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
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;

/** One-time setup screen. After saving, sync runs entirely in the background. */
public class SetupActivity extends Activity {
    private Config cfg;
    private EditText hostField;
    private EditText portField;
    private EditText tokenField;
    private EditText testField;
    private TextView hostError;
    private TextView portError;
    private TextView tokenError;
    private CheckBox clipToggle;
    private CheckBox fileToggle;
    private CheckBox mediaToggle;
    private CheckBox notifToggle;
    private CheckBox smsToggle;
    private CheckBox callsToggle;
    private CheckBox contactsToggle;
    private CheckBox storageToggle;
    private CheckBox mediaCtrlToggle;
    private CheckBox a11yToggle;
    private CheckBox a11yUpiToggle;
    private Button accessibilityBtn;
    private TextView pairHintView;
    private TextView connectionView;
    private final Runnable refreshConnection = new Runnable() {
        @Override public void run() {
            String value;
            if (!cfg.configured()) {
                value = "Waiting for pairing";
            } else if (cfg.syncPaused()) {
                value = "Sync paused";
            } else {
                value = SyncService.running ? SyncService.status : "Waiting for sync service";
            }
            if (!value.contentEquals(connectionView.getText())) {
                connectionView.setText(value);
            }
            connectionView.postDelayed(this, 1000);
        }
    };
    private TextView statusView;
    private TextView clipboardView;
    private volatile boolean alive = true;
    private Thread discoveryThread;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Ui.styleWindow(this);
        cfg = new Config(this);
        SelfHeal.enforcePreference(this);
        setContentView(buildUi());
        fillFromConfig();
        applyIntent(getIntent());
        if (!cfg.configured()) {
            startAutoDiscovery();
        } else {
            pairHintView.setText("Paired as " + Config.deviceName() + ". Tap below to re-pair another PC.");
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        SelfHeal.enforcePreference(this);
        if (cfg.configured() && !cfg.syncPaused() && !SyncService.running) {
            startSync();
        }
        refreshStatus();
        refreshConnection.run();
    }

    @Override
    protected void onPause() {
        connectionView.removeCallbacks(refreshConnection);
        super.onPause();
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
            if (!SyncService.running) {
                SelfHeal.ensureSync(this);
            }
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
        scroll.setBackgroundColor(Ui.BASE);
        scroll.setFillViewport(true);
        scroll.setVerticalScrollBarEnabled(false);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Ui.BASE);
        root.setPadding(Ui.dp(this, 16), Ui.dp(this, 24), Ui.dp(this, 16), Ui.dp(this, 32));
        scroll.addView(root);

        TextView title = Ui.title(this, "ForwardClash");
        root.addView(title);

        TextView intro = Ui.body(this, "Background clipboard, file sync, and camera uploads with your PC.");
        intro.setTextColor(Ui.TEXT_SECONDARY);
        intro.setPadding(0, Ui.dp(this, 8), 0, Ui.dp(this, 16));
        root.addView(intro);

        LinearLayout pairCard = card(root, "Quick connect");
        connectionView = Ui.body(this, "");
        connectionView.setTypeface(Ui.weight(500));
        connectionView.setPadding(0, 0, 0, Ui.dp(this, 12));
        pairCard.addView(connectionView);

        pairHintView = Ui.body(this, "Finding ForwardClash on your Wi-Fi...");
        pairHintView.setTextColor(Ui.TEXT_SECONDARY);
        pairHintView.setBackground(Ui.raisedBackground(this));
        pairHintView.setPadding(Ui.dp(this, 12), Ui.dp(this, 12), Ui.dp(this, 12), Ui.dp(this, 12));
        LinearLayout.LayoutParams hintParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        hintParams.bottomMargin = Ui.dp(this, 12);
        pairCard.addView(pairHintView, hintParams);

        Button findPc = button(pairCard, "Find PC on Wi-Fi", true, 0);
        findPc.setOnClickListener(v -> startAutoDiscovery());

        LinearLayout actionsCard = card(root, "Quick actions & remote");
        Button remoteBtn = button(actionsCard, "Remote Control, Air Mouse, PC Screen & Deck", true, 0);
        remoteBtn.setOnClickListener(v -> startActivity(new Intent(this, RemoteActivity.class)));

        Button webHubBtn = button(actionsCard, "Open Full Web Dashboard in Browser", false, Ui.dp(this, 8));
        webHubBtn.setOnClickListener(v -> {
            if (!cfg.configured()) {
                Toast.makeText(this, "Connect to a PC first", Toast.LENGTH_SHORT).show();
                return;
            }
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(cfg.base() + "/#" + cfg.token())));
        });

        Button pickBtn = button(actionsCard, "Send Files to PC", false, Ui.dp(this, 8));
        pickBtn.setOnClickListener(v -> startActivity(new Intent(this, PickFilesActivity.class)));

        Button camPhotoBtn = button(actionsCard, "Take Photo for PC Clipboard", false, Ui.dp(this, 8));
        camPhotoBtn.setOnClickListener(v -> startActivity(new Intent(this, ContinuityCameraActivity.class).putExtra("mode", "photo")));

        Button camScanBtn = button(actionsCard, "Scan Document (B&W Perspective)", false, Ui.dp(this, 8));
        camScanBtn.setOnClickListener(v -> startActivity(new Intent(this, ContinuityCameraActivity.class).putExtra("mode", "scan")));

        Button voiceBtn = button(actionsCard, "Record Voice Note to PC", false, Ui.dp(this, 8));
        voiceBtn.setOnClickListener(v -> startActivity(new Intent(this, VoiceRecorderActivity.class)));

        Button webcamBtn = button(actionsCard, "Start Phone Webcam Stream", false, Ui.dp(this, 8));
        webcamBtn.setOnClickListener(v -> startActivity(new Intent(this, WebcamActivity.class)));

        LinearLayout connCard = card(root, "Connection & features");
        hostField = field(connCard, "PC address", "auto-detected on Wi-Fi", InputType.TYPE_CLASS_TEXT);
        hostError = errorSlot(connCard, hostField);
        portField = field(connCard, "Port", "8765", InputType.TYPE_CLASS_NUMBER);
        portError = errorSlot(connCard, portField);
        tokenField = field(connCard, "Pairing token (auto-filled when you click this phone on PC)", "optional if auto-paired", InputType.TYPE_CLASS_TEXT);
        tokenError = errorSlot(connCard, tokenField);

        clipToggle = check(connCard, "Clipboard both ways");
        fileToggle = check(connCard, "Save new PC files to Download/ForwardClash");
        mediaToggle = check(connCard, "Upload new camera photos/videos to the PC");
        mediaToggle.setOnClickListener(v -> {
            if (mediaToggle.isChecked()) {
                requestMediaPermissions();
            }
        });
        notifToggle = check(connCard, "Sync notifications & OTPs to PC");
        smsToggle = check(connCard, "Sync SMS & chat threads (opt-in)");
        callsToggle = check(connCard, "Sync calls & PC dialer (opt-in)");
        contactsToggle = check(connCard, "Sync contacts for caller ID & search (opt-in)");
        storageToggle = check(connCard, "Allow PC to browse phone storage (opt-in)");
        mediaCtrlToggle = check(connCard, "Sync media player controls to PC");
        a11yToggle = check(connCard,
                "Keep clipboard bridge alive (copy anywhere to PC)");
        a11yUpiToggle = check(connCard,
                "Auto-pause clipboard bridge in UPI apps (resume in 1 tap)");

        Button save = button(connCard, "Save and start", true, Ui.dp(this, 16));
        save.setOnClickListener(v -> save(true));

        LinearLayout statusCard = card(root, "Status & permissions");
        statusView = Ui.body(this, "");
        statusView.setBackground(Ui.raisedBackground(this));
        statusView.setPadding(Ui.dp(this, 12), Ui.dp(this, 12), Ui.dp(this, 12), Ui.dp(this, 12));
        LinearLayout.LayoutParams statusParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        statusParams.bottomMargin = Ui.dp(this, 12);
        statusCard.addView(statusView, statusParams);

        Button refresh = button(statusCard, "Refresh status", false, Ui.dp(this, 8));
        refresh.setOnClickListener(v -> {
            refreshStatus();
            Toast.makeText(this, "Status refreshed", Toast.LENGTH_SHORT).show();
        });

        accessibilityBtn = button(statusCard, "Enable clipboard bridge", false, Ui.dp(this, 8));
        accessibilityBtn.setOnClickListener(v -> enableOrResumeBridge());

        Button battery = button(statusCard, "Allow background (battery)", false, Ui.dp(this, 8));
        battery.setOnClickListener(v -> requestBatteryExemption());

        Button mirrorTile = button(statusCard, "Add Screen mirror to notification tray", false, Ui.dp(this, 8));
        mirrorTile.setOnClickListener(v -> requestTile(
                new ComponentName(this, MirrorTileService.class), "Screen mirror", R.drawable.ic_mirror));

        Button sendTile = button(statusCard, "Add Send files to notification tray", false, Ui.dp(this, 8));
        sendTile.setOnClickListener(v -> requestTile(
                new ComponentName(this, SendFilesTileService.class), "Send files", R.drawable.ic_send_tile));

        Button clipTile = button(statusCard, "Add Send clipboard to notification tray", false, Ui.dp(this, 8));
        clipTile.setOnClickListener(v -> requestTile(
                new ComponentName(this, SendClipboardTileService.class), "Send clipboard", R.drawable.ic_clip_tile));

        Button notifListener = button(statusCard, "Allow Notification Mirror & Media Controls", false, Ui.dp(this, 8));
        notifListener.setOnClickListener(v -> startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)));

        Button mediaPerms = button(statusCard, "Allow photo and video access", false, Ui.dp(this, 8));
        mediaPerms.setOnClickListener(v -> requestMediaPermissions());

        Button commPerms = button(statusCard, "Allow SMS, Call Log & Contacts permissions", false, Ui.dp(this, 8));
        commPerms.setOnClickListener(v -> requestPermissions(new String[]{
                android.Manifest.permission.READ_SMS,
                android.Manifest.permission.SEND_SMS,
                android.Manifest.permission.RECEIVE_SMS,
                android.Manifest.permission.READ_PHONE_STATE,
                android.Manifest.permission.READ_CALL_LOG,
                android.Manifest.permission.ANSWER_PHONE_CALLS,
                android.Manifest.permission.CALL_PHONE,
                android.Manifest.permission.READ_CONTACTS
        }, 2));

        Button allFilesBtn = button(statusCard, "Allow All Files access (for PC Storage Browser)", false, Ui.dp(this, 8));
        allFilesBtn.setOnClickListener(v -> {
            if (Build.VERSION.SDK_INT >= 30) {
                try {
                    startActivity(new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                            Uri.parse("package:" + getPackageName())));
                    return;
                } catch (Exception ignored) {
                }
            }
            startActivity(new Intent(Settings.ACTION_SETTINGS));
        });

        Button dndBtn = button(statusCard, "Allow Do Not Disturb & Brightness toggles", false, Ui.dp(this, 8));
        dndBtn.setOnClickListener(v -> {
            try {
                startActivity(new Intent(Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS));
            } catch (Exception ignored) {
            }
        });

        Button notifSettings = button(statusCard, "Notification settings (keep sync notice on)", false, Ui.dp(this, 8));
        notifSettings.setOnClickListener(v -> openNotificationSettings());

        LinearLayout testCard = card(root, "Test");
        testField = field(testCard, "Test text", "hello from the phone", InputType.TYPE_CLASS_TEXT);
        testField.setText("hello from the phone");

        Button setTest = button(testCard, "Copy test text on the phone", false, Ui.dp(this, 12));
        setTest.setOnClickListener(v -> {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            String text = testField.getText().toString();
            try {
                ClipData clip = ClipData.newPlainText("ForwardClash test", text);
                cm.setPrimaryClip(clip);
                android.util.Log.w("ForwardClashSetup", "test clip set: " + text.length() + " chars");
                ClipData current = cm.getPrimaryClip();
                if (current != null) {
                    ClipState.lastSeenTimestamp = ClipState.clipTimestamp(current);
                }
                if (cfg.configured() && cfg.clipboard() && !text.isEmpty()) {
                    ClipState.lastPushed = "";
                    ClipState.pushAuto(this, cfg, clip, null);
                    Toast.makeText(this, "Copied and sent to PC", Toast.LENGTH_SHORT).show();
                } else {
                    Toast.makeText(this, cfg.configured() ? "Copied (clipboard sync is off)" : "Copied - connect a PC first", Toast.LENGTH_SHORT).show();
                }
            } catch (Exception e) {
                android.util.Log.e("ForwardClashSetup", "test clip failed", e);
                Toast.makeText(this, "Could not copy test text", Toast.LENGTH_SHORT).show();
            }
            refreshStatus();
        });

        clipboardView = Ui.body(this, "");
        clipboardView.setTextColor(Ui.TEXT_SECONDARY);
        clipboardView.setPadding(0, Ui.dp(this, 12), 0, 0);
        clipboardView.setTextIsSelectable(true);
        testCard.addView(clipboardView);

        return scroll;
    }

    private LinearLayout card(LinearLayout root, String heading) {
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setBackground(Ui.cardBackground(this));
        int pad = Ui.dp(this, 16);
        panel.setPadding(pad, pad, pad, pad);

        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.bottomMargin = Ui.dp(this, 14);
        root.addView(panel, params);

        TextView label = Ui.heading(this, heading);
        label.setPadding(0, 0, 0, Ui.dp(this, 12));
        panel.addView(label);
        return panel;
    }

    private EditText field(LinearLayout parent, String label, String hint, int inputType) {
        TextView caption = Ui.label(this, label);
        caption.setPadding(0, Ui.dp(this, 8), 0, Ui.dp(this, 4));
        parent.addView(caption);

        EditText input = new EditText(this);
        input.setHint(hint);
        input.setInputType(inputType);
        input.setSingleLine(true);
        Ui.styleField(input);
        parent.addView(input, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        return input;
    }

    private TextView errorSlot(LinearLayout parent, EditText input) {
        TextView error = Ui.errorText(this);
        parent.addView(error);
        input.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
            @Override public void afterTextChanged(Editable s) {
                if (error.getVisibility() == View.VISIBLE) {
                    Ui.setFieldError(input, error, null);
                }
            }
        });
        return error;
    }

    private CheckBox check(LinearLayout parent, String label) {
        CheckBox boxView = new CheckBox(this);
        boxView.setText(label);
        Ui.styleCheckBox(boxView);
        boxView.setChecked(true);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.topMargin = Ui.dp(this, 4);
        parent.addView(boxView, params);
        return boxView;
    }

    private Button button(LinearLayout parent, String label, boolean primary, int gapTop) {
        Button btn = Ui.button(this, label, primary ? Ui.STYLE_PRIMARY : Ui.STYLE_GHOST);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.topMargin = gapTop;
        if (!primary && gapTop == 0) {
            params.topMargin = Ui.dp(this, 6);
        }
        parent.addView(btn, params);
        return btn;
    }

    private int dp(int value) {
        return Ui.dp(this, value);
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
        Api.PcEndpoint found = Api.discoverPc(cfg, 4);
        if (found == null) {
            setPairHint("No ForwardClash PC found on this Wi-Fi or hotspot. Make sure ForwardClash is running on your PC.");
            return;
        }

        final String foundHost = found.host;
        final int foundPort = found.port;
        final String foundPc = found.pcName;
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
        notifToggle.setChecked(cfg.notifications());
        smsToggle.setChecked(cfg.messages());
        callsToggle.setChecked(cfg.calls());
        contactsToggle.setChecked(cfg.contacts());
        storageToggle.setChecked(cfg.storage());
        mediaCtrlToggle.setChecked(cfg.mediaCtrl());
        a11yToggle.setChecked(cfg.a11yKeepAlive());
        a11yUpiToggle.setChecked(cfg.a11yAutoPauseUpi());
    }

    private void refreshStatus() {
        boolean bridge = isBridgeEnabled();
        boolean nl = NotifyListenerService.isEnabled(this);
        PowerManager pm = getSystemService(PowerManager.class);
        boolean battery = pm != null && pm.isIgnoringBatteryOptimizations(getPackageName());
        NotificationManager nmgr = getSystemService(NotificationManager.class);
        NotificationChannel notice = nmgr == null ? null : nmgr.getNotificationChannel(SyncService.CHANNEL);
        boolean noticeOn = notice == null || notice.getImportance() != NotificationManager.IMPORTANCE_NONE;
        String bridgeState = bridge
                ? "on"
                : (cfg.a11yPausedForUpi() ? "paused for UPI" : "off");
        if (accessibilityBtn != null) {
            if (bridge) {
                accessibilityBtn.setText("Accessibility settings (bridge is on)");
            } else if (cfg.a11yPausedForUpi() && SelfHeal.canWriteSecureSettings(this)) {
                accessibilityBtn.setText("Resume clipboard bridge");
            } else {
                accessibilityBtn.setText("Enable clipboard bridge");
            }
        }
        String text = "Service: " + (SyncService.running ? "running" : "stopped")
                + "\nClipboard / Input bridge: " + bridgeState
                + "\nNotification / Media access: " + (nl ? "on" : "off")
                + "\nBattery: " + (battery ? "unrestricted" : "may be limited")
                + "\nSync notice: " + (noticeOn ? "on" : "off - phone may stop sync")
                + "\nAuto-recover: " + (cfg.a11yKeepAlive()
                        ? (SelfHeal.canWriteSecureSettings(this) ? "armed" : "off (needs one adb grant)")
                        : "off")
                + (bridge
                        ? (cfg.a11yAutoPauseUpi()
                                ? "\n\nGlobal copy-from-phone is active and will auto-pause if you open a UPI app."
                                : "\n\nGoogle Pay / BHIM may ask to turn off the bridge during payments.")
                        : "\n\nTurn on the clipboard bridge above for automatic copy-from-phone in any app.")
                + "\n\n" + SyncService.status;
        statusView.setText(text);

        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        ClipData clip = cm.getPrimaryClip();
        if (clip != null && clip.getItemCount() > 0) {
            long ts = ClipState.clipTimestamp(clip);
            if (ClipState.lastSeenTimestamp == 0 && ts != 0) {
                ClipState.lastSeenTimestamp = ts;
                if (cfg.configured() && cfg.clipboard()
                        && System.currentTimeMillis() - ts < 30000L
                        && SystemClock.elapsedRealtime() - ClipState.lastSelfWriteAt >= 1200) {
                    ClipState.pushAuto(this, cfg, clip, null);
                }
            } else if (ts != 0 && ts != ClipState.lastSeenTimestamp) {
                ClipState.lastSeenTimestamp = ts;
                if (cfg.configured() && cfg.clipboard()
                        && SystemClock.elapsedRealtime() - ClipState.lastSelfWriteAt >= 1200) {
                    ClipState.pushAuto(this, cfg, clip, null);
                }
            }
        }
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
        Ui.setFieldError(hostField, hostError, null);
        Ui.setFieldError(portField, portError, null);
        Ui.setFieldError(tokenField, tokenError, null);

        String host = hostField.getText().toString().trim();
        String token = tokenField.getText().toString().trim();
        int port = Config.DEFAULT_PORT;
        boolean portValid = true;
        try {
            port = Integer.parseInt(portField.getText().toString().trim());
        } catch (NumberFormatException ignored) {
            portValid = false;
        }
        boolean hostOk = !host.isEmpty();
        boolean portOk = portValid && port > 0 && port <= 65535;
        if (!hostOk || !portOk) {
            if (!hostOk) {
                Ui.setFieldError(hostField, hostError, "Enter the PC address.");
            }
            if (!portOk) {
                Ui.setFieldError(portField, portError, "Use a port between 1 and 65535.");
            }
            if (!hostOk) {
                hostField.requestFocus();
            } else {
                portField.requestFocus();
            }
            Toast.makeText(this, "Enter the PC address and a valid port", Toast.LENGTH_LONG).show();
            return;
        }
        if (token.length() != 32) {
            Ui.setFieldError(tokenField, tokenError, "The pairing token is 32 hex characters.");
            tokenField.requestFocus();
            Toast.makeText(this, "The pairing token is 32 hex characters", Toast.LENGTH_LONG).show();
            return;
        }
        cfg.save(host, port, token, clipToggle.isChecked(), fileToggle.isChecked(), mediaToggle.isChecked());
        cfg.setFeature("notifications", notifToggle.isChecked());
        cfg.setFeature("messages", smsToggle.isChecked());
        cfg.setFeature("calls", callsToggle.isChecked());
        cfg.setFeature("contacts", contactsToggle.isChecked());
        cfg.setFeature("storage", storageToggle.isChecked());
        cfg.setFeature("mediaCtrl", mediaCtrlToggle.isChecked());
        cfg.setA11yAutoPauseUpi(a11yUpiToggle.isChecked());
        cfg.setA11yKeepAlive(a11yToggle.isChecked());
        if (a11yToggle.isChecked()) {
            cfg.setA11yPausedForUpi(false);
            SyncService.clearUpiPausedNotice(this);
            if (!SelfHeal.accessibilityArmed(this) && !SelfHeal.enableAccessibility(this)) {
                openAccessibilitySettings();
            }
        } else {
            cfg.setA11yPausedForUpi(false);
            SyncService.clearUpiPausedNotice(this);
            SelfHeal.disableAccessibility(this);
        }
        if (start) {
            cfg.setSyncPaused(false);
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

    private void enableOrResumeBridge() {
        cfg.setA11yKeepAlive(true);
        cfg.setA11yPausedForUpi(false);
        if (a11yToggle != null) {
            a11yToggle.setChecked(true);
        }
        SyncService.clearUpiPausedNotice(this);
        if (!isBridgeEnabled() && SelfHeal.enableAccessibility(this)) {
            refreshStatus();
            Toast.makeText(this, "Clipboard bridge enabled", Toast.LENGTH_SHORT).show();
            return;
        }
        openAccessibilitySettings();
    }

    private void openAccessibilitySettings() {
        // Tapping the button is the opt-in: otherwise enforcement would switch
        // the bridge straight back off. The checkbox stays in sync.
        cfg.setA11yKeepAlive(true);
        if (a11yToggle != null) {
            a11yToggle.setChecked(true);
        }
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

    private void requestMediaPermissions() {
        String[] permissions = Build.VERSION.SDK_INT >= 33
                ? new String[]{android.Manifest.permission.READ_MEDIA_IMAGES, android.Manifest.permission.READ_MEDIA_VIDEO}
                : new String[]{android.Manifest.permission.READ_EXTERNAL_STORAGE};
        for (String permission : permissions) {
            if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(permissions, 1);
                return;
            }
        }
        Toast.makeText(this, "Photo and video access is on", Toast.LENGTH_SHORT).show();
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(requestCode, permissions, results);
        if (requestCode == 2) {
            if (checkSelfPermission(android.Manifest.permission.READ_SMS) == PackageManager.PERMISSION_GRANTED) {
                smsToggle.setChecked(true);
                cfg.setFeature("messages", true);
            }
            if (checkSelfPermission(android.Manifest.permission.READ_CALL_LOG) == PackageManager.PERMISSION_GRANTED) {
                callsToggle.setChecked(true);
                cfg.setFeature("calls", true);
            }
            if (checkSelfPermission(android.Manifest.permission.READ_CONTACTS) == PackageManager.PERMISSION_GRANTED) {
                contactsToggle.setChecked(true);
                cfg.setFeature("contacts", true);
            }
            SyncService.triggerImmediateSync();
            refreshStatus();
            return;
        }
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
