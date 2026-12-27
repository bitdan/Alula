package io.github.bitdan.alula.platform

import android.util.AtomicFile
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.sync.FileStore
import io.github.bitdan.alula.sync.Storage
import io.github.bitdan.alula.sync.Store
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** Keeps small secrets with the help of the system's key storage. */
interface KeyBox {
    /** Throws [GeneralSecurityException] when the system's key storage does not work now. */
    fun seal(secret: ByteArray): ByteArray

    /** Null when it can never be opened again. Throws like [seal] when it may work later. */
    fun open(sealed: ByteArray): ByteArray?
}

private const val KEY_LENGTH = 32
private const val NONCE_LENGTH = 12
private const val TAG_BITS = 128

/**
 * Everything the app keeps, encrypted, in one folder. Each computer has a folder in it with a key of its
 * own, so that forgetting a computer needs no more than deleting its key. The keys are sealed by [box].
 */
class SealedStorage(
    private val folder: File,
    private val box: KeyBox,
    /** Too large to be encrypted as a whole, and only here until they have arrived. By a name for the computer. */
    private val transfers: (name: String) -> FileStore,
) : Storage {
    private val random = SecureRandom()

    override fun loadDevice(): KeyPair = KeyPair.from(loadKey(File(folder, "device")))

    override fun open(computer: String?): Store = SealedStore(File(folder, if (computer == null) "app" else nameOf(computer)))

    override fun files(computer: String): FileStore = transfers(nameOf(computer))

    /** Makes a new one when there is none, or none that can be opened. */
    private fun loadKey(file: File): ByteArray {
        file.readOrNull()?.let(box::open)?.takeIf { it.size == KEY_LENGTH }?.let { return it }
        val key = ByteArray(KEY_LENGTH).also(random::nextBytes)
        file.replace(box.seal(key))
        return key
    }

    private inner class SealedStore(private val folder: File) : Store {
        private val keyFile = File(folder, "key")
        private var key: SecretKeySpec? = null

        /** Null when the system's key storage does not work now: then nothing is kept, which is no reason to stop. */
        private fun key(): SecretKeySpec? = key ?: try {
            SecretKeySpec(loadKey(keyFile), "AES").also { key = it }
        } catch (_: GeneralSecurityException) {
            null
        } catch (_: IOException) {
            null
        }

        override fun read(name: String): ByteArray? {
            val sealed = File(folder, nameOf(name)).readOrNull() ?: return null
            return try {
                val cipher = cipher(Cipher.DECRYPT_MODE, sealed.copyOf(NONCE_LENGTH), name) ?: return null
                cipher.doFinal(sealed, NONCE_LENGTH, sealed.size - NONCE_LENGTH)
            } catch (_: GeneralSecurityException) {
                null
            } catch (_: IllegalArgumentException) {
                null
            }
        }

        override fun write(name: String, data: ByteArray) {
            try {
                val nonce = ByteArray(NONCE_LENGTH).also(random::nextBytes)
                val cipher = cipher(Cipher.ENCRYPT_MODE, nonce, name) ?: return
                File(folder, nameOf(name)).replace(nonce + cipher.doFinal(data))
            } catch (_: IOException) {
                // The device is full, for example.
            }
        }

        /** Bound to [name], so that one file cannot be passed off as another. */
        private fun cipher(mode: Int, nonce: ByteArray, name: String): Cipher? {
            val key = key() ?: return null
            return Cipher.getInstance("AES/GCM/NoPadding").apply {
                init(mode, key, GCMParameterSpec(TAG_BITS, nonce))
                updateAAD(name.toByteArray())
            }
        }

        override fun remove(name: String) = AtomicFile(File(folder, nameOf(name))).delete()

        override fun destroy() {
            key = null
            AtomicFile(keyFile).delete()
            folder.deleteRecursively()
        }
    }
}

/** Names may have characters that a file cannot, and say what is in it. */
internal fun nameOf(text: String): String =
    MessageDigest.getInstance("SHA-256").digest(text.toByteArray()).take(16).joinToString("") { "%02x".format(it) }

private fun File.readOrNull(): ByteArray? = try {
    AtomicFile(this).readFully()
} catch (_: FileNotFoundException) {
    null
} catch (_: IOException) {
    null
}

private fun File.replace(data: ByteArray) {
    parentFile?.mkdirs()
    val file = AtomicFile(this)
    val stream = file.startWrite()
    try {
        stream.write(data)
        file.finishWrite(stream)
    } catch (problem: IOException) {
        file.failWrite(stream)
        throw problem
    }
}
