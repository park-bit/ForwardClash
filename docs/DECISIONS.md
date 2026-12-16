# Desktop decisions

The existing server and command dispatcher live in src/lib.rs. The executable starts the server, then hands the main thread to the desktop window. The window is a client of the local server through 127.0.0.1, so no subsystem work runs on the UI thread.

Toolkit selection is egui through eframe. Details and measurements are below. Slint, iced and egui each ship a Windows executable showing the same card, repeating animation and backdrop blur.

## Comparison method

For each prototype, record median and p95 process start to first visible window over repeated cold launches. Capture frame times during a 60 second animation. Sample process CPU for 60 seconds after minimizing and again with a static visible window. Choose only after measuring on the same machine.

First comparison on Windows build 26300, Intel UHD display at 144 Hz, with an RTX 4050 Laptop GPU also installed. Windows release executables came from Actions run 49162721700. Each window was visible for 60 seconds in static mode. CPU is percent of one logical core. PresentMon 2.6.1 sampled a separate animated launch for 60 seconds. Display intervals omit missing and zero samples.

| Candidate | First visible window, one launch | Present interval median / p95 | Display interval median / p95 | Visible idle CPU |
|---|---|---|---|---|
| Slint 1.12.1 (retry from run 49225683757) | 415 ms | 16.52 / 18.23 ms | 20.79 / 34.83 ms | 0.9% |
| iced 0.13.1 | 808 ms | 15.62 / 19.31 ms | 13.94 / 34.74 ms | 0.3% |
| egui (eframe 0.31.1) | 397 ms | 6.94 / 7.87 ms | 6.96 / 34.74 ms | 4.2% |

The startup samples end at the first visible window handle. The first Slint executable exited while acquiring the window handle. The retry deferred backdrop setup to the event loop and ran for the full sample. All three animated windows showed a p95 display interval above the 16.67 ms budget for 60 fps.

Second comparison repeated start to first visible window on the same machine, twelve cold launches per candidate, using the process main window handle. The Slint probe previously quit the event loop when the acrylic call returned no window, so the probe now retries for one second and keeps running without a backdrop. Its executable still needs a rebuild before it can be timed.

| Candidate | Start to first window median | p95 | Static idle CPU |
|---|---|---|---|
| egui (eframe 0.31.1) | 616 ms | 916 ms | 0.39% |
| iced 0.13.1 | 2902 ms | 3452 ms | 0.59% |
| Slint 1.12.1 | Pending rebuild | Pending rebuild | Pending rebuild |

## Decision

egui wins on measured start time and suits a design drawn from primitives. The window is one custom scene: ambient gradient blobs, translucent cards, hairline strokes and hand-drawn icons. Immediate mode makes that cheap and keeps state in one place.

Accepted trade-offs:

- Accessibility comes from the AccessKit integration and is thinner than Slint's declarative widgets. Keyboard reachability is written by hand in src/desktop.
- Startup misses the 300 ms target on this laptop. 616 ms median against a cold start budget of 300 ms.
- The window is Windows only for now. macOS and Linux keep the browser companion until their fields are measured.

Rejected:

- iced. Three to five times slower to first window on the same machine and more code for the same custom painting.
- Slint. No timing yet, and the backdrop path needed a retry loop to survive a missing native window handle.

## Dependencies

Cargo reads locked crate sources from `vendor/` through `.cargo/config.toml`. The release jobs build offline. When updating dependencies, refresh the vendored sources and Cargo.lock together. Windows packaging verifies the bundled tools in `third_party/` by SHA256.

## Window behaviour

- The window is transparent and applies Windows Acrylic through window-vibrancy, with a translucent scrim so text keeps contrast over bright wallpaper.
- The layout is pinned to device pixels. On a 125 percent display the toolkit reported the device pixel size as both the window size and the layout size, so the UI drew 25 percent wider than the window and panels were clipped at the right edge. Pinning removes the mismatch; the trade-off is that the window does not grow with display scale yet.
- Closing the window hides the Win32 handle during teardown, then parks the desktop loop. A tray request rebuilds the window and retains the selected phone for the session. An open window uses a three-second repaint tick for polling and toast expiry. The closed loop waits for a tray request.
- Ring and Mirror are one-shot commands. The window holds an identical repeat for one second and five seconds. A second activation from one press would restart the ring or spawn a second scrcpy window. The hold keys on the endpoint plus the device ID, so a different phone is never dropped, and it applies only to those two endpoints.
- The hub uses one accent action per page: Mirror in the header on Home, and each page's own submit or start action elsewhere. When no phone is selected and one is paired, the window selects it so Ring and Mirror have a target.
- The web companion is the default interface. Clicking the tray icon opens it in a dedicated Edge or Chrome app window, or raises the existing window when one is already open. `FORWARDCLASH_NATIVE` still starts the native egui window, and `FORWARDCLASH_WEB` continues to force the browser path.
- The companion reads `tab`, `shelf`, and `palette` query parameters on startup, so hotkeys and deep links open the Timeline, Settings, Clipboard Shelf, and Command Palette directly. Only routed actions open a new app window; a plain tray click reuses the existing one.
- The tray is a launcher, not a second UI. Left click opens or raises the single web hub window. Right click opens a menu with only **Open ForwardClash** and **Quit**. The old tray panel window, its owner-drawn controls and layout code, and its duplicate device list are removed.
- Hub actions replace the old tray entries: Pairing QR and Ring are on Home, Mirror, Disconnect and Remove are on device rows, Timeline opens from Notifications, Doctor and the Windows startup toggle are in Settings, and Open received/Open send folders are in Files. Tray notifications, close-to-tray, `--minimized`, single-window raising and Quit remain tray behavior. Startup state is read and changed through `/api/startup` on the local server.

## Web companion

- Hive dark is the default surface and carries the plum tokens from `DESIGN.md`. Bloom seeds and Graphite remain opt-in themes, and the logo field and ink stay fixed across all of them.
- At 720 px and below the layout is one-handed: a bottom tab rail, icon-only top actions with labels kept for assistive tech, 44 px targets, 16 px inputs so mobile browsers do not zoom on focus, and no horizontal overflow on any page.
- On a narrow phone the hero device and media cards stack, the media controls wrap below the track info, and the promo banner stacks its actions rather than squeezing text.
- The theme colour meta tag and manifest use `#0B0D10` for the dark base, and the script deck default colour uses the plum accent.
