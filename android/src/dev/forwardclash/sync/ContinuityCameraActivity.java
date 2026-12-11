package dev.forwardclash.sync;

import android.Manifest;
import android.app.Activity;
import android.content.ContentValues;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.ColorMatrix;
import android.graphics.ColorMatrixColorFilter;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.media.ExifInterface;
import android.net.Uri;
import android.os.Bundle;
import android.provider.MediaStore;
import android.view.Gravity;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;

/** Captures a photo or enhanced document scan via phone camera and sends to PC clipboard/gallery. */
public class ContinuityCameraActivity extends Activity {
    private static final int REQ_PERM = 501;
    private static final int REQ_CAMERA = 502;

    private Config cfg;
    private String mode = "photo";
    private Uri pendingUri;
    private Bitmap rawBitmap;
    private Bitmap processedBitmap;
    private ImageView preview;
    private CheckBox enhanceToggle;
    private Button sendBtn;
    private TextView statusTxt;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        cfg = new Config(this);
        String extra = getIntent().getStringExtra("mode");
        if (extra != null && !extra.isEmpty()) {
            mode = extra;
        }
        setContentView(buildUi());

        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.CAMERA}, REQ_PERM);
        } else {
            launchCamera();
        }
    }

    private LinearLayout buildUi() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(0xFF0B0D10);
        int pad = dp(16);
        root.setPadding(pad, dp(20), pad, pad);

        TextView head = new TextView(this);
        head.setText("scan".equals(mode) ? "Scan Document" : "Continuity Camera");
        head.setTextColor(0xFFF1F3F5);
        head.setTextSize(20);
        head.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(head);

        statusTxt = new TextView(this);
        statusTxt.setText("Capture photo to send straight to PC clipboard.");
        statusTxt.setTextColor(0xFF8C95A6);
        statusTxt.setPadding(0, dp(4), 0, dp(12));
        root.addView(statusTxt);

        preview = new ImageView(this);
        preview.setBackgroundColor(0xFF13161C);
        preview.setScaleType(ImageView.ScaleType.FIT_CENTER);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1.0f);
        root.addView(preview, lp);

        enhanceToggle = new CheckBox(this);
        enhanceToggle.setText("High-contrast document scan filter");
        enhanceToggle.setTextColor(0xFFF1F3F5);
        enhanceToggle.setChecked("scan".equals(mode));
        enhanceToggle.setPadding(0, dp(10), 0, dp(6));
        enhanceToggle.setOnCheckedChangeListener((b, checked) -> updatePreview());
        root.addView(enhanceToggle);

        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER);

        Button retake = styledBtn("Retake", 0xFF1A1E26);
        retake.setOnClickListener(v -> launchCamera());
        row.addView(retake, new LinearLayout.LayoutParams(0, dp(46), 1f));

        sendBtn = styledBtn("Send to PC", 0xFF2563EB);
        sendBtn.setEnabled(false);
        sendBtn.setOnClickListener(v -> uploadCapture());
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, dp(46), 1.4f);
        slp.setMarginStart(dp(10));
        row.addView(sendBtn, slp);

        root.addView(row);
        return root;
    }

    private Button styledBtn(String label, int color) {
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

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] perms, int[] results) {
        if (requestCode == REQ_PERM && results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) {
            launchCamera();
        } else {
            Toast.makeText(this, "Camera permission needed", Toast.LENGTH_SHORT).show();
            finish();
        }
    }

    private void launchCamera() {
        ContentValues cv = new ContentValues();
        cv.put(MediaStore.MediaColumns.DISPLAY_NAME, "fc-cam-" + System.currentTimeMillis() + ".jpg");
        cv.put(MediaStore.MediaColumns.MIME_TYPE, "image/jpeg");
        cv.put(MediaStore.MediaColumns.RELATIVE_PATH, "Pictures/ForwardClash");
        pendingUri = getContentResolver().insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, cv);
        if (pendingUri == null) {
            Toast.makeText(this, "Could not allocate photo URI", Toast.LENGTH_SHORT).show();
            finish();
            return;
        }
        Intent cap = new Intent(MediaStore.ACTION_IMAGE_CAPTURE);
        cap.putExtra(MediaStore.EXTRA_OUTPUT, pendingUri);
        startActivityForResult(cap, REQ_CAMERA);
    }

    @Override
    protected void onActivityResult(int reqCode, int resCode, Intent data) {
        if (reqCode != REQ_CAMERA) {
            return;
        }
        if (resCode != RESULT_OK || pendingUri == null) {
            if (pendingUri != null) {
                try {
                    getContentResolver().delete(pendingUri, null, null);
                } catch (Exception ignored) {
                }
            }
            if (rawBitmap == null) {
                finish();
            }
            return;
        }
        try {
            BitmapFactory.Options opts = new BitmapFactory.Options();
            opts.inSampleSize = 2;
            try (InputStream in = getContentResolver().openInputStream(pendingUri)) {
                rawBitmap = BitmapFactory.decodeStream(in, null, opts);
            }
            if (rawBitmap != null) {
                rawBitmap = fixOrientation(pendingUri, rawBitmap);
            }
            updatePreview();
            sendBtn.setEnabled(rawBitmap != null);
        } catch (Exception e) {
            statusTxt.setText("Error reading photo: " + e.getMessage());
        }
    }

    private Bitmap fixOrientation(Uri uri, Bitmap bmp) {
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) return bmp;
            ExifInterface exif = new ExifInterface(in);
            int ori = exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
            int deg = ori == ExifInterface.ORIENTATION_ROTATE_90 ? 90
                    : ori == ExifInterface.ORIENTATION_ROTATE_180 ? 180
                    : ori == ExifInterface.ORIENTATION_ROTATE_270 ? 270 : 0;
            if (deg == 0) return bmp;
            Matrix m = new Matrix();
            m.postRotate(deg);
            return Bitmap.createBitmap(bmp, 0, 0, bmp.getWidth(), bmp.getHeight(), m, true);
        } catch (Exception e) {
            return bmp;
        }
    }

    private void updatePreview() {
        if (rawBitmap == null) return;
        if (!enhanceToggle.isChecked()) {
            processedBitmap = rawBitmap;
            preview.setImageBitmap(processedBitmap);
            return;
        }
        Bitmap out = Bitmap.createBitmap(rawBitmap.getWidth(), rawBitmap.getHeight(), Bitmap.Config.ARGB_8888);
        Canvas c = new Canvas(out);
        Paint p = new Paint();
        ColorMatrix cm = new ColorMatrix();
        cm.setSaturation(0f);
        float contrast = 1.65f;
        float shift = (-0.5f * contrast + 0.5f) * 255f;
        ColorMatrix hi = new ColorMatrix(new float[]{
                contrast, 0, 0, 0, shift,
                0, contrast, 0, 0, shift,
                0, 0, contrast, 0, shift,
                0, 0, 0, 1, 0
        });
        cm.postConcat(hi);
        p.setColorFilter(new ColorMatrixColorFilter(cm));
        c.drawBitmap(rawBitmap, 0, 0, p);
        processedBitmap = out;
        preview.setImageBitmap(processedBitmap);
    }

    private void uploadCapture() {
        if (processedBitmap == null) return;
        sendBtn.setEnabled(false);
        statusTxt.setText("Sending to PC...");
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        processedBitmap.compress(Bitmap.CompressFormat.JPEG, 90, out);
        byte[] bytes = out.toByteArray();
        new Thread(() -> {
            try {
                String path = "/api/camera/upload?mode=" + Uri.encode(mode)
                        + "&name=" + Uri.encode("cam-" + System.currentTimeMillis() + ".jpg")
                        + "&clip=1";
                Api.postBytes(cfg, path, bytes, "image/jpeg");
                runOnUiThread(() -> {
                    Toast.makeText(this, "Sent to PC clipboard", Toast.LENGTH_SHORT).show();
                    finish();
                });
            } catch (Exception e) {
                runOnUiThread(() -> {
                    sendBtn.setEnabled(true);
                    statusTxt.setText("Send failed: " + e.getMessage());
                });
            }
        }).start();
    }

    private int dp(int n) {
        return Math.round(n * getResources().getDisplayMetrics().density);
    }
}
