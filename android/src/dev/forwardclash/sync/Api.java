package dev.forwardclash.sync;

import android.net.Uri;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;

import org.json.JSONObject;

/** The few HTTP calls the companion app needs against the ForwardClash PC server. */
final class Api {
    private static final int TIMEOUT = 8000;

    private Api() {
    }

    private static HttpURLConnection open(Config cfg, String path, String method) throws IOException {
        HttpURLConnection conn = (HttpURLConnection) new URL(cfg.base() + path).openConnection();
        conn.setConnectTimeout(TIMEOUT);
        conn.setReadTimeout(TIMEOUT);
        conn.setRequestMethod(method);
        conn.setUseCaches(false);
        conn.setRequestProperty("X-Token", cfg.token());
        conn.setRequestProperty("X-Device-Name", Config.deviceName());
        return conn;
    }

    static String get(Config cfg, String path) throws IOException {
        HttpURLConnection conn = open(cfg, path, "GET");
        try {
            int code = conn.getResponseCode();
            if (code != 200) {
                throw new IOException("HTTP " + code);
            }
            return read(conn.getInputStream());
        } finally {
            conn.disconnect();
        }
    }

    static void postText(Config cfg, String text) throws IOException {
        try {
            byte[] body = new JSONObject().put("text", text).toString().getBytes(StandardCharsets.UTF_8);
            post(cfg, "/api/clip", body, "application/json");
        } catch (org.json.JSONException e) {
            throw new IOException("could not encode text", e);
        }
    }

    static String postImage(Config cfg, byte[] png) throws IOException {
        return post(cfg, "/api/clip/image", png, "image/png");
    }

    static void postMirror(Config cfg) throws IOException {
        HttpURLConnection conn = open(cfg, "/api/mirror", "POST");
        try {
            byte[] body = "{}".getBytes(StandardCharsets.UTF_8);
            conn.setConnectTimeout(10000);
            conn.setReadTimeout(15000);
            conn.setDoOutput(true);
            conn.setFixedLengthStreamingMode(body.length);
            conn.setRequestProperty("Content-Type", "application/json");
            try (OutputStream out = conn.getOutputStream()) {
                out.write(body);
            }
            int code = conn.getResponseCode();
            if (code != 200) {
                InputStream err = conn.getErrorStream();
                String msg = "HTTP " + code;
                if (err != null) {
                    try {
                        String raw = read(err);
                        String parsed = new JSONObject(raw).optString("error", "");
                        if (!parsed.isEmpty()) {
                            msg = parsed;
                        }
                    } catch (Exception ignored) {
                    }
                }
                throw new IOException(msg);
            }
        } finally {
            conn.disconnect();
        }
    }

    /** Streams a file of known length to the PC's received folder. */
    static void postFile(Config cfg, String name, InputStream in, long length, String type) throws IOException {
        HttpURLConnection conn = open(cfg, "/api/upload?name=" + Uri.encode(name), "POST");
        try {
            conn.setReadTimeout(60000);
            conn.setDoOutput(true);
            conn.setFixedLengthStreamingMode(length);
            conn.setRequestProperty("Content-Type", type);
            OutputStream out = conn.getOutputStream();
            copy(in, out);
            out.close();
            int code = conn.getResponseCode();
            if (code != 200) {
                throw new IOException("HTTP " + code);
            }
        } finally {
            conn.disconnect();
        }
    }

    static void download(Config cfg, String path, OutputStream out) throws IOException {
        HttpURLConnection conn = open(cfg, path, "GET");
        try {
            conn.setReadTimeout(30000);
            int code = conn.getResponseCode();
            if (code != 200) {
                throw new IOException("HTTP " + code);
            }
            copy(conn.getInputStream(), out);
        } finally {
            conn.disconnect();
        }
    }

    private static String post(Config cfg, String path, byte[] body, String type) throws IOException {
        HttpURLConnection conn = open(cfg, path, "POST");
        try {
            conn.setConnectTimeout(10000);
            conn.setReadTimeout(30000);
            conn.setDoOutput(true);
            conn.setFixedLengthStreamingMode(body.length);
            conn.setRequestProperty("Content-Type", type);
            OutputStream out = conn.getOutputStream();
            out.write(body);
            out.close();
            int code = conn.getResponseCode();
            if (code != 200) {
                throw new IOException("HTTP " + code);
            }
            return read(conn.getInputStream());
        } finally {
            conn.disconnect();
        }
    }

    private static String read(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        copy(in, out);
        return out.toString("UTF-8");
    }

    static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] buffer = new byte[64 * 1024];
        int read;
        while ((read = in.read(buffer)) > 0) {
            out.write(buffer, 0, read);
        }
    }
}
