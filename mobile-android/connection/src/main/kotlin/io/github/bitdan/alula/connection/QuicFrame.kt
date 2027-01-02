package io.github.bitdan.alula.connection

import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException

/** A stream starts with ChannelKind.tag, followed by length-prefixed Noise messages. */
public object QuicFrame {
    public fun write(output: DataOutputStream, bytes: ByteArray) {
        require(bytes.size in 1..65535)
        output.writeShort(bytes.size)
        output.write(bytes)
        output.flush()
    }

    public fun length(input: DataInputStream): Int {
        val size = input.readUnsignedShort()
        if (size == 0) throw IOException("Empty QUIC frame")
        return size
    }

    public fun read(input: DataInputStream): ByteArray = ByteArray(length(input)).also(input::readFully)
}
