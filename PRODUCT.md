# Product

<!-- impeccable:product-schema 1 -->

## Platform

web hub on Windows and phones, optional native desktop window

## Users

Power users and developers moving clipboard text, pictures, large files, and phone screens between a Windows PC and an Android phone on the same local network.

## Product Purpose

ForwardClash creates a fast, self-hosted Wi-Fi bridge between phone and PC with no cloud accounts, no sign-in, and minimal setup. Success means one-click pairing by phone name, reliable two-way clipboard and picture sync, direct-to-disk media and file transfers, and low-friction wireless screen mirroring.

## Positioning

Unlike cloud messengers or multi-account sync tools, ForwardClash runs as a single lightweight Rust HTTP/UDP server and system tray app on the user's PC, pairing local devices over Wi-Fi/ADB without requiring QR codes or 32-character token hashes.

## Operating Context

- PC server with a Windows tray launcher (`src/tray.rs`, auto-start enabled by default) and the web hub (`src/ui/`) as the default interface. Clicking the tray icon opens or raises the hub in its own Edge or Chrome app window; right-clicking shows only **Open ForwardClash** and **Quit**. The hub carries those actions: Pairing QR and Ring on Home, Mirror, Disconnect and Remove on device rows, Timeline in Notifications, Doctor and the Windows startup toggle in Settings, and Open received/Open send folders in Files. Tray notifications, close-to-tray, `--minimized`, single-window raising and Quit stay in the tray. The optional native desktop window (`src/desktop/`, egui through eframe, Windows Acrylic backdrop) starts with `FORWARDCLASH_NATIVE`. Both interfaces talk to the server over local HTTP (TCP `8765`, UDP discovery `8766`).
- Phone companion: the same server serves `src/ui/` at `http://<lan-ip>:8765` for phones, plus the optional `ForwardClashSync.apk` with Quick Settings tiles (`Screen mirror`, `Send files`, `Send clipboard`) and the Android **Send to PC** share target. `FORWARDCLASH_WEB` continues to force the web path.
- Desktop mirroring relies on the bundled `adb` and `scrcpy` in `third_party/`.

## Capabilities and Constraints

- Local Wi-Fi, mobile hotspot, and USB ADB (`HTTP` on trusted local networks); no cloud accounts, remote servers, or login walls.
- Web companion (`src/ui/`) ships embedded inside the single Rust binary via `include_str!` with strict CSP (`default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; connect-src 'self'`).
- File transfers stream straight to `Downloads\ForwardClash\received` and serve from `Downloads\ForwardClash\send` without buffering large videos in RAM.
- All UI copy and documentation avoid em/en dashes and keep a clean, direct technical tone.

## Brand Commitments

- Name: **ForwardClash** (plum blossom `#E7A6C4` opposing-arrows mark on a crisp dark `#0B0D10` / `#13161C` / `#262B36` rounded-square aesthetic; keep UI free of generic gradients or marketing filler).

## Evidence on Hand

- Working web hub in `src/ui/`, Windows tray launcher in `src/tray.rs`, optional native window in `src/desktop/`, device discovery in `src/devices.rs`, Android companion in `android/`, and release pipeline in `.github/workflows/build.yml`.
- No fabricated metrics, external user testimonials, or deployment claims.

## Product Principles

1. **Zero-friction local pairing:** Connect devices by clicking the phone's name on the PC without manual IP, port, or hash entry.
2. **Operate fast, stay out of the way:** Silent Windows tray operation, quiet Android background sync, and one-tap notification tray actions.
3. **Self-contained and transparent:** Single-binary delivery, human-readable status, and strict local network boundaries.
