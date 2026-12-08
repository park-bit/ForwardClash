# LanLink (ForwardClash)

[![build](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml/badge.svg)](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml)

Phone ↔ PC over the same Wi-Fi. One small Rust program runs on the PC; the phone only needs its browser.
Clipboard, pictures, files, process stats and Android screen mirroring, with no cloud account and no app to install.

## Get the program (no Rust needed)

1. Open [Releases](https://github.com/park-bit/ForwardClash/releases).
2. Download `LanLink.exe` from the newest release.
3. Double-click it. If Windows SmartScreen appears, choose **More info → Run anyway** (the exe is unsigned).
4. When Windows Firewall asks, allow **Private networks** only.

If there is no release yet, open the latest [build run](https://github.com/park-bit/ForwardClash/actions/workflows/build.yml), scroll to **Artifacts**, and download `LanLink-windows-x64`.

## Use it

1. Run `LanLink.exe` and leave its console window open.
2. Put the phone on the same Wi-Fi. Turn off any VPN on both devices.
3. Scan the QR code printed in the console with the phone camera.
4. Use the tabs on the phone: **Clipboard**, **Files**, **PC**, **Mirror**.

On the phone, tap the browser menu and choose **Add to Home Screen** to keep LanLink one tap away. Opened in a desktop browser, the drop zones accept dragged files too.

Downloads and folders:

| What | Where |
| --- | --- |
| Files sent from the phone | `Downloads\LanLink\received` |
| Files offered to the phone | `Downloads\LanLink\send` |
| Pairing token | `%APPDATA%\lanlink\token` |

Start with Windows: press `Win+R`, run `shell:startup`, and put a shortcut to `LanLink.exe` in that folder.

## How to test it (5 minutes)

Use a phone on the same Wi-Fi. If you do not have a phone handy, open the printed URL in a browser on the PC itself (replace the LAN IP with `127.0.0.1` if needed; the token is in the URL after `#`).

- [ ] **Startup:** the console shows a QR code, a URL, and the two folders.
- [ ] **Pairing:** the phone page loads and the status pill says **Connected**. A wrong token shows **Not paired** instead.
- [ ] **Text to PC:** paste text on the phone, tap **Copy to PC clipboard**, then press `Ctrl+V` in Notepad on the PC.
- [ ] **Text from PC:** copy text on the PC, open the Clipboard tab on the phone, wait up to 3 seconds, tap **Copy**.
- [ ] **Picture to PC:** choose a photo on the phone, then paste into Paint on the PC.
- [ ] **Files to PC:** pick a photo and a large video on the phone. Progress runs to 100%, and both files appear in `Downloads\LanLink\received`.
- [ ] **Files from PC:** put a file in `Downloads\LanLink\send`, tap **Refresh** on the phone, and download it.
- [ ] **Drag and drop (desktop browser only):** drag a file onto a drop zone; it uploads the same way as tapping.
- [ ] **PC tab:** CPU and memory update, processes are listed, and search filters them.
- [ ] **Offline recovery:** stop `LanLink.exe` while the page is open. The pill turns **Offline**; restart the exe and it reconnects by itself (the token file is reused).
- [ ] **Mirror (Android):** enable **Developer options → Wireless debugging**, enter its port, and tap **Start mirroring**. The first time, also enter the pairing port and 6-digit code. The scrcpy window should appear on the PC.

### Command-line checks without a phone

The API is plain HTTP. With the token printed in the console:

```powershell
$t = Get-Content "$env:APPDATA\lanlink\token"
Invoke-RestMethod http://127.0.0.1:8765/api/clip -Headers @{ "X-Token" = $t }
Invoke-RestMethod http://127.0.0.1:8765/api/processes -Headers @{ "X-Token" = $t }
Invoke-WebRequest http://127.0.0.1:8765/ -UseBasicParsing | Select-Object StatusCode
```

Use a different port if 8765 is taken:

```powershell
$env:LANLINK_PORT = 9000; .\LanLink.exe
```

## Build from source

Recent stable Rust on Windows (MSVC toolchain):

```powershell
cargo test --release
cargo build --release
.\target\release\lanlink.exe
```

Every push and pull request runs formatting, Clippy, tests and a Windows release build on GitHub Actions. Pushing a tag such as `v0.2.0` also attaches the exe and a SHA-256 checksum to a GitHub Release.

## Features

- Text and image clipboard both ways.
- Photos, videos and any files, streamed to disk (a 4 GB video does not sit in RAM).
- Live CPU, memory and process list with search.
- Android screen mirroring through `adb` + `scrcpy`.
- Phone-friendly UI with dark mode, keyboard-accessible drop zones, a home-screen icon and a quiet poll every 2.5 seconds.
- Token pairing: the QR contains a 128-bit token stored in `%APPDATA%\lanlink\token`.
- Safe file names, path-traversal rejection, request size limits and security headers.

## Limits and security

- **Plain HTTP.** Someone who can sniff your Wi-Fi can read the traffic and the token. Use it on a trusted home network, not a café, hotel or college network.
- The phone browser cannot sync the clipboard in the background. You tap to send or copy.
- The PC must be awake; modern standby can pause the program.
- Mirroring needs Android and `scrcpy` plus `adb` on the PC's `PATH` (`winget install Genymobile.scrcpy`).
- To un-pair every phone, delete `%APPDATA%\lanlink\token` and restart LanLink.
- Files are served only from `Downloads\LanLink\send`; received files are never exposed for download.

## Troubleshooting

| Problem | Fix |
| --- | --- |
| Phone cannot open the page | Same Wi-Fi? VPN off? Allow `LanLink.exe` on **Private** networks in Windows Firewall. Guest Wi-Fi often blocks device-to-device traffic. |
| QR scans but page says **Not paired** | Run the exe again and scan the newest QR. The token changed, or the old link is cached. |
| `Cannot open port 8765` | Another LanLink is already running, or another program owns the port. Set `LANLINK_PORT` and use the new printed URL. |
| Clipboard button fails | The desktop session must allow clipboard access. Run LanLink in your normal signed-in session, not as a Windows service. |
| Mirroring says `adb not found` / `scrcpy not found` | Install scrcpy with `winget install Genymobile.scrcpy`, then reopen the terminal so `PATH` updates. |
| Mirroring cannot connect | Keep the Wireless debugging screen open; Android changes the port when it is toggled. Phone and PC must be on the same network. |
| Files do not appear | Check the exact folders printed at startup. Windows may have redirected `Downloads` to OneDrive. |
