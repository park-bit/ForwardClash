package dev.forwardclash.sync;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.media.MediaRecorder;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.Gravity;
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
        cfg = new Config(this);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setBackgroundColor(0xFF0B0D10);
        int pad = dp(24);
        root.setPadding(pad, pad, pad, pad);

        TextView title = new TextView(this);
        title.setText("Voice Recorder");
        title.setTextColor(0xFFF1F3F5);
        title.setTextSize(22);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(title);

        clockTxt = new TextView(this);
        clockTxt.setText("00:00");
        clockTxt.setTextColor(0xFFF1F3F5);
        clockTxt.setTextSize(42);
        clockTxt.setPadding(0, dp(22), 0, dp(10));
        root.addView(clockTxt);

        stateTxt = new TextView(this);
        stateTxt.setText("Tap Start Recording to send an M4A voice note to your PC.");
        stateTxt.setTextColor(0xFF8C95A6);
        stateTxt.setGravity(Gravity.CENTER);
        stateTxt.setPadding(0, 0, 0, dp(24));
        root.addView(stateTxt);

        recordBtn = new Button(this);
        recordBtn.setText("Start Recording");
        recordBtn.setAllCaps(false);
        recordBtn.setTextColor(0xFFFFFFFF);
        recordBtn.setPadding(dp(28), dp(14), dp(28), dp(14));
        styleButton(recordBtn, 0xFF2563EB);
        recordBtn.setOnClickListener(v -> toggleRecord());
        root.addView(recordBtn);

        setContentView(root);

        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, REQ_MIC);
        } else {
            startRec();
        }
    }

    private void styleButton(Button b, int color) {
        GradientDrawable gd = new GradientDrawable();
        gd.setColor(color);
        gd.setCornerRadius(dp(10));
        b.setBackground(gd);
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
            styleButton(recordBtn, 0xFFEF4444);
            stateTxt.setText("Recording audio...");
            timer.post(tick);
        } catch (Exception e) {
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
                    styleButton(recordBtn, 0xFF2563EB);
                    recordBtn.setText("Retry Upload");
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

    private int dp(int n) {
        return Math.round(n * getResources().getDisplayMetrics().density);
    }
}
