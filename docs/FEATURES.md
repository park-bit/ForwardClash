# Feature audit

Baseline: main at 1b99e87. Yes means an implementation exists. It does not certify every device or permission combination. Partial identifies the missing part. Unknown means the cited documentation did not establish support. Android file names below are relative to android/src/dev/forwardclash/sync/.

| Feature | Phone Link | NectarLink | ForwardClash status and evidence | Action |
|---|---|---|---|---|
| Native desktop and tray | Yes | Yes | Partial. The Windows window in src/desktop/ has Home, Clipboard, Files, Photos, Messages, Notifications, Calls and Settings. src/tray.rs reopens the window. Hardware checks cover thumbnail display and call history on one Android phone. | Verify keyboard and screen reader use, live call controls and selection with two physical phones. The deck panel still needs a native port. |
| QR pairing and discovery | Yes | Yes | Yes. src/main.rs generates QR codes. src/devices.rs handles approval, discovery and token retrieval. | Preserve approval UX. Replace reusable bearer credentials. |
| Mutually authenticated encryption | Unknown | Yes | No. Api.java constructs HTTP requests. src/main.rs accepts tiny_http traffic. | Establish peer identity at pairing and require authenticated encryption for device data. |
| Per-device feature switches | Yes | Yes | Partial. DevicePermissions in src/state.rs and handlers in src/hub.rs cover selected operations. Android also has local switches in Config.java. | Test enforcement per operation and device. |
| Notifications, replies and OTP | Yes for notifications | Yes | Yes. NotifyListenerService.java, src/hub.rs and src/state.rs. | Preserve dismissal, reply actions and OTP history rules. |
| SMS, chat and contacts | Yes | Yes | Partial. PhoneBridge.java reads SMS and contacts. NotifyListenerService.java handles notification chats. Full MMS parity unverified. | Test with a consenting recipient. |
| Calls and call audio | Yes | Yes for controls | Partial. PhoneBridge.java and src/hub.rs implement call controls. PC call audio unverified. | Verify voice path separately from dial controls. |
| Clipboard and history | Device dependent | Yes | Yes. src/clip.rs, ClipState.java and SyncService.java. | Preserve exclusions, opt-in and history behavior. |
| Photos and backup | Photos yes | Yes | Partial. PhoneBridge.java serves albums. SyncService.java and Api.java flag new camera-roll uploads for backup. src/files.rs writes a dated copy when a backup folder is configured. | Verify with the companion and compare the saved bytes. |
| Files, folders and resume | Yes for sharing | Yes | Partial. src/files.rs supports offsets and staging. SyncService.java downloads files. | Test interrupted transfers and nested paths. |
| Continuous folder sync | Unknown | Yes | No. src/files.rs stages files. SyncService.java tracks completed downloads. | Add explicit folder pairs, conflict handling and delete policy. |
| Phone storage browser | Device dependent | Yes | Yes. SyncService.java gates storage requests. PhoneBridge.java lists storage. | Keep phone opt-in. |
| LocalSend interoperability | Unknown | Unknown | Yes. src/localsend.rs implements LAN discovery and sending. | Retain as a separate opt-in protocol. |
| Phone screen without ADB, hardware H.264 and playback audio | Device dependent | Yes | No. src/mirror.rs launches scrcpy. No MediaProjection or MediaCodec implementation in android/src/. | Add consent-based capture, encoding, encrypted streaming and PC decoding. |
| Wireless ADB and app windows | App windows on supported phones | Yes | Yes. src/mirror.rs handles pairing, Wi-Fi connection and scrcpy app windows. | Preserve and test after removing USB. |
| Mirror input, clipboard, drop, screenshot, rotate and recording | Partial | Yes, capability dependent | Partial. src/mirror.rs sets scrcpy options including recording. Native mirror input and renderer absent. | Verify each gesture and output in each mode. |
| Type on phone | Device dependent | Yes | Yes. src/hub.rs, src/mirror.rs and ClipAccessibilityService.java. | Respect manual accessibility switch. |
| Reverse mirror and remote input | Unknown | Yes | Partial. src/platform.rs captures the PC. RemoteActivity.java displays frames and sends input. | Measure frame rate, latency and permission behavior. |
| Camera, webcam and voice notes | Connected camera on supported systems | Yes | Partial. ContinuityCameraActivity.java, WebcamActivity.java and VoiceRecorderActivity.java provide capture, preview and uploads. | Verify virtual-camera integration separately. |
| Phone speaker, microphone and standalone audio routing | Unknown | Yes | No. WebcamActivity.java and VoiceRecorderActivity.java do not expose system audio devices. | Add opt-in streaming and platform endpoints. |
| Touchpad, air mouse, keyboard and presentations | Unknown | Yes | Yes. RemoteActivity.java sends input to src/hub.rs. | Test input focus and reconnect. |
| Deck, Find My Phone and wake | Unknown | Deck and wake documented | Yes. src/state.rs, RingActivity.java and src/platform.rs. | Preserve. |
| Link and media handoff | Partial | Yes | Partial. src/hub.rs queues link handoff and media commands. | Verify playback position handoff. |
| Timeline, palette, shelf and diagnostics | Unknown | Partial | Yes. src/ui/app.js, src/tray.rs and src/doctor.rs. | Port actions and keyboard shortcuts. |
| Automatic updates | Unknown | Yes | No in desktop code. .github/workflows/build.yml produces release checksums. | Implement authenticated update metadata and staged installation. |
| Localization | Yes | See reference guide | No catalog in src/ui/ or Android Java UI. | Extract messages before translation. |
| macOS and Linux | Windows PC | Yes | Partial. .github/workflows/build.yml includes macOS and Linux x64 tests and builds. src/platform.rs has platform-dependent implementations. | Verify desktop controls on both platforms. |
| Additional integrations | Unknown | PC peers, proximity, Linux unlock, BLE and wallpaper documented | No corresponding implementations identified in src/ or android/src/. | Specify consent and platform requirements separately. |

Comparison sources: [Microsoft setup](https://support.microsoft.com/en-gb/windows/apps/phonelink/phone-link-requirements-and-setup), [Microsoft apps](https://support.microsoft.com/en-us/windows/apps/phonelink/setting-up-apps-in-the-phone-link), [Microsoft calls](https://support.microsoft.com/en-us/windows/apps/phonelink/setting-up-calls-in-the-phone-link). Reference inventory paraphrased from the [README](https://github.com/thtbee/nectarlink/blob/fbec66486e8423796ae722ea8170774faec3186c/README.md), [user guide](https://github.com/thtbee/nectarlink/tree/fbec66486e8423796ae722ea8170774faec3186c/docs/guide) and [protocol documentation](https://github.com/thtbee/nectarlink/tree/fbec66486e8423796ae722ea8170774faec3186c/docs/protocol) by the NectarLink contributors, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Comparison uses documentation only.
