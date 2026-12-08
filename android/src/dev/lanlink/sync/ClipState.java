package dev.lanlink.sync;

/** Values shared between the sync service and the accessibility bridge. */
final class ClipState {
    /** Text this app wrote to the phone clipboard, so its own event is ignored. */
    static volatile String lastApplied = "";
    /** Last text the phone copied and we sent to the PC. */
    static volatile String lastPushed = "";

    private ClipState() {
    }
}
