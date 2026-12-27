package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.KeyPair

/**
 * Named files in the app's private storage, encrypted by whoever implements this. Nothing here throws:
 * a cache that cannot be written or read is as good as none, the computer has the real copy.
 */
public interface Store {
    /** Null when there is nothing, or nothing readable. */
    public fun read(name: String): ByteArray?

    /** Afterwards there is the old or the new content, never half of it. */
    public fun write(name: String, data: ByteArray)

    public fun remove(name: String)

    /** Deletes the key first: without it nothing that is left behind could be read. */
    public fun destroy()
}

public interface Storage {
    /** The key pair of this device, made the first time. May throw when the system's key storage fails. */
    public fun loadDevice(): KeyPair

    /** The store of one computer, or with null the one for what belongs to none. */
    public fun open(computer: String?): Store

    /** What is sent to one computer and received from it. */
    public fun files(computer: String): FileStore
}
