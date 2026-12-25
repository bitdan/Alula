package io.github.bitdan.alula.connection

// What this module needs from the system. Nothing here knows about threads: everything runs on one, the
// one that calls. What the system reports has to be brought there first, and never in the middle of a call.

/** The part of a WebSocket this app uses. */
public interface Socket {
    public fun send(data: ByteArray)

    public fun close()
}

public interface SocketEvents {
    public fun opened()

    /** Null stands for a text message, which the protocol does not have. */
    public fun received(data: ByteArray?)

    /** Also when it never opened, which is when [reason] says something. */
    public fun closed(reason: CloseReason)
}

/** How far a socket came that never opened. */
public enum class CloseReason {
    /** The other side said that nothing listens on this port. */
    Refused,

    /** There was no connection: no answer in time, or no way there. */
    Unreached,

    /** Something answered, but not as a WebSocket. */
    NoWebSocket,

    /** There was a connection, and it ended without an answer. Also for a socket that did open. */
    Ended,
}

public fun interface Cancellable {
    public fun cancel()
}

public interface ConnectionTools {
    public fun openSocket(url: String, events: SocketEvents): Socket

    /** Must come from the system's secure random source. */
    public fun randomBytes(length: Int): ByteArray

    public fun createId(): String

    /** Runs once after [delay] milliseconds. Must also work while the app is in the background. */
    public fun after(delay: Long, run: () -> Unit): Cancellable

    /** Milliseconds that only ever go forward, also while the device sleeps. */
    public fun uptime(): Long

    /** Unix milliseconds. */
    public fun now(): Long
}
