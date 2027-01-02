package io.github.bitdan.alula.connection

import io.github.bitdan.alula.protocol.RemoteWire

public enum class ChannelKind(public val tag: Byte) { Chat(0), Files(1) }

/** A socket delivers one complete Noise message at a time, including during the handshake. */
public fun interface ChannelTransport {
    public fun openChannel(address: String, kind: ChannelKind, events: SocketEvents): Socket
}

public interface WebSocketTransport : ChannelTransport {
    public fun openSocket(url: String, events: SocketEvents): Socket

    override fun openChannel(address: String, kind: ChannelKind, events: SocketEvents): Socket {
        val path = if (kind == ChannelKind.Files) RemoteWire.FILES_PATH else RemoteWire.PATH
        return openSocket("ws://$address$path", events)
    }
}
