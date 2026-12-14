# Desktop decisions

The existing server and command dispatcher live in src/lib.rs. The executable keeps its subsystem setting and calls the library. This preserves the current startup path while a native shell is evaluated.

Toolkit selection is pending. Slint, iced and egui each need a Windows executable showing the same card, repeating animation and tray interaction. Record toolkit version, renderer, Windows build, GPU and display refresh rate. Test real compositor blur over a moving background, keyboard focus and accessibility, plus high contrast and reduced motion.

For each prototype report median and p95 process start to first presented frame over 30 cold launches. Capture frame times during a 60 second animation. Sample process CPU for 60 seconds after minimizing and again with a static visible window. Choose only after measuring on the same machine.

First comparison on Windows build 26300, Intel UHD display at 144 Hz, with an RTX 4050 Laptop GPU also installed. Windows release executables came from Actions run 49162721700. Each window was visible for 60 seconds in static mode. CPU is percent of one logical core. PresentMon 2.6.1 sampled a separate animated launch for 60 seconds. Display intervals omit missing and zero samples.

| Candidate | First visible window, one launch | Present interval median / p95 | Display interval median / p95 | Visible idle CPU |
|---|---|---|---|---|
| Slint 1.12.1 | Exited before sampling when native window access returned empty | Pending | Pending | Pending |
| iced 0.13.1 | 808 ms | 15.62 / 19.31 ms | 13.94 / 34.74 ms | 0.3% |
| egui (eframe 0.31.1) | 397 ms | 6.94 / 7.87 ms | 6.96 / 34.74 ms | 4.2% |

The startup samples end at the first visible window handle. Cold process start to first displayed content still needs a separate trace. Both animated windows showed a p95 display interval above the 16.67 ms budget for 60 fps.
