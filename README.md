# ForwardClash

<img src="assets/brand/logo.svg" alt="ForwardClash: plum blossom tile with two opposing arrows" width="88" height="88" align="right" />

[![build](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml/badge.svg)](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml)

Phone <-> PC over the same Wi-Fi. One small Windows binary runs quietly in the system tray and opens the web hub in its own app window when you click the tray icon; connect any phone in one click without typing tokens or URL hashes.

Clipboard, pictures, files, live PC stats, and wireless Android screen mirroring (`scrcpy`), with no cloud account.

### Plum UI screenshots (0.6.0)

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/hub-home.png" alt="ForwardClash web hub Home at 1180x780" width="100%" /><br />
      <sub><strong>Web hub Home:</strong> paired phone card, live media controls, notification summary, clipboard bridge, and Pairing QR.</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/hub-notifications.png" alt="ForwardClash Notifications panel with OTP copy chip" width="100%" /><br />
      <sub><strong>Notifications &amp; OTPs:</strong> app filters, inline details, and one-click verification code copy.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/hub-files.png" alt="ForwardClash Files and LocalSend transfers panel" width="100%" /><br />
      <sub><strong>Files &amp; transfers:</strong> drag-and-drop uploads, staged send/received folders, and LocalSend peers.</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/android-setup.png" alt="ForwardClash Android companion on vivo I2011" width="100%" /><br />
      <sub><strong>Android companion:</strong> quick connect, remote touchpad/deck, camera, voice notes, and webcam stream.</sub>
    </td>
  </tr>
</table>

## Preview

<table>
  <tr>
    <td width="50%">
      <img src="demos/reddit-01-vs-phonelink.jpg" alt="ForwardClash vs Windows Phone Link" width="100%" /><br />
      <sub><strong>ForwardClash vs Phone Link:</strong> no Microsoft account, hotspot support, and scrcpy on any Android phone.</sub>
    </td>
    <td width="50%">
      <img src="demos/reddit-02-connect-hotspot.jpg" alt="One-click connect across Wi-Fi and hotspot" width="100%" /><br />
      <sub><strong>One-click pair:</strong> click the phone name on PC without duplicates across router Wi-Fi or mobile hotspot.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="demos/reddit-03-clipboard-files.jpg" alt="Two-way screenshot clipboard and Quick Settings file stream" width="100%" /><br />
      <sub><strong>Clipboard &amp; disk streaming:</strong> two-way text + PNG screenshots and direct large-file streaming from Quick Settings.</sub>
    </td>
    <td width="50%">
      <img src="demos/reddit-04-mirror-installer.jpg" alt="Wireless 60 FPS scrcpy and Windows installer" width="100%" /><br />
      <sub><strong>Wireless mirror &amp; setup:</strong> 1-tap 60 FPS scrcpy mirroring plus a Windows installer that bundles adb and scrcpy on PATH.</sub>
    </td>
  </tr>
</table>

## ForwardClash vs Windows Phone Link

| Feature | ForwardClash | Windows Phone Link |
| --- | --- | --- |
| Account & cloud | None (direct HTTP over local LAN or phone hotspot) | Requires Microsoft account and cloud pairing |
| Mobile hotspot | Works directly when the PC connects to the phone's Wi-Fi hotspot | Often requires router Wi-Fi and Bluetooth proximity |
| Pairing flow | Click the phone name in the ForwardClash hub (no codes or hashes) | Microsoft sign-in and multi-step permission prompts |
| Screen mirroring | Wireless 60 FPS `scrcpy` on any Android device | Screen projection restricted to select OEM phones |
| Screenshots & clipboard | Two-way text + full PNG screenshots across PC and Android | Text + limited recent photo roll sync |
| Large file transfers | Direct-to-disk streaming via `Send files` tile or Android Share | Drag-and-drop limited by phone OEM support |
| PC footprint & dependencies | Single Rust binary (~4.5 MB); Setup bundles `adb` + `scrcpy` | Background UWP app tied to Microsoft Store services |

## Features

- **Default web hub:** The bundled web companion is the default interface, opened as its own app window when you click the ForwardClash tray icon (or at launch when not started minimized). It uses the plum design tokens, works on narrow phone screens, and keeps keyboard focus rings and 44 px touch targets. The native egui window remains available with `FORWARDCLASH_NATIVE`.
- **Connectivity & pairing:** One-click connect by phone name across router Wi-Fi, mobile hotspot, or USB ADB (`adb reverse`), with Connection Doctor diagnostics and ADB permission helper for Android 15+ OTPs.
- **Notifications & OTPs:** Live phone notification mirror with app grouping, inline replies, action buttons, 2-way dismiss sync, notification history, and automatic OTP code detection.
- **Messages, calls & contacts:** Read and send SMS threads, reply to chat notifications, browse phone contacts, see incoming call banners with Answer/Decline/Hang Up/Mute/Speaker controls, place calls from the PC dialer, and auto-pause PC media during ringing.
- **Clipboard & smart handoff:** Two-way text and PNG image sync, local clipboard history (pinned items, incognito toggle, password-manager exclusion, app exclusion rules, auto-clear OTP timer), smart URL/phone/tracking action chips, Explorer `CF_HDROP` staging, and direct link handoff.
- **Photos, storage & files:** Stream phone camera roll, screenshots, and albums with full-resolution viewer, browse phone folders over Wi-Fi/USB, share folders directly to `Downloads\ForwardClash\received`, send from File Explorer `Send to -> ForwardClash Phone`, optional LocalSend v2 LAN discovery, and opt-in PC folder browsing from phone.
- **Screen mirroring, apps & camera:** Wireless and USB `scrcpy` mirroring with 60/120 FPS presets and recording, standalone phone app windows (`--new-display --start-app`), Type on Phone through the accessibility bridge or `adb shell input text` when the bridge is off, Continuity Camera + B&W document scan to PC clipboard, Voice Recorder, and live phone webcam preview.
- **Remote control & Stream Deck:** Native Android Touchpad, Gyroscope Air Mouse, Remote Keyboard, Voice Dictation, Presentation remote (volume buttons change slides), interactive Live PC Screen view, customizable macro Deck, Find My Phone alarm ring, Lock/Sleep PC, Wake-on-LAN, and `forwardclash notify-when` CLI task alerts.
- **Productivity & multi-OS:** Cross-device searchable Timeline, Command Palette (`Ctrl+Alt+Space` / `Ctrl+K`), slide-out Edge Shelf (`Ctrl+Alt+S`), Windows tray launcher + native notifications, and macOS release builds.

## Quick start

1. Open [Releases](https://github.com/park-bit/ForwardClash/releases).
2. Download one of the Windows builds (and `ForwardClashSync.apk` for Android):
   - **`ForwardClash-Setup-x64.exe` (recommended):** lets you pick any install directory, bundles `adb.exe` and `scrcpy.exe` under `tools\`, adds both the app folder and `tools\` to `PATH`, and registers Windows startup.
   - **`ForwardClash-windows-x64.zip`:** portable bundle with `ForwardClash.exe` and `tools\` ready to unzip anywhere.
   - **`ForwardClash.exe`:** standalone single binary (auto-installs `Genymobile.scrcpy` via `winget` on first mirror launch if missing).
3. Launch ForwardClash. If Windows SmartScreen appears, choose **More info -> Run anyway**.
4. When Windows Firewall asks, allow **Private networks** (or allow `ForwardClash.exe` on Public networks if using a phone Wi-Fi hotspot; uses TCP port `8765` and UDP port `8766`).
5. Click the ForwardClash icon in the Windows system tray to open or raise the ForwardClash web hub. Clicking it again brings the existing window back to the front. Right-clicking the tray icon opens a short menu with **Open ForwardClash** and **Quit**; every action lives in the hub.

## Connecting a phone (no hash required)

- **Browser:** Open `http://<PC-IP>:8765` on your phone, then left-click the ForwardClash tray icon on your PC and click the phone's name under **Devices**. You can also scan the **Pairing QR** card on Home.
- **PC browser:** Open `http://127.0.0.1:8765`, or right-click the tray icon and choose **Open ForwardClash**. Localhost pairs automatically.
- **Android companion (`ForwardClashSync.apk`):**
  1. Install `ForwardClashSync.apk` and open **ForwardClash** on the phone.
  2. It automatically searches your Wi-Fi for the PC and sends a connection request with your phone's name. Click your phone's name in the ForwardClash hub (or Devices card) to connect automatically.
  3. Optional: tap **Enable clipboard bridge** only if you need background clipboard capture or Type on Phone. It uses Accessibility, and Google Pay/BHIM refuse payments while it is on.
  4. Tap **Allow background (battery)** so Android does not pause background sync.
  5. Optional: pin Quick Settings tiles (**Screen mirror**, **Send files**, **Send clipboard**) and grant optional Notification, SMS, Call Log, Contacts, or All Files permissions only for the features you enable.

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

- `ForwardClash-Setup-x64.exe` and `ForwardClash-windows-x64.zip` already bundle `adb.exe` and `scrcpy.exe` in `tools\`, and ForwardClash prepends that directory to its runtime `PATH`.
- If you downloaded the standalone `ForwardClash.exe` without `tools\`, ForwardClash automatically runs `winget install Genymobile.scrcpy` on demand (or you can install [scrcpy](https://github.com/Genymobile/scrcpy) manually).
- Connect the phone over USB once (clicking the phone's name automatically enables wireless `adb tcpip 5555` until phone reboot), or enable **Wireless debugging** on your phone.
- Start mirroring from the **Mirror** button on a paired phone row on Home, the **Mirror** tab in the web UI, or the **Screen mirror** button in Android's notification tray.

## Build from source

Requires stable Rust (MSVC toolchain on Windows) and the Android SDK for building the APK:

```powershell
cargo test --locked --release
cargo build --locked --offline --release
.\target\release\forwardclash.exe
```

Build and optionally install the Android APK:

```powershell
powershell -ExecutionPolicy Bypass -File android\build.ps1
powershell -ExecutionPolicy Bypass -File android\build.ps1 -Install
```

Grant one extra permission after the first install. It lets the phone keep
background sync running and, if you opt in, put its accessibility bridge back
by itself:

```powershell
adb shell pm grant dev.forwardclash.sync android.permission.WRITE_SECURE_SETTINGS
```

> **Accessibility and UPI apps:** Google Pay, BHIM and PhonePe block payments
> while any unverified accessibility service is on. The bridge is therefore
> **off by default**. Everything else (notifications, SMS, calls, contacts,
> photos, files, clipboard from PC) works without it. Phone storage browsing
> stays off until you tick *Allow PC to browse phone storage* in the phone app.
> Turn on *Keep accessibility bridge alive* in the phone app only when you need
> typing
> on the phone or background clipboard capture, and turn it back off when you
> are done. Without it, Type on Phone falls back to `adb shell input text` when
> the phone is attached to the PC.

Pushing a version tag such as `v0.6.0` triggers GitHub Actions to run `cargo fmt --check`, `cargo clippy`, `cargo test`, build Windows + Android artifacts, generate `SHA256SUMS.txt`, and publish the GitHub Release.

## Environment options

Change the HTTP port (UDP discovery uses `port + 1`) if `8765` is occupied:

```powershell
$env:FORWARDCLASH_PORT = 9000
.\ForwardClash.exe
```

## Security and limits

- Local HTTP on trusted Wi-Fi: traffic is unencrypted HTTP, so use ForwardClash on trusted home or private networks rather than public Wi-Fi.
- To un-pair a phone, use **Remove** on its device row in the hub. To un-pair all connected devices, delete `%APPDATA%\forwardclash\token` and restart `ForwardClash.exe`.
- Open the received and send folders from **Files > Transfers** in the hub, or use the **Open received folder** and **Open send folder** buttons there.
- The **Run ForwardClash when Windows starts** toggle lives in **Settings > Connection & Doctor**. It starts the app minimized to the tray.
- The APK is signed with a self-signed key for sideloading.
- On vivo/iQOO phones, allow **Auto-start** for ForwardClash in system battery settings; on Xiaomi/OPPO, set battery usage to **Unrestricted**.

### Android build requirements

Use JDK 17, Android SDK Platform 35, and Build Tools 35.0.0 on Windows. Set ANDROID_HOME to the SDK directory and run `android/build.ps1`. The APK supports API 29 and later and targets API 33.
