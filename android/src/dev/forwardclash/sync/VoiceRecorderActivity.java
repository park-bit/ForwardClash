package dev.forwardclash.sync;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.media.MediaRecorder;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.util.Locale;

/** Records a high-quality voice note on the phone and uploads directly to PC inbox. */
public class VoiceRecorderActivity extends Activity {
    private static final int REQ_MIC = 601;

    private Config cfg;
    private MediaRecorder recorder;
    private File outFile;
    private long startedAt;
    private boolean recording = false;
    private final Handler timer = new Handler(Looper.getMainLooper());
    private TextView clockTxt;
    private TextView stateTxt;
    private Button recordBtn;

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            if (!recording) return;
            long ms = SystemClock.elapsedRealtime() - startedAt;
            long s = ms / 1000L;
            clockTxt.setText(String.format(Locale.US, "%02d:%02d", s / 60, s % 60));
            timer.postDelayed(this, 250);
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Ui.styleWindow(this);
        cfg = new Config(this);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Ui.BASE);
        root.setPadding(Ui.dp(this, 16), Ui.dp(this, 24), Ui.dp(this, 16), Ui.dp(this, 24));

        TextView title = Ui.title(this, "Voice Recorder");
        root.addView(title);

        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(Ui.cardBackground(this));
        int cardPad = Ui.dp(this, 16);
        card.setPadding(cardPad, cardPad, cardPad, cardPad);
        LinearLayout.LayoutParams cardParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        cardParams.topMargin = Ui.dp(this, 16);
        root.addView(card, cardParams);

        clockTxt = new TextView(this);
        clockTxt.setText("00:00");
        clockTxt.setTextColor(Ui.TEXT);
        clockTxt.setTextSize(24f);
        clockTxt.setTypeface(Ui.weight(600));
        clockTxt.setFontFeatureSettings("tnum");
        clockTxt.setGravity(Gravity.CENTER);
        clockTxt.setPadding(0, Ui.dp(this, 4), 0, Ui.dp(this, 4));
        card.addView(clockTxt);

        stateTxt = Ui.body(this, "Tap Start Recording to send an M4A voice note to your PC.");
        stateTxt.setTextColor(Ui.TEXT_SECONDARY);
        stateTxt.setGravity(Gravity.CENTER);
        stateTxt.setPadding(0, Ui.dp(this, 8), 0, Ui.dp(this, 24));
        stateTxt.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        card.addView(stateTxt);

        recordBtn = Ui.button(this, "Start Recording", Ui.STYLE_PRIMARY);
        recordBtn.setPadding(Ui.dp(this, 16), Ui.dp(this, 12), Ui.dp(this, 16), Ui.dp(this, 12));
        recordBtn.setOnClickListener(v -> toggleRecord());
        card.addView(recordBtn, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(this, 48)));

        setContentView(root);

        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, REQ_MIC);
        } else {
            startRec();
        }
    }

    @Override
    public void onRequestPermissionsResult(int req, String[] perms, int[] res) {
        if (req == REQ_MIC && res.length > 0 && res[0] == PackageManager.PERMISSION_GRANTED) {
            startRec();
        } else {
            Toast.makeText(this, "Microphone permission needed", Toast.LENGTH_SHORT).show();
            finish();
        }
    }

    private void toggleRecord() {
        if (recording) {
            stopAndUpload();
        } else {
            startRec();
        }
    }

    @SuppressWarnings("deprecation")
    private void startRec() {
        try {
            outFile = new File(getCacheDir(), "voice-" + System.currentTimeMillis() + ".m4a");
            recorder = new MediaRecorder();
            recorder.setAudioSource(MediaRecorder.AudioSource.MIC);
            recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4);
            recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC);
            recorder.setAudioEncodingBitRate(128000);
            recorder.setAudioSamplingRate(44100);
            recorder.setOutputFile(outFile.getAbsolutePath());
            recorder.prepare();
            recorder.start();
            startedAt = SystemClock.elapsedRealtime();
            recording = true;
            recordBtn.setText("Stop & Send to PC");
            Ui.setButtonKind(recordBtn, Ui.STYLE_DANGER);
            stateTxt.setTextColor(Ui.WARN);
            stateTxt.setText("Recording audio...");
            timer.post(tick);
        } catch (Exception e) {
            stateTxt.setTextColor(Ui.DANGER);
            stateTxt.setText("Cannot start mic: " + e.getMessage());
        }
    }

    private void stopAndUpload() {
        recording = false;
        timer.removeCallbacks(tick);
        long durMs = SystemClock.elapsedRealtime() - startedAt;
        if (recorder != null) {
            try {
                recorder.stop();
            } catch (Exception ignored) {
            }
            recorder.release();
            recorder = null;
        }
        recordBtn.setEnabled(false);
        stateTxt.setTextColor(Ui.TEXT_SECONDARY);
        stateTxt.setText("Uploading voice note...");
        new Thread(() -> {
            try (FileInputStream in = new FileInputStream(outFile);
                 ByteArrayOutputStream baos = new ByteArrayOutputStream()) {
                Api.copy(in, baos);
                byte[] bytes = baos.toByteArray();
                String path = "/api/voice/upload?durationMs=" + durMs
                        + "&name=" + Uri.encode(outFile.getName());
                Api.postBytes(cfg, path, bytes, "audio/mp4");
                runOnUiThread(() -> {
                    Toast.makeText(this, "Voice note sent to PC", Toast.LENGTH_SHORT).show();
                    finish();
                });
            } catch (Exception e) {
                runOnUiThread(() -> {
                    recordBtn.setEnabled(true);
                    Ui.setButtonKind(recordBtn, Ui.STYLE_PRIMARY);
                    recordBtn.setText("Retry Upload");
                    stateTxt.setTextColor(Ui.DANGER);
                    stateTxt.setText("Upload failed: " + e.getMessage());
                });
            }
        }).start();
    }

    @Override
    protected void onDestroy() {
        recording = false;
        timer.removeCallbacks(tick);
        if (recorder != null) {
            try {
                recorder.release();
            } catch (Exception ignored) {
            }
        }
        super.onDestroy();
    }
}
