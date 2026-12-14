package dev.forwardclash.sync;

import android.net.Uri;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.HttpURLConnection;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.InterfaceAddress;
import java.net.NetworkInterface;
import java.net.SocketTimeoutException;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Enumeration;
import java.util.List;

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
        conn.setRequestProperty("X-Device-Id", cfg.deviceId());
        return conn;
    }

    static String get(Config cfg, String path) throws IOException {
        return get(cfg, path, TIMEOUT);
    }

    static String get(Config cfg, String path, int readTimeoutMs) throws IOException {
        HttpURLConnection conn = open(cfg, path, "GET");
        try {
            conn.setReadTimeout(readTimeoutMs);
            int code = conn.getResponseCode();
            if (code != 200) {
                throw new IOException("HTTP " + code);
            }
            return read(conn.getInputStream());
        } finally {
            conn.disconnect();
        }
    }

    static String postJson(Config cfg, String path, JSONObject json) throws IOException {
        return post(cfg, path, json.toString().getBytes(StandardCharsets.UTF_8), "application/json");
    }

    static String postBytes(Config cfg, String path, byte[] body, String contentType) throws IOException {
        return post(cfg, path, body, contentType);
    }

    static byte[] downloadBytes(Config cfg, String path) throws IOException {
        ByteArrayOutputStream baos = new ByteArrayOutputStream();
        download(cfg, path, baos);
        return baos.toByteArray();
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
    static void postFile(Config cfg, String name, InputStream in, long length, String type, boolean backup) throws IOException {
        String path = "/api/upload?name=" + Uri.encode(name) + (backup ? "&backup=1" : "");
        HttpURLConnection conn = open(cfg, path, "POST");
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

    static final class PcEndpoint {
        final String host;
        final int port;
        final String pcName;

        PcEndpoint(String host, int port, String pcName) {
            this.host = host;
            this.port = port;
            this.pcName = pcName;
        }
    }

    /**
     * Broadcasts UDP discovery across every active IPv4 interface (router Wi-Fi and
     * mobile hotspot interfaces) so PCs connected to the phone's hotspot are reached too.
     */
    static PcEndpoint discoverPc(Config cfg, int attempts) {
        byte[] payload;
        try {
            payload = new JSONObject()
                    .put("app", "ForwardClash")
                    .put("id", cfg.deviceId())
                    .put("name", Config.deviceName())
                    .toString()
                    .getBytes(StandardCharsets.UTF_8);
        } catch (Exception e) {
            return null;
        }

        List<InetAddress[]> targets = interfaceTargets();
        byte[] buf = new byte[2048];
        for (int attempt = 0; attempt < attempts && !Thread.currentThread().isInterrupted(); attempt++) {
            for (InetAddress[] pair : targets) {
                InetAddress localAddr = pair[0];
                InetAddress targetAddr = pair[1];
                try (DatagramSocket sock = localAddr != null
                        ? new DatagramSocket(0, localAddr)
                        : new DatagramSocket()) {
                    sock.setBroadcast(true);
                    sock.setSoTimeout(700);
                    sock.send(new DatagramPacket(payload, payload.length, targetAddr, Config.DEFAULT_PORT + 1));
                    DatagramPacket resp = new DatagramPacket(buf, buf.length);
                    sock.receive(resp);
                    JSONObject json = new JSONObject(new String(resp.getData(), 0, resp.getLength(), StandardCharsets.UTF_8));
                    if ("ForwardClash".equals(json.optString("app"))) {
                        String host = json.optString("host", resp.getAddress().getHostAddress());
                        int port = json.optInt("port", Config.DEFAULT_PORT);
                        String pc = json.optString("pc", host);
                        if (host != null && !host.isEmpty()) {
                            return new PcEndpoint(host, port, pc);
                        }
                    }
                } catch (SocketTimeoutException ignored) {
                } catch (Exception ignored) {
                }
            }
        }
        // Check ADB-reversed localhost tunnel (works over USB with zero Wi-Fi).
        try {
            HttpURLConnection conn = (HttpURLConnection) new URL(
                    "http://127.0.0.1:" + Config.DEFAULT_PORT + "/api/pair/poll?id=" + Uri.encode(cfg.deviceId())).openConnection();
            conn.setConnectTimeout(600);
            conn.setReadTimeout(600);
            if (conn.getResponseCode() == 200) {
                conn.disconnect();
                return new PcEndpoint("127.0.0.1", Config.DEFAULT_PORT, "USB PC");
            }
            conn.disconnect();
        } catch (Exception ignored) {
        }
        return null;
    }

    private static List<InetAddress[]> interfaceTargets() {
        List<InetAddress[]> out = new ArrayList<>();
        try {
            Enumeration<NetworkInterface> nics = NetworkInterface.getNetworkInterfaces();
            while (nics != null && nics.hasMoreElements()) {
                NetworkInterface nic = nics.nextElement();
                if (!nic.isUp() || nic.isLoopback()) {
                    continue;
                }
                for (InterfaceAddress ia : nic.getInterfaceAddresses()) {
                    if (!(ia.getAddress() instanceof Inet4Address)) {
                        continue;
                    }
                    InetAddress local = ia.getAddress();
                    InetAddress bcast = ia.getBroadcast();
                    if (bcast != null) {
                        out.add(new InetAddress[]{local, bcast});
                    }
                    out.add(new InetAddress[]{local, InetAddress.getByName("255.255.255.255")});
                }
            }
        } catch (Exception ignored) {
        }
        try {
            out.add(new InetAddress[]{null, InetAddress.getByName("255.255.255.255")});
        } catch (Exception ignored) {
        }
        return out;
    }

    static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] buffer = new byte[64 * 1024];
        int read;
        while ((read = in.read(buffer)) > 0) {
            out.write(buffer, 0, read);
        }
    }
}
