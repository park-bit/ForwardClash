package dev.forwardclash.sync;

import android.app.Activity;
import android.content.Context;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.media.AudioAttributes;
import android.media.Ringtone;
import android.media.RingtoneManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Full-screen loud Find My Phone alarm screen, even when phone ringer is muted. */
public class RingActivity extends Activity {
    private static volatile RingActivity active;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private Ringtone ringtone;
    private Runnable autoStop;

    static void stopActive() {
        RingActivity a = active;
        if (a != null) {
            a.runOnUiThread(a::finish);
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        active = this;
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true);
            setTurnScreenOn(true);
        }
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setBackgroundColor(0xFF0B0D10);
        int pad = dp(24);
        root.setPadding(pad, pad, pad, pad);

        TextView title = new TextView(this);
        title.setText("Find My Phone");
        title.setTextColor(0xFFF1F3F5);
        title.setTextSize(26);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setGravity(Gravity.CENTER);
        root.addView(title);

        TextView sub = new TextView(this);
        sub.setText("ForwardClash PC is ringing this phone.");
        sub.setTextColor(0xFF8C95A6);
        sub.setTextSize(14);
        sub.setGravity(Gravity.CENTER);
        sub.setPadding(0, dp(8), 0, dp(24));
        root.addView(sub);

        Button stop = new Button(this);
        stop.setText("Stop Ringing");
        stop.setAllCaps(false);
        stop.setTextColor(0xFFFFFFFF);
        stop.setTextSize(16);
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(0xFFEF4444);
        bg.setCornerRadius(dp(10));
        stop.setBackground(bg);
        stop.setPadding(dp(28), dp(14), dp(28), dp(14));
        stop.setOnClickListener(v -> finish());
        root.addView(stop);

        setContentView(root);

        try {
            Uri uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM);
            if (uri == null) {
                uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE);
            }
            ringtone = RingtoneManager.getRingtone(this, uri);
            if (ringtone != null) {
                ringtone.setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ALARM)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build());
                if (Build.VERSION.SDK_INT >= 28) {
                    ringtone.setLooping(true);
                }
                ringtone.play();
            }
        } catch (Exception ignored) {
        }

        long durationMs = getIntent().getLongExtra("durationMs", 12000L);
        autoStop = this::finish;
        handler.postDelayed(autoStop, Math.max(3000L, Math.min(durationMs, 30000L)));
    }

    @Override
    protected void onDestroy() {
        if (active == this) {
            active = null;
        }
        if (autoStop != null) {
            handler.removeCallbacks(autoStop);
        }
        if (ringtone != null) {
            try {
                ringtone.stop();
            } catch (Exception ignored) {
            }
        }
        super.onDestroy();
    }

    private int dp(int n) {
        return Math.round(n * getResources().getDisplayMetrics().density);
    }
}
