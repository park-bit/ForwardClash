# ForwardClash

[![build](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml/badge.svg)](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml)

Phone <-> PC over the same Wi-Fi. One small Windows binary runs quietly in the system tray; connect any phone in one click without typing tokens or URL hashes.

Clipboard, pictures, files, live PC stats, and wireless Android screen mirroring (`scrcpy`), with no cloud account.

## Preview

<table>
  <tr>
    <td width="50%">
      <img src="demos/01-connect.jpg" alt="One-click connect by phone name" width="100%" /><br />
      <sub><strong>One-click pair:</strong> click the phone name on PC without typing tokens or QR hashes.</sub>
    </td>
    <td width="50%">
      <img src="demos/02-clipboard.jpg" alt="Two-way clipboard and screenshot sync" width="100%" /><br />
      <sub><strong>Clipboard and images:</strong> two-way text and PNG screenshot sync.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="demos/03-files.jpg" alt="Quick Settings Send files" width="100%" /><br />
      <sub><strong>Direct file stream:</strong> send photos and videos from Quick Settings or the Share sheet.</sub>
    </td>
    <td width="50%">
      <img src="demos/04-mirror.jpg" alt="Wireless 60 FPS screen mirroring" width="100%" /><br />
      <sub><strong>Wireless mirror:</strong> launch scrcpy in one tap from Android or the Windows tray.</sub>
    </td>
  </tr>
</table>

## Features

- Two-way text and image clipboard sync between Windows and Android.
- Large file transfers streamed directly to disk (`Downloads\ForwardClash\received` and `Downloads\ForwardClash\send`).
- Android **Send to PC** share target for sharing photos, videos, files, and links from any app.
- One-click device connect: discover phones over Wi-Fi/ADB and click the phone's name on your PC to pair without entering tokens or hashes.
- Wireless Android screen mirroring via `adb` + `scrcpy` (no console window popup on Windows, plus a **Screen mirror** Quick Settings tile in Android's notification tray).
- System tray control panel on Windows (auto-starts with Windows by default, toggleable anytime).
- Live CPU, memory, and searchable process viewer for your PC.

## Quick start

1. Open [Releases](https://github.com/park-bit/ForwardClash/releases).
2. Download `ForwardClash.exe` (and `ForwardClashSync.apk` if you want background Android sync and the notification tray mirror button).
3. Double-click `ForwardClash.exe`. If Windows SmartScreen appears, choose **More info -> Run anyway**.
4. When Windows Firewall asks, allow **Private networks** (uses TCP port `8765` and UDP discovery port `8766`).
5. Click the ForwardClash icon in the Windows system tray to view discovered phones, folders, or launch mirroring.

## Connecting a phone (no hash required)

- **Browser:** Open `http://<PC-IP>:8765` on your phone, then left-click the ForwardClash tray icon on your PC and click the phone's name under **Devices**. You can also scan the QR code from **Show pairing QR code**.
- **PC browser:** Open `http://127.0.0.1:8765` (or click **Open in browser** in the tray panel). Localhost pairs automatically.
- **Android companion (`ForwardClashSync.apk`):**
  1. Install `ForwardClashSync.apk` and open **ForwardClash** on the phone.
  2. It automatically searches your Wi-Fi for the PC and sends a connection request with your phone's name. Click your phone's name in the Windows tray panel (or Devices tab) to connect automatically.
  3. Tap **Enable clipboard bridge** and turn on **ForwardClash** under Accessibility so clipboard sync works in the background.
  4. Tap **Allow background (battery)** so Android does not pause background sync.
  5. Optional: tap **Add Screen mirror to notification tray** and **Add Send files to notification tray** to pin both Quick Settings tiles into your notification shade.

### Hiding the Android sync notification

- The companion uses a silent `IMPORTANCE_MIN` channel so there is no status bar icon or alert sound.
- On Android 13+, you can tap **Notification settings (hide sync notification)** inside the app and turn off notifications completely: background sync, **Send to PC**, and the **Screen mirror** Quick Settings tile continue working without a visible notification.

### Folders and paths

| What | Where |
| --- | --- |
| Files received from phone | `Downloads\ForwardClash\received` |
| Files shared to phone | `Downloads\ForwardClash\send` |
| Files saved on Android | `Download/ForwardClash` |
| Pictures copied from PC | `Pictures/ForwardClash` |
| Pairing token and state | `%APPDATA%\forwardclash\token` |

## Android screen mirroring

- Install [scrcpy](https://github.com/Genymobile/scrcpy) on Windows (`winget install Genymobile.scrcpy`) so `scrcpy` and `adb` are on `PATH`.
- Connect the phone over USB once (clicking the phone's name automatically enables wireless `adb tcpip 5555` until phone reboot), or enable **Wireless debugging** on your phone.
- Start mirroring from the Windows tray (**Mirror phone screen**), the **Mirror** tab in the web UI, or the **Screen mirror** button in Android's notification tray.

## Build from source

Requires stable Rust (MSVC toolchain on Windows) and the Android SDK for building the APK:

```powershell
cargo test --locked --release
cargo build --locked --release
.\target\release\forwardclash.exe
```

Build and optionally install the Android APK:

```powershell
powershell -ExecutionPolicy Bypass -File android\build.ps1
powershell -ExecutionPolicy Bypass -File android\build.ps1 -Install
```

Pushing a version tag such as `v0.4.0` triggers GitHub Actions to run `cargo fmt --check`, `cargo clippy`, `cargo test`, build Windows + Android artifacts, generate `SHA256SUMS.txt`, and publish the GitHub Release.

## Environment options

Change the HTTP port (UDP discovery uses `port + 1`) if `8765` is occupied:

```powershell
$env:FORWARDCLASH_PORT = 9000
.\ForwardClash.exe
```

## Security and limits

- Local HTTP on trusted Wi-Fi: traffic is unencrypted HTTP, so use ForwardClash on trusted home or private networks rather than public Wi-Fi.
- To un-pair all connected devices, delete `%APPDATA%\forwardclash\token` and restart `ForwardClash.exe`.
- The APK is signed with a self-signed key for sideloading.
- On vivo/iQOO phones, allow **Auto-start** for ForwardClash in system battery settings; on Xiaomi/OPPO, set battery usage to **Unrestricted**.
