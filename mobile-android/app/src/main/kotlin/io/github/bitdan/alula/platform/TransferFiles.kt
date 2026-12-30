package io.github.bitdan.alula.platform

import android.annotation.SuppressLint
import io.github.bitdan.alula.connection.FileReader
import io.github.bitdan.alula.connection.FileWriter
import io.github.bitdan.alula.protocol.TransferLoss
import io.github.bitdan.alula.sync.FileSource
import io.github.bitdan.alula.sync.FileStore
import io.github.bitdan.alula.sync.Kept
import io.github.bitdan.alula.sync.Taken
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.io.RandomAccessFile
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

/** Where files come from and go to outside the app. Both take a while, and may throw an [IOException]. */
interface TransferOutside {
    fun open(source: FileSource): InputStream

    /** Puts [file] where the user finds it, under a name like [name], and says how to find it again. */
    fun publish(file: File, name: String): String
}

private class TextSource(val text: String) : FileSource

/** Left free, so that the rest of the device goes on working. */
private const val RESERVE = 64L * 1024 * 1024
private const val PIECE = 256 * 1024

private const val PREVIEW = ".jpg"
private const val SENT = ".out"
private const val RECEIVED = ".in"

/** While it is being copied. */
private const val COPYING = ".new"

/** Without what other apps could do without: nothing here is worth emptying their caches. */
@SuppressLint("UsableSpace")
private fun freeSpace(folder: File): Long = generateSequence(folder, File::getParentFile).first(File::exists).usableSpace

/**
 * Files of one computer on their way, in [folder]. Only for the thread of the logic; [work] runs what takes
 * long elsewhere, and [post] brings the answer back.
 */
class TransferFiles(
    private val folder: File,
    private val outside: TransferOutside,
    private val work: (() -> Unit) -> Unit,
    private val post: (() -> Unit) -> Unit,
    private val space: () -> Long = { freeSpace(folder) },
) : FileStore {
    /** What is being copied and still wanted. Looked at by [work]. */
    private val wanted: MutableSet<String> = ConcurrentHashMap.newKeySet()

    private fun file(item: String, kind: String) = File(folder, nameOf(item) + kind)

    override fun sourceOf(text: String): FileSource = TextSource(text)

    override fun take(item: String, source: FileSource, most: Long, name: String, onEnd: (Taken) -> Unit) {
        val copying = file(item, COPYING)
        val copy = file(item, SENT)
        wanted += item
        folder.mkdirs()
        work {
            val taken = copy(source, copying, most) { item in wanted }
            val isReady = taken is Taken.Ready && copying.renameTo(copy)
            if (!isReady) copying.delete()
            if (isReady && item in wanted && name.isNotEmpty() && (typeOf(name).startsWith("image/") || typeOf(name).startsWith("video/"))) {
                val preview = file(item, PREVIEW)
                saveSentPreview(copy, preview, typeOf(name).startsWith("video/"))
                if (item !in wanted) preview.delete()
            }
            post { onEnd(if (isReady || taken is Taken.Lost) taken else Taken.Lost(TransferLoss.Other)) }
        }
    }

    private fun copy(source: FileSource, to: File, most: Long, isWanted: () -> Boolean): Taken {
        val input = try {
            if (source is TextSource) source.text.byteInputStream() else outside.open(source)
        } catch (_: IOException) {
            return Taken.Lost(TransferLoss.Changed)
        }
        val digest = MessageDigest.getInstance("SHA-256")
        var size = 0L
        val piece = ByteArray(PIECE)
        try {
            input.use {
                FileOutputStream(to).use { output ->
                    while (true) {
                        val length = try {
                            input.read(piece)
                        } catch (_: IOException) {
                            return Taken.Lost(TransferLoss.Changed)
                        }
                        if (length < 0) break
                        size += length
                        if (size > most) return Taken.Lost(TransferLoss.TooLarge)
                        if (!isWanted()) return Taken.Lost(TransferLoss.Other)
                        if (space() < RESERVE) return Taken.Lost(TransferLoss.NoSpace)
                        digest.update(piece, 0, length)
                        output.write(piece, 0, length)
                    }
                }
            }
        } catch (_: IOException) {
            return Taken.Lost(TransferLoss.NoSpace)
        }
        return Taken.Ready(size, digest.hex())
    }

    override fun reader(item: String): FileReader? {
        val file = try {
            RandomAccessFile(file(item, SENT), "r")
        } catch (_: IOException) {
            return null
        }
        return object : FileReader {
            override fun read(at: Long, length: Int): ByteArray? = try {
                file.seek(at)
                ByteArray(length).also(file::readFully)
            } catch (_: IOException) {
                null
            }

            override fun close() = file.close()
        }
    }

    override fun have(item: String): Long = file(item, RECEIVED).length()

    override fun writer(item: String): FileWriter? {
        val output = try {
            folder.mkdirs()
            FileOutputStream(file(item, RECEIVED), true)
        } catch (_: IOException) {
            return null
        }
        return object : FileWriter {
            override fun append(data: ByteArray): Boolean = try {
                output.write(data)
                true
            } catch (_: IOException) {
                false
            }

            override fun close() = output.close()
        }
    }

    /** What is received is copied once more at the end: only the system may put it where the user finds it. */
    override fun hasSpace(item: String, size: Long): Boolean = space() - (size - have(item)) - size >= RESERVE

    override fun keep(item: String, name: String, sha256: String, onEnd: (Kept) -> Unit) {
        val part = file(item, RECEIVED)
        work {
            val kept = publish(part, name, sha256)
            part.delete()
            post { onEnd(kept) }
        }
    }

    private fun publish(part: File, name: String, sha256: String): Kept = try {
        if (sumOf(part) != sha256.lowercase()) Kept.Lost(TransferLoss.Mismatch) else Kept.At(outside.publish(part, name))
    } catch (_: IOException) {
        Kept.Lost(if (space() < RESERVE) TransferLoss.NoSpace else TransferLoss.Unwritable)
    }

    override fun drop(item: String, keepPreview: Boolean) {
        wanted -= item
        if (!keepPreview) file(item, PREVIEW).delete()
        // What is still being copied is deleted once that has stopped.
        for (kind in listOf(SENT, RECEIVED)) file(item, kind).delete()
    }

    override fun keepOnly(items: Set<String>, previews: Set<String>) {
        val names = items.mapTo(HashSet(), ::nameOf)
        val retained = previews.mapTo(HashSet()) { nameOf(it) + PREVIEW }
        folder.listFiles()?.filter { it.name.substringBefore('.') !in names && it.name !in retained }?.forEach(File::delete)
    }

    override fun incomingPath(item: String): String = file(item, RECEIVED).absolutePath

    override fun sentPreview(item: String): String? = file(item, PREVIEW).takeIf { it.isFile }?.absolutePath

    override fun destroy() {
        wanted.clear()
        folder.deleteRecursively()
    }
}

private fun sumOf(file: File): String {
    val digest = MessageDigest.getInstance("SHA-256")
    FileInputStream(file).use { it.pump { piece, length -> digest.update(piece, 0, length) } }
    return digest.hex()
}

fun InputStream.copyInPieces(output: OutputStream) = pump { piece, length -> output.write(piece, 0, length) }

private fun InputStream.pump(onPiece: (ByteArray, Int) -> Unit) {
    val piece = ByteArray(PIECE)
    while (true) {
        val length = read(piece)
        if (length < 0) return
        onPiece(piece, length)
    }
}

private fun MessageDigest.hex() = digest().joinToString("") { "%02x".format(it) }
