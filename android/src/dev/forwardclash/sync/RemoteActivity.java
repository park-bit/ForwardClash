package dev.forwardclash.sync;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.os.Bundle;
import android.os.SystemClock;
import android.speech.RecognizerIntent;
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
    private TextView hintBanner;

    private float lastX, lastY;
    private boolean moved;
    private long lastMoveSentAt = 0;
    private int accDx = 0, accDy = 0;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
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
        root.setBackgroundColor(0xFF0B0D10);
        int pad = dp(12);
        root.setPadding(pad, dp(16), pad, pad);

        LinearLayout nav = new LinearLayout(this);
        nav.setOrientation(LinearLayout.HORIZONTAL);
        nav.addView(tabBtn("Touchpad", "pad"), new LinearLayout.LayoutParams(0, dp(40), 1f));
        nav.addView(tabBtn("PC Screen", "screen"), gapLp());
        nav.addView(tabBtn("Deck", "deck"), gapLp());
        root.addView(nav);

        hintBanner = new TextView(this);
        hintBanner.setTextColor(0xFFF59E0B);
        hintBanner.setTextSize(12);
        hintBanner.setPadding(0, dp(6), 0, dp(4));
        root.addView(hintBanner);

        FrameLayout holder = new FrameLayout(this);
        panelPad = buildTouchpadPanel();
        panelScreen = buildScreenPanel();
        panelDeck = buildDeckPanel();
        panelScreen.setVisibility(View.GONE);
        panelDeck.setVisibility(View.GONE);
        holder.addView(panelPad);
        holder.addView(panelScreen);
        holder.addView(panelDeck);
        root.addView(holder, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        return root;
    }

    private LinearLayout.LayoutParams gapLp() {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, dp(40), 1f);
        lp.setMarginStart(dp(6));
        return lp;
    }

    private Button tabBtn(String title, String mode) {
        Button b = btn(title, 0xFF1A1E26);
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
        });
        return b;
    }

    private LinearLayout buildTouchpadPanel() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);

        TextView pad = new TextView(this);
        pad.setText("Touchpad\nDrag to move · Tap = Left click · 2-finger tap = Right click");
        pad.setTextColor(0xFF8C95A6);
        pad.setGravity(Gravity.CENTER);
        GradientDrawable gd = new GradientDrawable();
        gd.setColor(0xFF13161C);
        gd.setStroke(dp(1), 0xFF262B36);
        gd.setCornerRadius(dp(10));
        pad.setBackground(gd);
        pad.setOnTouchListener((v, ev) -> handlePadTouch(ev));
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f);
        plp.topMargin = dp(8);
        box.addView(pad, plp);

        LinearLayout clicks = new LinearLayout(this);
        clicks.setPadding(0, dp(8), 0, dp(6));
        Button l = btn("Left", 0xFF1A1E26);
        l.setOnClickListener(v -> sendInput(jsonClick("left")));
        Button m = btn("Mid", 0xFF1A1E26);
        m.setOnClickListener(v -> sendInput(jsonClick("middle")));
        Button r = btn("Right", 0xFF1A1E26);
        r.setOnClickListener(v -> sendInput(jsonClick("right")));
        gyroBtn = btn(gyro == null ? "No Gyro" : "Air Mouse", 0xFF1A1E26);
        gyroBtn.setEnabled(gyro != null);
        gyroBtn.setOnClickListener(v -> toggleGyro());
        clicks.addView(l, new LinearLayout.LayoutParams(0, dp(42), 1f));
        clicks.addView(m, gapLp());
        clicks.addView(r, gapLp());
        clicks.addView(gyroBtn, gapLp());
        box.addView(clicks);

        LinearLayout pres = new LinearLayout(this);
        pres.setPadding(0, 0, 0, dp(6));
        Button prev = btn("Prev Slide", 0xFF1A1E26);
        prev.setOnClickListener(v -> sendKey("Left"));
        Button next = btn("Next Slide", 0xFF2563EB);
        next.setOnClickListener(v -> sendKey("Right"));
        Button f5 = btn("F5", 0xFF1A1E26);
        f5.setOnClickListener(v -> sendKey("F5"));
        Button dictate = btn("Voice Type", 0xFF1A1E26);
        dictate.setOnClickListener(v -> startVoiceDictation());
        pres.addView(prev, new LinearLayout.LayoutParams(0, dp(42), 1f));
        pres.addView(next, gapLp());
        pres.addView(f5, gapLp());
        pres.addView(dictate, gapLp());
        box.addView(pres);

        LinearLayout typeRow = new LinearLayout(this);
        EditText typeBox = new EditText(this);
        typeBox.setHint("Type into PC...");
        typeBox.setTextColor(0xFFF1F3F5);
        typeBox.setHintTextColor(0xFF8C95A6);
        Button send = btn("Send", 0xFF2563EB);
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
        typeRow.addView(typeBox, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(dp(84), dp(42));
        slp.setMarginStart(dp(6));
        typeRow.addView(send, slp);
        box.addView(typeRow);
        return box;
    }

    private LinearLayout buildScreenPanel() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        pcScreenView = new ImageView(this);
        pcScreenView.setScaleType(ImageView.ScaleType.FIT_CENTER);
        pcScreenView.setBackgroundColor(0xFF13161C);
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
        lp.topMargin = dp(8);
        box.addView(pcScreenView, lp);
        return box;
    }

    private LinearLayout buildDeckPanel() {
        ScrollView sv = new ScrollView(this);
        deckGrid = new GridLayout(this);
        deckGrid.setColumnCount(2);
        sv.addView(deckGrid);
        LinearLayout wrap = new LinearLayout(this);
        wrap.setOrientation(LinearLayout.VERTICAL);
        wrap.setPadding(0, dp(8), 0, 0);
        wrap.addView(sv, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.MATCH_PARENT));
        return wrap;
    }

    private Button btn(String label, int color) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setTextColor(0xFFFFFFFF);
        GradientDrawable gd = new GradientDrawable();
        gd.setColor(color);
        gd.setCornerRadius(dp(8));
        b.setBackground(gd);
        return b;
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
                runOnUiThread(() -> hintBanner.setText(""));
            } catch (Exception e) {
                runOnUiThread(() -> hintBanner.setText(e.getMessage()));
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
                    runOnUiThread(() -> hintBanner.setText(e.getMessage()));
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
            Button b = btn(label, 0xFF13161C);
            b.setTypeface(Typeface.DEFAULT_BOLD);
            b.setOnClickListener(v -> io.execute(() -> {
                try {
                    Api.postJson(cfg, "/api/deck/press", new JSONObject().put("id", id));
                } catch (Exception e) {
                    runOnUiThread(() -> Toast.makeText(this, e.getMessage(), Toast.LENGTH_SHORT).show());
                }
            }));
            GridLayout.LayoutParams glp = new GridLayout.LayoutParams();
            glp.width = 0;
            glp.height = dp(68);
            glp.columnSpec = GridLayout.spec(GridLayout.UNDEFINED, 1f);
            glp.setMargins(dp(4), dp(4), dp(4), dp(4));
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

    private int dp(int n) {
        return Math.round(n * getResources().getDisplayMetrics().density);
    }
}
