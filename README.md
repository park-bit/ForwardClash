# ForwardClash

[![build](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml/badge.svg)](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml)

Phone â†” PC over the same Wi-Fi. One small Rust program runs on the PC; the phone only needs its browser.
Clipboard, pictures, files, process stats and Android screen mirroring, with no cloud account and no app to install.

## Get the program (no Rust needed)

1. Open [Releases](https://github.com/park-bit/ForwardClash/releases).
2. Download `ForwardClash.exe` from the newest release (and `ForwardClashSync.apk` if you want background sync on Android).
3. Double-click it. If Windows SmartScreen appears, choose **More info â†’ Run anyway** (the exe is unsigned).
4. When Windows Firewall asks, allow **Private networks** only.

If there is no release yet, open the latest [build run](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml), scroll to **Artifacts**, and download `ForwardClash-windows-x64`.

## Use it

1. Run `ForwardClash.exe` and leave its console window open.
2. Put the phone on the same Wi-Fi. Turn off any VPN on both devices.
3. Scan the QR code printed in the console with the phone camera.
4. Use the tabs on the phone: **Clipboard**, **Files**, **PC**, **Mirror**.

On the phone, tap the browser menu and choose **Add to Home Screen** to keep ForwardClash one tap away. Opened in a desktop browser, the drop zones accept dragged files too.

Downloads and folders:

| What | Where |
| --- | --- |
| Files sent from the phone | `Downloads\ForwardClash\received` |
| Files offered to the phone | `Downloads\ForwardClash\send` |
| Pairing token | `%APPDATA%\forwardclash\token` |

System tray and Windows startup: `ForwardClash.exe` runs silently in the system tray with no terminal window. Click its tray icon to open the browser page, show the pairing QR code, open the `received` and `send` folders, launch `scrcpy` screen mirroring, or toggle **Run on Windows startup**.

## Phone companion (Android, optional)

The browser page is enough for manual use, but a browser tab gets paused when you leave it. The companion app keeps everything in sync in the background â€” no app to open, no tab to keep alive.

Download `ForwardClashSync.apk` from [Releases](https://github.com/park-bit/ForwardClash/releases) and install it (allow installing from this source when Android asks). Then:

1. Open **ForwardClash** once and enter the PC address and the pairing token from the console.
2. Tap **Enable clipboard bridge** and turn on **ForwardClash** under Accessibility. Android only allows the focused app or an accessibility service to read the clipboard, so this is what makes background sync possible. It never reads screen content.
3. Tap **Allow background (battery)** and allow it, so the sync service is not paused.
4. Leave the persistent **ForwardClash** notification running. The notification has **Send clipboard** and **Open page** buttons.

What it syncs while closed:

| Direction | What | Where it lands |
| --- | --- | --- |
| PC â†’ phone | Clipboard text (applied automatically) | phone clipboard |
| PC â†’ phone | Clipboard pictures | `Pictures/ForwardClash` |
| PC â†’ phone | Files in the PC send folder | `Download/ForwardClash` |
| phone â†’ PC | Everything you copy on the phone (text, pictures) | PC clipboard |
| phone â†’ PC | Files, photos, videos shared via Android **Send to PC** | `Downloads\ForwardClash\received` |
| phone â†’ PC | New camera photos/videos | `Downloads\ForwardClash\received` |

Notes:

- The first start only uploads photos taken **after** setup, never your old gallery.
- Android 13 clears the clipboard after about an hour and shows a small "copied" chip whenever the app writes to it. That is system behaviour, not a toast from ForwardClash.
- On vivo/iQOO, also allow **Auto-start** for ForwardClash in the phone's battery settings. On Xiaomi/OPPO, set battery usage to **Unrestricted**.
- If you tap **Stop** in the notification, a **paused** notification keeps a **Resume** button.

Build the APK yourself with the Android SDK on `PATH`:

```powershell
powershell -ExecutionPolicy Bypass -File android\build.ps1
# install to a connected phone:
powershell -ExecutionPolicy Bypass -File android\build.ps1 -Install
```

## How to test it (5 minutes)

Use a phone on the same Wi-Fi. If you do not have a phone handy, open the printed URL in a browser on the PC itself (replace the LAN IP with `127.0.0.1` if needed; the token is in the URL after `#`).

- [ ] **Startup:** the console shows a QR code, a URL, and the two folders.
- [ ] **Pairing:** the phone page loads and the status pill says **Connected**. A wrong token shows **Not paired** instead.
- [ ] **Text to PC:** paste text on the phone, tap **Copy to PC clipboard**, then press `Ctrl+V` in Notepad on the PC.
- [ ] **Text from PC:** copy text on the PC, open the Clipboard tab on the phone, wait up to 3 seconds, tap **Copy**.
- [ ] **Picture to PC:** choose a photo on the phone, then paste into Paint on the PC.
- [ ] **Files to PC:** pick a photo and a large video on the phone. Progress runs to 100%, and both files appear in `Downloads\ForwardClash\received`.
- [ ] **Files from PC:** put a file in `Downloads\ForwardClash\send`, tap **Refresh** on the phone, and download it.
- [ ] **Drag and drop (desktop browser only):** drag a file onto a drop zone; it uploads the same way as tapping.
- [ ] **PC tab:** CPU and memory update, processes are listed, and search filters them.
- [ ] **Offline recovery:** stop `ForwardClash.exe` while the page is open. The pill turns **Offline**; restart the exe and it reconnects by itself (the token file is reused).
- [ ] **Mirror (Android):** enable **Developer options â†’ Wireless debugging**, enter its port, and tap **Start mirroring**. The first time, also enter the pairing port and 6-digit code. The scrcpy window should appear on the PC.
- [ ] **Background sync (companion app):** install `ForwardClashSync.apk`, finish its three setup buttons, then close it. Copy text on the phone and confirm it reaches the PC clipboard; put a file in `Downloads\ForwardClash\send` and confirm it appears in the phone's `Download/ForwardClash`.

### Command-line checks without a phone

The API is plain HTTP. With the token printed in the console:

```powershell
$t = Get-Content "$env:APPDATA\forwardclash\token"
Invoke-RestMethod http://127.0.0.1:8765/api/clip -Headers @{ "X-Token" = $t }
Invoke-RestMethod http://127.0.0.1:8765/api/processes -Headers @{ "X-Token" = $t }
Invoke-WebRequest http://127.0.0.1:8765/ -UseBasicParsing | Select-Object StatusCode
```

Use a different port if 8765 is taken:

```powershell
$env:FORWARDCLASH_PORT = 9000; .\ForwardClash.exe
```

## Build from source

Recent stable Rust on Windows (MSVC toolchain):

```powershell
cargo test --release
cargo build --release
.\target\release\forwardclash.exe
```

Every push and pull request runs formatting, Clippy, tests and a Windows release build on GitHub Actions. Pushing a tag such as `v0.2.0` also attaches the exe and a SHA-256 checksum to a GitHub Release.

## Features

- Text and image clipboard both ways.
- Photos, videos and any files, streamed to disk (a 4 GB video does not sit in RAM).
- Live CPU, memory and process list with search.
- Android screen mirroring through `adb` + `scrcpy`.
- Phone-friendly UI with dark mode, keyboard-accessible drop zones, a home-screen icon and a quiet poll every 2.5 seconds.
- Optional Android companion that syncs clipboard, files and new camera media entirely in the background.
- Token pairing: the QR contains a 128-bit token stored in `%APPDATA%\forwardclash\token`.
- Safe file names, path-traversal rejection, request size limits and security headers.

## Limits and security

- **Plain HTTP.** Someone who can sniff your Wi-Fi can read the traffic and the token. Use it on a trusted home network, not a cafÃ©, hotel or college network.
- The Android companion needs the Accessibility permission to read clipboard changes in the background. It only watches the clipboard, never screen content, and the APK is signed with a self-signed debug key (sideload only, not Play Store).
- The phone browser cannot sync the clipboard in the background. You tap to send or copy.
- The PC must be awake; modern standby can pause the program.
- Mirroring needs Android and `scrcpy` plus `adb` on the PC's `PATH` (`winget install Genymobile.scrcpy`).
- To un-pair every phone, delete `%APPDATA%\forwardclash\token` and restart ForwardClash.
- Files are served only from `Downloads\ForwardClash\send`; received files are never exposed for download.

## Troubleshooting

| Problem | Fix |
| --- | --- |
| Phone cannot open the page | Same Wi-Fi? VPN off? Allow `ForwardClash.exe` on **Private** networks in Windows Firewall. Guest Wi-Fi often blocks device-to-device traffic. |
| QR scans but page says **Not paired** | Run the exe again and scan the newest QR. The token changed, or the old link is cached. |
| `Cannot open port 8765` | Another ForwardClash is already running, or another program owns the port. Set `FORWARDCLASH_PORT` and use the new printed URL. |
| Clipboard button fails | The desktop session must allow clipboard access. Run ForwardClash in your normal signed-in session, not as a Windows service. |
| Mirroring says `adb not found` / `scrcpy not found` | Install scrcpy with `winget install Genymobile.scrcpy`, then reopen the terminal so `PATH` updates. |
| Mirroring cannot connect | Keep the Wireless debugging screen open; Android changes the port when it is toggled. Phone and PC must be on the same network. |
| Files do not appear | Check the exact folders printed at startup. Windows may have redirected `Downloads` to OneDrive. |
