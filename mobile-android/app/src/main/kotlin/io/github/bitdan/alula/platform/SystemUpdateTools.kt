package io.github.bitdan.alula.platform

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.util.AtomicFile
import io.github.bitdan.alula.BuildConfig
import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.protocol.ProtocolException
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.parseJson
import io.github.bitdan.alula.protocol.textOrNull
import io.github.bitdan.alula.update.FileCheck
import io.github.bitdan.alula.update.InstallResult
import io.github.bitdan.alula.update.Release
import io.github.bitdan.alula.update.SavedUpdate
import io.github.bitdan.alula.update.UpdateTools
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import okhttp3.Call
import okhttp3.Callback
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

private const val MANIFEST_TIMEOUT = 20L

/** The updater accepts no more than that either. */
private const val MAX_MANIFEST = 64 * 1024L

private const val PROGRESS_EVERY = 100L

/** Brings the network, the files and the installer of the system to the updater. */
class SystemUpdateTools(
    private val context: Context,
    private val thread: LogicThread,
    /** The window in front, if there is one. */
    private val window: () -> Activity?,
    private val saveAll: () -> Unit,
) : UpdateTools {
    private val client = OkHttpClient()
    private val worker = Executors.newSingleThreadExecutor()

    // The system may empty the cache when space is short. Then the update is downloaded again.
    private val folder = File(context.cacheDir, "updates")
    private val savedFile = AtomicFile(File(context.noBackupFilesDir, "update.json"))

    override val versionCode: Long = context.packageManager.getPackageInfo(context.packageName, 0).longVersionCode
    override val publicKey: String = BuildConfig.UPDATE_PUBLIC_KEY

    override fun now(): Long = System.currentTimeMillis()

    override fun load(): SavedUpdate = try {
        val saved = parseJson(savedFile.readFully()).fields()
        SavedUpdate(saved["checked_at"].count(), saved["manifest"].textOrNull(), saved["file"].textOrNull(), saved["hidden"].count())
    } catch (_: IOException) {
        SavedUpdate()
    } catch (_: ProtocolException) {
        SavedUpdate()
    }

    override fun save(saved: SavedUpdate) {
        val fields = mapOf(
            "checked_at" to JsonPrimitive(saved.checkedAt),
            "manifest" to JsonPrimitive(saved.manifest),
            "file" to JsonPrimitive(saved.file),
            "hidden" to JsonPrimitive(saved.hidden),
        )
        try {
            val stream = savedFile.startWrite()
            stream.write(JsonObject(fields).toString().toByteArray())
            savedFile.finishWrite(stream)
        } catch (_: IOException) {
            // Without it the app only checks again.
        }
    }

    override fun fetchManifest(onResult: (String?) -> Unit) {
        val request = Request.Builder().url(BuildConfig.UPDATE_URL).header("Cache-Control", "no-cache").build()
        val call = client.newBuilder().callTimeout(MANIFEST_TIMEOUT, TimeUnit.SECONDS).build().newCall(request)
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) = thread.post { onResult(null) }

            override fun onResponse(call: Call, response: Response) {
                val text = try {
                    response.use {
                        val source = it.body.source()
                        source.request(MAX_MANIFEST + 1)
                        source.buffer.readUtf8().takeIf { _ -> it.isSuccessful }
                    }
                } catch (_: IOException) {
                    null
                }
                thread.post { onResult(text) }
            }
        })
    }

    override fun freeSpace(): Long = freeSpace(context)

    override fun download(url: String, file: String, onProgress: (Long) -> Unit, onEnd: (Boolean) -> Unit): Cancellable {
        val call = client.newCall(Request.Builder().url(url).build())
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) = thread.post { onEnd(false) }

            override fun onResponse(call: Call, response: Response) {
                val isComplete = try {
                    response.use { it.isSuccessful && copy(it, File(folder, file), onProgress) }
                } catch (_: IOException) {
                    false
                }
                thread.post { onEnd(isComplete) }
            }
        })
        return Cancellable { call.cancel() }
    }

    private fun copy(response: Response, file: File, onProgress: (Long) -> Unit): Boolean {
        folder.mkdirs()
        val buffer = ByteArray(1 shl 16)
        var received = 0L
        var reported = 0L
        response.body.byteStream().use { input ->
            file.outputStream().use { output ->
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    output.write(buffer, 0, count)
                    received += count
                    val now = System.nanoTime() / 1_000_000
                    if (now - reported < PROGRESS_EVERY) continue
                    reported = now
                    val sofar = received
                    thread.post { onProgress(sofar) }
                }
            }
        }
        thread.post { onProgress(received) }
        return true
    }

    override fun check(file: String, release: Release, onResult: (FileCheck) -> Unit) = worker.execute {
        val apk = File(folder, file)
        val result = when {
            apk.length() != release.size || hash(apk) != release.sha256 -> FileCheck.Damaged
            else -> checkPackage(apk, release)
        }
        thread.post { onResult(result) }
    }

    private fun checkPackage(apk: File, release: Release): FileCheck {
        val packages = context.packageManager
        val found = packages.getPackageArchiveInfo(apk.path, PackageManager.GET_SIGNING_CERTIFICATES) ?: return FileCheck.Damaged
        if (found.packageName != context.packageName || found.longVersionCode != release.versionCode) return FileCheck.Damaged
        val installed = packages.getPackageInfo(context.packageName, PackageManager.GET_SIGNING_CERTIFICATES)
        return if (signersOf(found) == signersOf(installed)) FileCheck.Good else FileCheck.OtherSigner
    }

    private fun signersOf(info: PackageInfo) = info.signingInfo?.apkContentsSigners.orEmpty().toSet()

    override fun keepOnly(file: String?) {
        // What cannot be deleted now is tried again with the next start.
        folder.listFiles().orEmpty().filter { it.name != file }.forEach(File::delete)
    }

    override fun mayInstall(): Boolean = context.packageManager.canRequestPackageInstalls()

    override fun askToAllow() {
        val shownBy = window() ?: return
        val self = Uri.fromParts("package", context.packageName, null)
        try {
            shownBy.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, self))
        } catch (_: ActivityNotFoundException) {
            shownBy.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, self))
        }
    }

    override fun install(file: String, onResult: (InstallResult) -> Unit) {
        saveAll()
        worker.execute { Installation.start(context, File(folder, file), window) { result -> thread.post { onResult(result) } } }
    }
}

/** Without what the system could get by emptying the caches of other apps: an update is not worth that. */
@SuppressLint("UsableSpace")
internal fun freeSpace(context: Context): Long = context.cacheDir.usableSpace

/** Empty when it cannot be read. */
private fun hash(file: File): String = try {
    val digest = MessageDigest.getInstance("SHA-256")
    file.inputStream().use { input ->
        val buffer = ByteArray(1 shl 16)
        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            digest.update(buffer, 0, count)
        }
    }
    digest.digest().joinToString("") { "%02x".format(it) }
} catch (_: IOException) {
    ""
}
