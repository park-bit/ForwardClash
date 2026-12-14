# Desktop decisions

The existing server and command dispatcher live in src/lib.rs. The executable starts the server, then hands the main thread to the desktop window. The window is a client of the local server through 127.0.0.1, so no subsystem work runs on the UI thread.

Toolkit selection is egui through eframe. Details and measurements are below. Slint, iced and egui each ship a Windows executable showing the same card, repeating animation and backdrop blur.

## Comparison method

For each prototype, record median and p95 process start to first visible window over repeated cold launches. Capture frame times during a 60 second animation. Sample process CPU for 60 seconds after minimizing and again with a static visible window. Choose only after measuring on the same machine.

First comparison on Windows build 26300, Intel UHD display at 144 Hz, with an RTX 4050 Laptop GPU also installed. Windows release executables came from Actions run 49162721700. Each window was visible for 60 seconds in static mode. CPU is percent of one logical core. PresentMon 2.6.1 sampled a separate animated launch for 60 seconds. Display intervals omit missing and zero samples.

| Candidate | First visible window, one launch | Present interval median / p95 | Display interval median / p95 | Visible idle CPU |
|---|---|---|---|---|
| Slint 1.12.1 | Exited before sampling when native window access returned empty | Pending | Pending | Pending |
| iced 0.13.1 | 808 ms | 15.62 / 19.31 ms | 13.94 / 34.74 ms | 0.3% |
| egui (eframe 0.31.1) | 397 ms | 6.94 / 7.87 ms | 6.96 / 34.74 ms | 4.2% |

The startup samples end at the first visible window handle. Cold process start to first displayed content still needs a separate trace. Both animated windows showed a p95 display interval above the 16.67 ms budget for 60 fps.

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

The offline mirror is not committed. `cargo vendor` for the window stack lands at about 760 MB because the generated Windows bindings (two `windows` crates and the winapi GNU crates) dominate, and shipping that in git makes clones and pushes impractical. The build resolves from the crates.io index against the committed Cargo.lock instead. To build without a network, run `cargo vendor` and add:

```toml
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
```

The old `.cargo/config.toml` did exactly that. Bundled tools in `third_party/` are still checked by hash in the Windows job.

## Window behaviour

- The window is transparent and applies Windows Acrylic through window-vibrancy, with a translucent scrim so text keeps contrast over bright wallpaper.
- Closing the window hides it. The tray menu brings it back, and Quit ends the process.
- Set FORWARDCLASH_WEB to skip the native window and open the browser companion instead.
