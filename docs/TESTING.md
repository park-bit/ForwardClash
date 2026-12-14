# Hardware acceptance

Each item below is not verified on the native implementation.

- Pair two fresh devices by QR and by numeric code. Reject a wrong code. Revoke a paired device. Confirm that private data stays inaccessible after revocation and restart.
- Start capture over Wi-Fi with ADB disconnected. Accept, decline and revoke Android screen capture consent. Rotate while streaming. Check hardware codec selection, playback audio and session cleanup.
- Open a wireless ADB mirror and an app window. Check keyboard focus, pointer coordinates after rotation, scroll, drops, clipboard consent, screenshot output and playable recordings.
- Disable accessibility on the phone. Verify capture still works and input stays disabled. Exercise feature switches independently with two paired phones.
- Drop the connection during a large transfer. Restore it and compare the full file hash. Test backup, sync conflicts and simultaneous edits using disposable folders.
- Camera-roll backup, not verified on phone. Select an empty backup folder and enable media sync. After the first sync, add an image to DCIM. Compare its hash with the inbox file and the dated backup. Share a separate file manually and verify it only reaches the inbox. Make the backup folder temporarily unavailable, add another image, restore the folder and verify the pending image arrives once.
- Verify calls and messages only with an approved recipient. Use separate approvals for microphone, camera, clipboard mutation and PC power controls.
- Measure Android display change to PC display change with both screens in one high-speed camera recording. Report frame interval, sample count, median and p95 for each mode, device pair, stream resolution, frame rate and network. Repeat during rotation and congestion.
- Repeat tray, backdrop, text scaling, screen reader, high contrast and reduced motion checks on each supported desktop.

Mirror latency: not measured. Reconnection duration measures a different event.
