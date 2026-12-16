# Hardware acceptance

The checklist tracks remaining hardware checks. The dated sessions below record the build, device and scope of completed checks.

- Pair two fresh devices by QR and by numeric code. Reject a wrong code. Revoke a paired device. Confirm that private data stays inaccessible after revocation and restart.
- Start capture over Wi-Fi with ADB disconnected. Accept, decline and revoke Android screen capture consent. Rotate while streaming. Check hardware codec selection, playback audio and session cleanup.
- Open a wireless ADB mirror and an app window. Check keyboard focus, pointer coordinates after rotation, scroll, drops, clipboard consent, screenshot output and playable recordings.
- Disable accessibility on the phone. Verify capture still works and input stays disabled. Exercise feature switches independently with two paired phones.
- Drop the connection during a large transfer. Restore it and compare the full file hash. Test backup, sync conflicts and simultaneous edits using disposable folders.
- Camera-roll backup, not verified on phone. Select an empty backup folder and enable media sync. After the first sync, add an image to DCIM. Compare its hash with the inbox file and the dated backup. Share a separate file manually and verify it only reaches the inbox. Make the backup folder temporarily unavailable, add another image, restore the folder and verify the pending image arrives once.
- Verify calls and messages only with an approved recipient. Use separate approvals for microphone, camera, clipboard mutation and PC power controls.
- Measure Android display change to PC display change with both screens in one high-speed camera recording. Report frame interval, sample count, median and p95 for each mode, device pair, stream resolution, frame rate and network. Repeat during rotation and congestion.
- Repeat tray, backdrop, text scaling, screen reader, high contrast and reduced motion checks on each supported desktop.
- Open the installed Windows app from the tray icon and check the web hub opens in its own app window. Close it and reopen it from the tray. Minimize it and confirm the next tray click restores the same window. Start with FORWARDCLASH_NATIVE to check the native window over bright wallpaper and its contrast. Drag a file from Explorer onto the send folder and confirm it arrives. Use only the keyboard to reach every panel and action.
- DPI scaling, not verified across scales. Run at 100, 125 and 150 percent display scale and confirm no panel is clipped, text stays sharp and the window fits the work area. Sample idle CPU with the window focused, unfocused and hidden in the tray; hidden should stay near zero.
- Panels, partly verified on a vivo I2011 (Android 13) over Wi-Fi. Verified: clipboard current text and history, copy from history to the PC clipboard, files lists, photo grid with 24 thumbnails and reload, notification list, dismiss, clear all, latest OTP copy, call history and contacts render, settings folders, preference toggle, doctor checks. Not verified: typing into a field with a physical keyboard, notification action buttons (none were offered), call dial, answer, decline and hang up, message send, mirror startup, and device row selection (fixed after the build under test).

Desktop outage recovery, 2026-12-14. Artemis showed the I2011 reporting the PC unreachable while SyncService was running. Starting Windows build 137b6cd in the tray produced a new heartbeat from that phone after 9.91 seconds. Artemis then showed Connected. The phone remained on Wi-Fi throughout. No phone interaction or pairing step was required. This is one sample.

Phone-scoped reads on the same build returned 41 conversations with owner IDs. The selected conversation returned eight messages and matched both requested IDs. The thumbnail endpoint returned a 7379 byte JPEG from the selected phone. Sending a reply and selecting between two physical phones remain unverified.

Mirror latency: not measured. Reconnection duration measures a different event.

## Native Windows window, 2026-12-15

Tested the working tree based on 1f0910b3 at 120 DPI (125%) with the production egui window, its HTTP client and two simulated phones on loopback. Windows UI Automation selected Phone B and opened Photos and Messages. Both Ring shortcuts, the header Mirror button, and the Photos and Messages reads sent B's device ID. Closing the window removed it from view. Calling the same reopen function used by the tray rebuilt the window with B still selected.

Resizing the outer window to 956 × 688 originally made the pairing card overlap This PC. After the layout change, the two cards stacked and both link buttons were visible. Against two sampled background pixels from Messages, the muted text color gave contrast ratios of 4.90 and 6.94, up from 2.23 and 3.15.

The egui input regression exercises Tab, Shift+Tab and Enter on a navigation button, a selectable row and an action button. It checks the drawn focus outline and which control activated. Some mixed navigation runs recorded an extra Ring or Mirror request. With widget tracing enabled, twelve consecutive Ring invocations produced twelve activations and twelve requests. Five rounds through Home, Photos and Messages produced the expected ten Ring and five Mirror requests for B. Three further close-and-reopen runs each produced exactly three Ring requests and one Mirror request, all for B.

Ring and Mirror now refuse an identical repeat. The window keeps the endpoint and device ID of the last one-shot command and drops the same command again inside one second (ring) or five seconds (mirror). Different phone IDs pass, and every other endpoint is untouched. Two tests cover this. The hold test checks the window, a different phone and expiry. The window-frame regression drives the real header and panels against a loopback server that counts requests, tabs ten stops to Ring phone, presses Enter, presses it again, then tabs once to Mirror and presses twice. It counts one ring and one mirror, and the ring carries the selected phone ID. Disabling the hold makes the same test count two rings, so the test exercises the defect. Repeating one press therefore can no longer produce a second command. The original capture stays unattributed: the traced runs show one activation per request, so the extra most likely came from a second activation event such as a held key, a repeated screen reader activation, or a harness that clicked twice.

ADB reported zero attached devices and zero wireless discovery entries. Physical two-phone routing, actual mirror launch and disconnect, Narrator speech, the tray icon itself, and display scaling at 100% and 150% still need hardware checks.
