# Desktop decisions

The existing server and command dispatcher live in src/lib.rs. The executable keeps its subsystem setting and calls the library. This preserves the current startup path while a native shell is evaluated.

Toolkit selection is pending. Slint, iced and egui each need a Windows executable showing the same card, repeating animation and tray interaction. Record toolkit version, renderer, Windows build, GPU and display refresh rate. Test real compositor blur over a moving background, keyboard focus and accessibility, plus high contrast and reduced motion.

For each prototype report median and p95 process start to first presented frame over 30 cold launches. Capture frame times during a 60 second animation. Sample process CPU for 60 seconds after minimizing and again with a static visible window. Choose only after measuring on the same machine.

| Candidate | Backdrop | Cold start | Frame times | Idle CPU |
|---|---|---|---|---|
| Slint | Not verified | Not measured | Not measured | Not measured |
| iced | Not verified | Not measured | Not measured | Not measured |
| egui | Not verified | Not measured | Not measured | Not measured |
