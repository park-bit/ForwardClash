# Product

<!-- impeccable:product-schema 1 -->

## Platform

native desktop (Windows), web companion for phones

## Users

Power users and developers moving clipboard text, pictures, large files, and phone screens between a Windows PC and an Android phone on the same local network.

## Product Purpose

ForwardClash creates a fast, self-hosted Wi-Fi bridge between phone and PC with no cloud accounts, no sign-in, and minimal setup. Success means one-click pairing by phone name, reliable two-way clipboard and picture sync, direct-to-disk media and file transfers, and low-friction wireless screen mirroring.

## Positioning

Unlike cloud messengers or multi-account sync tools, ForwardClash runs as a single lightweight Rust HTTP/UDP server and system tray app on the user's PC, pairing local devices over Wi-Fi/ADB without requiring QR codes or 32-character token hashes.

## Operating Context

- PC server with a native desktop window (`src/desktop/`, egui through eframe, Windows Acrylic backdrop) and a Windows tray icon (`src/tray.rs`, auto-start enabled by default). The window talks to the server over local HTTP (TCP `8765`, UDP discovery `8766`).
- Phone companion: the same server serves `src/ui/` at `http://<lan-ip>:8765` for phones, plus the optional `ForwardClashSync.apk` with Quick Settings tiles (`Screen mirror`, `Send files`, `Send clipboard`) and the Android **Send to PC** share target. Set `FORWARDCLASH_WEB` to open the browser companion on the PC instead of the native window.
- Desktop mirroring relies on the bundled `adb` and `scrcpy` in `third_party/`.

## Capabilities and Constraints

- Local Wi-Fi, mobile hotspot, and USB ADB (`HTTP` on trusted local networks); no cloud accounts, remote servers, or login walls.
- Web companion (`src/ui/`) ships embedded inside the single Rust binary via `include_str!` with strict CSP (`default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; connect-src 'self'`).
- File transfers stream straight to `Downloads\ForwardClash\received` and serve from `Downloads\ForwardClash\send` without buffering large videos in RAM.
- All UI copy and documentation avoid em/en dashes and keep a clean, direct technical tone.

## Brand Commitments

- Name: **ForwardClash** (plum blossom `#E7A6C4` opposing-arrows mark on a crisp dark `#0B0D10` / `#13161C` / `#262B36` rounded-square aesthetic; keep UI free of generic gradients or marketing filler).

## Evidence on Hand

- Working web companion in `src/ui/`, Windows tray UI in `src/tray.rs`, device discovery in `src/devices.rs`, Android companion in `android/`, and release pipeline in `.github/workflows/build.yml`.
- No fabricated metrics, external user testimonials, or deployment claims.

## Product Principles

1. **Zero-friction local pairing:** Connect devices by clicking the phone's name on the PC without manual IP, port, or hash entry.
2. **Operate fast, stay out of the way:** Silent Windows tray operation, quiet Android background sync, and one-tap notification tray actions.
3. **Self-contained and transparent:** Single-binary delivery, human-readable status, and strict local network boundaries.
