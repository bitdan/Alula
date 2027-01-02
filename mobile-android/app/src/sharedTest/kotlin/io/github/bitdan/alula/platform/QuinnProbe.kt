package io.github.bitdan.alula.platform

import io.github.bitdan.alula.connection.QuicFrame
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream

/** Blocking calls on the same test worker. Each open replaces the previous stream. */
internal object QuinnProbe {
    init {
        System.loadLibrary("alula_quinn")
    }

    external fun connect(host: String, port: Int, certificate: ByteArray)
    external fun open()
    private external fun write(bytes: ByteArray)
    private external fun read(count: Int): ByteArray
    external fun close()

    fun exchange(message: ByteArray, tag: Byte? = null): ByteArray {
        val bytes = ByteArrayOutputStream()
        if (tag != null) bytes.write(tag.toInt())
        QuicFrame.write(DataOutputStream(bytes), message)
        write(bytes.toByteArray())
        val size = QuicFrame.length(DataInputStream(read(2).inputStream()))
        return read(size)
    }
}
