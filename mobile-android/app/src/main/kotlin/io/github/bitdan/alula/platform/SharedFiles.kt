package io.github.bitdan.alula.platform

import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore.Downloads
import android.provider.MediaStore.MediaColumns
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.IntentCompat
import androidx.core.net.toUri
import io.github.bitdan.alula.sync.FileSource
import java.io.File
import java.io.FileInputStream
import java.io.IOException
import java.io.InputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// Files of the system and of other apps.

private const val ANY_TYPE = "application/octet-stream"

/** Received files are in this folder of the system's downloads. */
private const val FOLDER = "Alula"

class UriSource(val uri: Uri) : FileSource

/** A file that the user chose. [size] is null when the app that has it does not say. */
class ChosenFile(val name: String, val size: Long?, val source: FileSource)

/** What another app shares. */
class SharedContent(val text: String?, val files: List<Uri>)

class SystemFiles(context: Context) : TransferOutside {
    private val resolver = context.contentResolver

    override fun open(source: FileSource): InputStream = guarded { resolver.openInputStream((source as UriSource).uri) }

    override fun publish(file: File, name: String): String {
        val values = ContentValues().apply {
            put(MediaColumns.DISPLAY_NAME, name)
            put(MediaColumns.MIME_TYPE, typeOf(name))
            put(MediaColumns.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/$FOLDER")
            // Nobody else sees it before it is complete.
            put(MediaColumns.IS_PENDING, 1)
        }
        // The system finds another name when this one is taken.
        val uri = guarded { resolver.insert(Downloads.EXTERNAL_CONTENT_URI, values) }
        try {
            guarded { resolver.openOutputStream(uri) }.use { output -> FileInputStream(file).use { it.copyInPieces(output) } }
            guarded { resolver.update(uri, ContentValues().apply { put(MediaColumns.IS_PENDING, 0) }, null, null).takeIf { it > 0 } }
        } catch (problem: IOException) {
            runCatching { resolver.delete(uri, null, null) }
            throw problem
        }
        return uri.toString()
    }

    /** Whatever goes wrong on the other side reaches this one as an exception of some kind. */
    private fun <T : Any> guarded(action: () -> T?): T = try {
        action() ?: throw IOException("Nothing there")
    } catch (problem: RuntimeException) {
        throw IOException(problem)
    }
}

/** With a type that does not belong to the ending, the system would add another ending. */
internal fun typeOf(name: String): String =
    MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: ANY_TYPE

/** Asks the app that has the file, which may take a while. */
suspend fun describeFile(context: Context, uri: Uri): ChosenFile = withContext(Dispatchers.IO) {
    var name: String? = null
    var size: Long? = null
    try {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { row ->
            if (row.moveToFirst()) {
                name = row.column(OpenableColumns.DISPLAY_NAME)?.let(row::getString)
                size = row.column(OpenableColumns.SIZE)?.let(row::getLong)?.takeIf { it > 0 }
            }
        }
    } catch (_: RuntimeException) {
        // It is tried all the same.
    }
    ChosenFile(name?.ifBlank { null } ?: nameFor(context.contentResolver, uri), size, UriSource(uri))
}

private fun Cursor.column(name: String): Int? = getColumnIndex(name).takeIf { it >= 0 && !isNull(it) }

private fun nameFor(resolver: ContentResolver, uri: Uri): String {
    val last = uri.lastPathSegment?.substringAfterLast('/')?.ifBlank { null } ?: "file"
    val type = runCatching { resolver.getType(uri) }.getOrNull()
    val ending = type?.let(MimeTypeMap.getSingleton()::getExtensionFromMimeType)
    return if ('.' in last || ending == null) last else "$last.$ending"
}

/** What another app shares with this one. Once: the window keeps its intent. */
fun takeShared(context: Context, intent: Intent): SharedContent? {
    if (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE) return null
    val isAgain = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
    val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.ifBlank { null }
    val files = if (intent.action == Intent.ACTION_SEND) {
        listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
    } else {
        IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
    }
    intent.action = Intent.ACTION_MAIN
    intent.removeExtra(Intent.EXTRA_TEXT)
    intent.removeExtra(Intent.EXTRA_STREAM)
    if (isAgain) return null
    // Another app must not be able to have this one read its own files.
    val foreign = files.filter { it.scheme == ContentResolver.SCHEME_CONTENT && it.authority?.substringAfter('@')?.startsWith(context.packageName) == false }
    return if (text == null && foreign.isEmpty()) null else SharedContent(text, foreign)
}

/** Where the system lists what was downloaded. False when nothing can show it. */
fun openDownloads(context: Context): Boolean = try {
    context.startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
    true
} catch (_: ActivityNotFoundException) {
    false
}

enum class OpenResult { Opened, Missing, NoApp }

/** [place] is what [SystemFiles.publish] gave. */
suspend fun openReceived(context: Context, place: String, name: String): OpenResult =
    show(context, place) { uri -> Intent(Intent.ACTION_VIEW).setDataAndType(uri, typeOf(name)) }

suspend fun shareReceived(context: Context, place: String, name: String): OpenResult = show(context, place) { uri ->
    val send = Intent(Intent.ACTION_SEND).setType(typeOf(name)).putExtra(Intent.EXTRA_STREAM, uri)
    send.clipData = android.content.ClipData.newRawUri(null, uri)
    Intent.createChooser(send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null)
}

private suspend fun show(context: Context, place: String, intentFor: (Uri) -> Intent): OpenResult {
    val uri = place.toUri()
    val isThere = withContext(Dispatchers.IO) {
        runCatching { context.contentResolver.openFileDescriptor(uri, "r")?.close() != null }.getOrDefault(false)
    }
    if (!isThere) return OpenResult.Missing
    return try {
        context.startActivity(intentFor(uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        OpenResult.Opened
    } catch (_: ActivityNotFoundException) {
        OpenResult.NoApp
    }
}
