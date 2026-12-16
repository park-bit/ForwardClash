package dev.forwardclash.sync;

import android.app.Activity;
import android.media.AudioAttributes;
import android.media.Ringtone;
import android.media.RingtoneManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.ViewGroup;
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
        Ui.styleWindow(this);
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true);
            setTurnScreenOn(true);
        }
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setBackgroundColor(Ui.BASE);
        int pad = Ui.dp(this, 24);
        root.setPadding(pad, pad, pad, pad);

        TextView title = Ui.title(this, "Find My Phone");
        title.setGravity(Gravity.CENTER);
        root.addView(title);

        TextView sub = Ui.body(this, "ForwardClash PC is ringing this phone.");
        sub.setTextColor(Ui.TEXT_SECONDARY);
        sub.setGravity(Gravity.CENTER);
        sub.setPadding(0, Ui.dp(this, 8), 0, Ui.dp(this, 24));
        root.addView(sub);

        Button stop = Ui.button(this, "Stop Ringing", Ui.STYLE_DANGER);
        stop.setPadding(Ui.dp(this, 24), Ui.dp(this, 12), Ui.dp(this, 24), Ui.dp(this, 12));
        stop.setOnClickListener(v -> finish());
        LinearLayout.LayoutParams stopParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(this, 48));
        root.addView(stop, stopParams);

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
}
