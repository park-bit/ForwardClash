package dev.forwardclash.sync;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.graphics.SurfaceTexture;
import android.graphics.YuvImage;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.media.Image;
import android.media.ImageReader;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.Surface;
import android.view.TextureView;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Streams phone camera frames over LAN to ForwardClash PC webcam preview window. */
public class WebcamActivity extends Activity {
    private static final int REQ_CAM = 701;
    private static volatile WebcamActivity active;

    private Config cfg;
    private TextureView textureView;
    private CameraDevice camDev;
    private CameraCaptureSession session;
    private ImageReader reader;
    private HandlerThread camThread;
    private Handler camHandler;
    private final ExecutorService uploader = Executors.newSingleThreadExecutor();
    private boolean useFront = false;
    private volatile boolean busySending = false;
    private long lastFrameAt = 0;

    static void stopActive() {
        WebcamActivity a = active;
        if (a != null) {
            a.runOnUiThread(a::finish);
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        active = this;
        cfg = new Config(this);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(0xFF0B0D10);
        int pad = dp(14);
        root.setPadding(pad, dp(16), pad, pad);

        TextView head = new TextView(this);
        head.setText("Phone Webcam Stream (Live to PC)");
        head.setTextColor(0xFFF1F3F5);
        head.setTextSize(17);
        head.setPadding(0, 0, 0, dp(8));
        root.addView(head);

        textureView = new TextureView(this);
        root.addView(textureView, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1.0f));

        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER);
        bar.setPadding(0, dp(10), 0, 0);

        Button flip = new Button(this);
        flip.setText("Switch Lens");
        flip.setAllCaps(false);
        flip.setBackgroundColor(0xFF1A1E26);
        flip.setTextColor(0xFFF1F3F5);
        flip.setOnClickListener(v -> {
            useFront = !useFront;
            closeCamera();
            openCamera();
        });
        bar.addView(flip, new LinearLayout.LayoutParams(0, dp(44), 1f));

        Button stop = new Button(this);
        stop.setText("Stop Webcam");
        stop.setAllCaps(false);
        stop.setBackgroundColor(0xFFEF4444);
        stop.setTextColor(0xFFFFFFFF);
        stop.setOnClickListener(v -> finish());
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, dp(44), 1f);
        slp.setMarginStart(dp(10));
        bar.addView(stop, slp);

        root.addView(bar);
        setContentView(root);

        camThread = new HandlerThread("fc-webcam");
        camThread.start();
        camHandler = new Handler(camThread.getLooper());

        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.CAMERA}, REQ_CAM);
        } else {
            initSurface();
        }
    }

    private void initSurface() {
        if (textureView.isAvailable()) {
            openCamera();
        } else {
            textureView.setSurfaceTextureListener(new TextureView.SurfaceTextureListener() {
                @Override
                public void onSurfaceTextureAvailable(SurfaceTexture st, int w, int h) {
                    openCamera();
                }
                @Override public void onSurfaceTextureSizeChanged(SurfaceTexture st, int w, int h) {}
                @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture st) { return true; }
                @Override public void onSurfaceTextureUpdated(SurfaceTexture st) {}
            });
        }
    }

    @Override
    public void onRequestPermissionsResult(int req, String[] perms, int[] res) {
        if (req == REQ_CAM && res.length > 0 && res[0] == PackageManager.PERMISSION_GRANTED) {
            initSurface();
        } else {
            Toast.makeText(this, "Camera permission needed", Toast.LENGTH_SHORT).show();
            finish();
        }
    }

    private void openCamera() {
        try {
            CameraManager cm = (CameraManager) getSystemService(Context.CAMERA_SERVICE);
            String chosen = null;
            int wantFacing = useFront ? CameraCharacteristics.LENS_FACING_FRONT : CameraCharacteristics.LENS_FACING_BACK;
            for (String id : cm.getCameraIdList()) {
                CameraCharacteristics cc = cm.getCameraCharacteristics(id);
                Integer facing = cc.get(CameraCharacteristics.LENS_FACING);
                if (facing != null && facing == wantFacing) {
                    chosen = id;
                    break;
                }
            }
            if (chosen == null && cm.getCameraIdList().length > 0) {
                chosen = cm.getCameraIdList()[0];
            }
            if (chosen == null) return;

            reader = ImageReader.newInstance(640, 480, ImageFormat.YUV_420_888, 2);
            reader.setOnImageAvailableListener(this::onFrameAvailable, camHandler);

            if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
                return;
            }
            cm.openCamera(chosen, new CameraDevice.StateCallback() {
                @Override
                public void onOpened(CameraDevice camera) {
                    camDev = camera;
                    startPreviewSession();
                }
                @Override public void onDisconnected(CameraDevice camera) { closeCamera(); }
                @Override public void onError(CameraDevice camera, int err) { closeCamera(); }
            }, camHandler);
        } catch (Exception ignored) {
        }
    }

    @SuppressWarnings("deprecation")
    private void startPreviewSession() {
        try {
            SurfaceTexture st = textureView.getSurfaceTexture();
            if (st == null || camDev == null || reader == null) return;
            st.setDefaultBufferSize(640, 480);
            Surface previewSurface = new Surface(st);
            CaptureRequest.Builder req = camDev.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            req.addTarget(previewSurface);
            req.addTarget(reader.getSurface());
            camDev.createCaptureSession(Arrays.asList(previewSurface, reader.getSurface()),
                    new CameraCaptureSession.StateCallback() {
                        @Override
                        public void onConfigured(CameraCaptureSession s) {
                            session = s;
                            try {
                                req.set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO);
                                s.setRepeatingRequest(req.build(), null, camHandler);
                            } catch (Exception ignored) {
                            }
                        }
                        @Override public void onConfigureFailed(CameraCaptureSession s) {}
                    }, camHandler);
        } catch (Exception ignored) {
        }
    }

    private void onFrameAvailable(ImageReader r) {
        try (Image img = r.acquireLatestImage()) {
            if (img == null) return;
            long now = SystemClock.elapsedRealtime();
            if (busySending || now - lastFrameAt < 90) {
                return;
            }
            lastFrameAt = now;
            byte[] jpeg = yuvToJpeg(img);
            if (jpeg != null) {
                busySending = true;
                uploader.execute(() -> {
                    try {
                        Api.postBytes(cfg, "/api/webcam/frame", jpeg, "image/jpeg");
                    } catch (Exception ignored) {
                    } finally {
                        busySending = false;
                    }
                });
            }
        } catch (Exception ignored) {
        }
    }

    private static byte[] yuvToJpeg(Image image) {
        try {
            Image.Plane[] planes = image.getPlanes();
            ByteBuffer yBuf = planes[0].getBuffer();
            ByteBuffer uBuf = planes[1].getBuffer();
            ByteBuffer vBuf = planes[2].getBuffer();
            int ySize = yBuf.remaining();
            int uSize = uBuf.remaining();
            int vSize = vBuf.remaining();
            byte[] nv21 = new byte[ySize + uSize + vSize];
            yBuf.get(nv21, 0, ySize);
            vBuf.get(nv21, ySize, vSize);
            uBuf.get(nv21, ySize + vSize, uSize);
            YuvImage yuv = new YuvImage(nv21, ImageFormat.NV21, image.getWidth(), image.getHeight(), null);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            yuv.compressToJpeg(new Rect(0, 0, image.getWidth(), image.getHeight()), 72, out);
            return out.toByteArray();
        } catch (Exception e) {
            return null;
        }
    }

    private void closeCamera() {
        if (session != null) {
            try { session.close(); } catch (Exception ignored) {}
            session = null;
        }
        if (camDev != null) {
            try { camDev.close(); } catch (Exception ignored) {}
            camDev = null;
        }
        if (reader != null) {
            try { reader.close(); } catch (Exception ignored) {}
            reader = null;
        }
    }

    @Override
    protected void onDestroy() {
        if (active == this) active = null;
        closeCamera();
        uploader.shutdownNow();
        if (camThread != null) camThread.quitSafely();
        super.onDestroy();
    }

    private int dp(int n) {
        return Math.round(n * getResources().getDisplayMetrics().density);
    }
}
