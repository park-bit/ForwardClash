package dev.forwardclash.sync;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.os.Bundle;
import android.os.SystemClock;
import android.speech.RecognizerIntent;
import android.text.InputType;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.GridLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Native Android Remote hub: multi-touch Touchpad, Gyroscope Air Mouse,
 * Keyboard + Voice Dictation, Presentation remote, Live PC Screen viewer,
 * and Stream Deck macro pad.
 */
public class RemoteActivity extends Activity implements SensorEventListener {
    private static final int REQ_VOICE_DICTATE = 801;

    private Config cfg;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private SensorManager sensors;
    private Sensor gyro;
    private boolean gyroOn = false;
    private boolean pcScreenActive = false;
    private String curMode = "pad";

    private LinearLayout panelPad;
    private LinearLayout panelScreen;
    private LinearLayout panelDeck;
    private ImageView pcScreenView;
    private GridLayout deckGrid;
    private Button gyroBtn;
    private Button tabPad;
    private Button tabScreen;
    private Button tabDeck;
    private TextView hintBanner;

    private float lastX, lastY;
    private boolean moved;
    private long lastMoveSentAt = 0;
    private int accDx = 0, accDy = 0;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Ui.styleWindow(this);
        cfg = new Config(this);
        sensors = (SensorManager) getSystemService(Context.SENSOR_SERVICE);
        if (sensors != null) {
            gyro = sensors.getDefaultSensor(Sensor.TYPE_GYROSCOPE);
        }
        setContentView(buildUi());
        loadDeckTiles();
    }

    private LinearLayout buildUi() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Ui.BASE);
        root.setPadding(Ui.dp(this, 16), Ui.dp(this, 24), Ui.dp(this, 16), Ui.dp(this, 16));

        TextView title = Ui.title(this, "Remote");
        title.setPadding(0, 0, 0, Ui.dp(this, 12));
        root.addView(title);

        LinearLayout nav = new LinearLayout(this);
        nav.setOrientation(LinearLayout.HORIZONTAL);
        tabPad = tabBtn("Touchpad", "pad");
        tabScreen = tabBtn("PC Screen", "screen");
        tabDeck = tabBtn("Deck", "deck");
        nav.addView(tabPad, new LinearLayout.LayoutParams(0, Ui.dp(this, 44), 1f));
        nav.addView(tabScreen, tabLp());
        nav.addView(tabDeck, tabLp());
        updateTabs();
        root.addView(nav);

        hintBanner = new TextView(this);
        hintBanner.setTextColor(Ui.DANGER);
        hintBanner.setTextSize(12f);
        hintBanner.setTypeface(Ui.weight(400));
        hintBanner.setLineSpacing(0f, 1.45f);
        hintBanner.setBackground(Ui.shape(this, Ui.DANGER_TINT, Ui.DANGER, Ui.RADIUS_CHIP, 1));
        hintBanner.setPadding(Ui.dp(this, 12), Ui.dp(this, 8), Ui.dp(this, 12), Ui.dp(this, 8));
        hintBanner.setVisibility(View.GONE);
        hintBanner.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        LinearLayout.LayoutParams hintLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        hintLp.topMargin = Ui.dp(this, 8);
        root.addView(hintBanner, hintLp);

        FrameLayout holder = new FrameLayout(this);
        panelPad = buildTouchpadPanel();
        panelScreen = buildScreenPanel();
        panelDeck = buildDeckPanel();
        panelScreen.setVisibility(View.GONE);
        panelDeck.setVisibility(View.GONE);
        holder.addView(panelPad);
        holder.addView(panelScreen);
        holder.addView(panelDeck);
        LinearLayout.LayoutParams holderLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f);
        holderLp.topMargin = Ui.dp(this, 8);
        root.addView(holder, holderLp);
        return root;
    }

    private LinearLayout.LayoutParams tabLp() {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, Ui.dp(this, 44), 1f);
        lp.setMarginStart(Ui.dp(this, 8));
        return lp;
    }

    private LinearLayout.LayoutParams rowLp(float weight) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, Ui.dp(this, 44), weight);
        lp.setMarginStart(Ui.dp(this, 8));
        return lp;
    }

    private Button tabBtn(String title, String mode) {
        Button b = Ui.button(this, title, Ui.STYLE_GHOST);
        b.setSingleLine(true);
        b.setEllipsize(TextUtils.TruncateAt.END);
        b.setOnClickListener(v -> {
            curMode = mode;
            panelPad.setVisibility("pad".equals(mode) ? View.VISIBLE : View.GONE);
            panelScreen.setVisibility("screen".equals(mode) ? View.VISIBLE : View.GONE);
            panelDeck.setVisibility("deck".equals(mode) ? View.VISIBLE : View.GONE);
            if ("screen".equals(mode)) {
                startScreenLoop();
            } else {
                pcScreenActive = false;
            }
            if ("deck".equals(mode)) {
                loadDeckTiles();
            }
            updateTabs();
        });
        return b;
    }

    private void updateTabs() {
        if (tabPad == null) return;
        tabPad.setSelected("pad".equals(curMode));
        tabScreen.setSelected("screen".equals(curMode));
        tabDeck.setSelected("deck".equals(curMode));
    }

    private void setHint(String message) {
        if (message == null || message.isEmpty()) {
            hintBanner.setText("");
            hintBanner.setVisibility(View.GONE);
        } else {
            hintBanner.setText(message);
            hintBanner.setVisibility(View.VISIBLE);
        }
    }

    private LinearLayout buildTouchpadPanel() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);

        TextView pad = new TextView(this);
        pad.setText("Touchpad\nDrag to move · Tap = Left click · 2-finger tap = Right click");
        pad.setTextColor(Ui.TEXT_SECONDARY);
        pad.setTextSize(13f);
        pad.setTypeface(Ui.weight(400));
        pad.setLineSpacing(Ui.dp(this, 2), 1.45f);
        pad.setGravity(Gravity.CENTER);
        pad.setBackground(Ui.padBackground(this));
        pad.setPadding(Ui.dp(this, 16), Ui.dp(this, 16), Ui.dp(this, 16), Ui.dp(this, 16));
        pad.setClickable(true);
        pad.setOnTouchListener((v, ev) -> {
            int action = ev.getActionMasked();
            if (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_MOVE) {
                v.setPressed(true);
            } else if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                v.setPressed(false);
            }
            boolean handled = handlePadTouch(ev);
            if (!handled) {
                v.setPressed(false);
            }
            return handled;
        });
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f);
        box.addView(pad, plp);

        LinearLayout clicks = new LinearLayout(this);
        clicks.setOrientation(LinearLayout.HORIZONTAL);
        clicks.setGravity(Gravity.CENTER_VERTICAL);
        Button l = Ui.compactButton(this, "Left", Ui.STYLE_GHOST);
        l.setOnClickListener(v -> sendInput(jsonClick("left")));
        Button m = Ui.compactButton(this, "Mid", Ui.STYLE_GHOST);
        m.setOnClickListener(v -> sendInput(jsonClick("middle")));
        Button r = Ui.compactButton(this, "Right", Ui.STYLE_GHOST);
        r.setOnClickListener(v -> sendInput(jsonClick("right")));
        gyroBtn = Ui.compactButton(this, gyro == null ? "No Gyro" : "Air Mouse", Ui.STYLE_GHOST);
        gyroBtn.setEnabled(gyro != null);
        gyroBtn.setOnClickListener(v -> toggleGyro());
        clicks.addView(l, new LinearLayout.LayoutParams(0, Ui.dp(this, 44), 0.85f));
        clicks.addView(m, rowLp(0.85f));
        clicks.addView(r, rowLp(0.85f));
        clicks.addView(gyroBtn, rowLp(1.45f));
        LinearLayout.LayoutParams clicksLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        clicksLp.topMargin = Ui.dp(this, 8);
        box.addView(clicks, clicksLp);

        LinearLayout pres = new LinearLayout(this);
        pres.setOrientation(LinearLayout.HORIZONTAL);
        pres.setGravity(Gravity.CENTER_VERTICAL);
        Button prev = Ui.compactButton(this, "Prev Slide", Ui.STYLE_GHOST);
        prev.setOnClickListener(v -> sendKey("Left"));
        Button next = Ui.compactButton(this, "Next Slide", Ui.STYLE_GHOST);
        next.setOnClickListener(v -> sendKey("Right"));
        Button f5 = Ui.compactButton(this, "F5", Ui.STYLE_GHOST);
        f5.setOnClickListener(v -> sendKey("F5"));
        Button dictate = Ui.compactButton(this, "Voice Type", Ui.STYLE_GHOST);
        dictate.setOnClickListener(v -> startVoiceDictation());
        pres.addView(prev, new LinearLayout.LayoutParams(0, Ui.dp(this, 44), 1.15f));
        pres.addView(next, rowLp(1.15f));
        pres.addView(f5, rowLp(0.65f));
        pres.addView(dictate, rowLp(1.25f));
        LinearLayout.LayoutParams presLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        presLp.topMargin = Ui.dp(this, 8);
        box.addView(pres, presLp);

        LinearLayout typeRow = new LinearLayout(this);
        typeRow.setOrientation(LinearLayout.HORIZONTAL);
        typeRow.setGravity(Gravity.CENTER_VERTICAL);
        EditText typeBox = new EditText(this);
        typeBox.setHint("Type into PC...");
        typeBox.setInputType(InputType.TYPE_CLASS_TEXT);
        typeBox.setSingleLine(true);
        Ui.styleField(typeBox);
        Button send = Ui.compactButton(this, "Send", Ui.STYLE_PRIMARY);
        send.setOnClickListener(v -> {
            String t = typeBox.getText().toString();
            if (!t.isEmpty()) {
                typeBox.setText("");
                try {
                    sendInput(new JSONObject().put("kind", "text").put("text", t));
                } catch (Exception ignored) {
                }
            }
        });
        typeRow.addView(typeBox, new LinearLayout.LayoutParams(0, Ui.dp(this, 44), 1f));
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(Ui.dp(this, 84), Ui.dp(this, 44));
        slp.setMarginStart(Ui.dp(this, 8));
        typeRow.addView(send, slp);
        LinearLayout.LayoutParams typeLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        typeLp.topMargin = Ui.dp(this, 8);
        box.addView(typeRow, typeLp);
        return box;
    }

    private LinearLayout buildScreenPanel() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        pcScreenView = new ImageView(this);
        pcScreenView.setScaleType(ImageView.ScaleType.FIT_CENTER);
        pcScreenView.setBackground(Ui.cardBackground(this));
        pcScreenView.setClipToOutline(true);
        pcScreenView.setContentDescription("PC screen preview. Tap to click on the PC.");
        pcScreenView.setOnTouchListener((v, ev) -> {
            if (ev.getAction() == MotionEvent.ACTION_UP && v.getWidth() > 0 && v.getHeight() > 0) {
                float nx = Math.max(0f, Math.min(1f, ev.getX() / v.getWidth()));
                float ny = Math.max(0f, Math.min(1f, ev.getY() / v.getHeight()));
                try {
                    sendInput(new JSONObject().put("kind", "abs").put("x", nx).put("y", ny));
                    sendInput(jsonClick("left"));
                } catch (Exception ignored) {
                }
            }
            return true;
        });
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f);
        box.addView(pcScreenView, lp);
        return box;
    }

    private LinearLayout buildDeckPanel() {
        ScrollView sv = new ScrollView(this);
        sv.setVerticalScrollBarEnabled(false);
        deckGrid = new GridLayout(this);
        deckGrid.setColumnCount(2);
        sv.addView(deckGrid);
        LinearLayout wrap = new LinearLayout(this);
        wrap.setOrientation(LinearLayout.VERTICAL);
        wrap.addView(sv, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.MATCH_PARENT));
        return wrap;
    }

    private boolean handlePadTouch(MotionEvent ev) {
        switch (ev.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                lastX = ev.getX();
                lastY = ev.getY();
                moved = false;
                return true;
            case MotionEvent.ACTION_POINTER_DOWN:
                if (ev.getPointerCount() == 2) {
                    moved = true;
                    sendInput(jsonClick("right"));
                }
                return true;
            case MotionEvent.ACTION_MOVE:
                float dx = (ev.getX() - lastX) * 1.9f;
                float dy = (ev.getY() - lastY) * 1.9f;
                lastX = ev.getX();
                lastY = ev.getY();
                if (Math.abs(dx) > 1f || Math.abs(dy) > 1f) {
                    moved = true;
                }
                if (ev.getPointerCount() >= 2) {
                    if (Math.abs(dy) >= 2f) {
                        try {
                            sendInput(new JSONObject().put("kind", "scroll").put("dy", Math.round(-dy * 4f)));
                        } catch (Exception ignored) {
                        }
                    }
                    return true;
                }
                accDx += Math.round(dx);
                accDy += Math.round(dy);
                long now = SystemClock.elapsedRealtime();
                if ((accDx != 0 || accDy != 0) && now - lastMoveSentAt >= 26) {
                    final int sx = accDx;
                    final int sy = accDy;
                    accDx = 0;
                    accDy = 0;
                    lastMoveSentAt = now;
                    try {
                        sendInput(new JSONObject().put("kind", "move").put("dx", sx).put("dy", sy));
                    } catch (Exception ignored) {
                    }
                }
                return true;
            case MotionEvent.ACTION_UP:
                if (!moved) {
                    sendInput(jsonClick("left"));
                }
                return true;
            default:
                return true;
        }
    }

    private JSONObject jsonClick(String btnName) {
        try {
            return new JSONObject().put("kind", "click").put("button", btnName).put("action", "click");
        } catch (Exception e) {
            return new JSONObject();
        }
    }

    private void sendKey(String key) {
        try {
            sendInput(new JSONObject().put("kind", "key").put("key", key).put("mods", new JSONArray()));
        } catch (Exception ignored) {
        }
    }

    private void sendInput(JSONObject payload) {
        io.execute(() -> {
            try {
                Api.postJson(cfg, "/api/remote/input", payload);
                runOnUiThread(() -> setHint(""));
            } catch (Exception e) {
                runOnUiThread(() -> setHint(e.getMessage()));
            }
        });
    }

    private void toggleGyro() {
        if (gyro == null) return;
        gyroOn = !gyroOn;
        if (gyroOn) {
            sensors.registerListener(this, gyro, SensorManager.SENSOR_DELAY_GAME);
            gyroBtn.setText("Stop Air Mouse");
        } else {
            sensors.unregisterListener(this);
            gyroBtn.setText("Air Mouse");
        }
        gyroBtn.setSelected(gyroOn);
    }

    @Override
    public void onSensorChanged(SensorEvent event) {
        if (!gyroOn || event.sensor.getType() != Sensor.TYPE_GYROSCOPE) return;
        int dx = Math.round(-event.values[2] * 18f);
        int dy = Math.round(-event.values[0] * 18f);
        if (Math.abs(dx) < 1 && Math.abs(dy) < 1) return;
        long now = SystemClock.elapsedRealtime();
        if (now - lastMoveSentAt < 28) return;
        lastMoveSentAt = now;
        try {
            sendInput(new JSONObject().put("kind", "move").put("dx", dx).put("dy", dy));
        } catch (Exception ignored) {
        }
    }

    @Override
    public void onAccuracyChanged(Sensor sensor, int accuracy) {}

    private void startVoiceDictation() {
        try {
            Intent intent = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);
            intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM);
            intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, Locale.getDefault());
            intent.putExtra(RecognizerIntent.EXTRA_PROMPT, "Speak to type on PC");
            startActivityForResult(intent, REQ_VOICE_DICTATE);
        } catch (Exception e) {
            Toast.makeText(this, "Speech recognizer unavailable", Toast.LENGTH_SHORT).show();
        }
    }

    @Override
    protected void onActivityResult(int req, int res, Intent data) {
        if (req == REQ_VOICE_DICTATE && res == RESULT_OK && data != null) {
            ArrayList<String> matches = data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
            if (matches != null && !matches.isEmpty()) {
                try {
                    sendInput(new JSONObject().put("kind", "text").put("text", matches.get(0) + " "));
                } catch (Exception ignored) {
                }
            }
        }
    }

    private void startScreenLoop() {
        pcScreenActive = true;
        new Thread(() -> {
            while (pcScreenActive && "screen".equals(curMode)) {
                try {
                    byte[] png = Api.downloadBytes(cfg, "/api/pc/screen.png?w=960");
                    Bitmap bmp = BitmapFactory.decodeByteArray(png, 0, png.length);
                    if (bmp != null) {
                        runOnUiThread(() -> pcScreenView.setImageBitmap(bmp));
                    }
                } catch (Exception e) {
                    runOnUiThread(() -> setHint(e.getMessage()));
                }
                SystemClock.sleep(550);
            }
        }, "fc-pc-screen").start();
    }

    private void loadDeckTiles() {
        io.execute(() -> {
            try {
                JSONObject res = new JSONObject(Api.get(cfg, "/api/deck"));
                JSONArray tiles = res.optJSONArray("tiles");
                runOnUiThread(() -> renderDeck(tiles));
            } catch (Exception ignored) {
            }
        });
    }

    private void renderDeck(JSONArray tiles) {
        deckGrid.removeAllViews();
        if (tiles == null) return;
        for (int i = 0; i < tiles.length(); i++) {
            JSONObject t = tiles.optJSONObject(i);
            if (t == null) continue;
            String id = t.optString("id", "");
            String label = t.optString("label", "Tile");
            Button b = Ui.button(this, label, Ui.STYLE_TILE);
            b.setPadding(Ui.dp(this, 8), Ui.dp(this, 8), Ui.dp(this, 8), Ui.dp(this, 8));
            b.setMaxLines(2);
            b.setOnClickListener(v -> io.execute(() -> {
                try {
                    Api.postJson(cfg, "/api/deck/press", new JSONObject().put("id", id));
                } catch (Exception e) {
                    runOnUiThread(() -> Toast.makeText(this, e.getMessage(), Toast.LENGTH_SHORT).show());
                }
            }));
            GridLayout.LayoutParams glp = new GridLayout.LayoutParams();
            glp.width = 0;
            glp.height = Ui.dp(this, 72);
            glp.columnSpec = GridLayout.spec(GridLayout.UNDEFINED, 1f);
            glp.setMargins(Ui.dp(this, 6), Ui.dp(this, 6), Ui.dp(this, 6), Ui.dp(this, 6));
            deckGrid.addView(b, glp);
        }
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if ("pad".equals(curMode)) {
            if (keyCode == KeyEvent.KEYCODE_VOLUME_UP) {
                sendKey("Right");
                return true;
            }
            if (keyCode == KeyEvent.KEYCODE_VOLUME_DOWN) {
                sendKey("Left");
                return true;
            }
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    protected void onDestroy() {
        pcScreenActive = false;
        gyroOn = false;
        if (sensors != null) sensors.unregisterListener(this);
        io.shutdownNow();
        super.onDestroy();
    }
}
