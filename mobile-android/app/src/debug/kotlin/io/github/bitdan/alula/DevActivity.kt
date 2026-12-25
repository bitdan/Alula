package io.github.bitdan.alula

import android.os.Bundle
import android.os.Parcel
import java.io.File

/**
 * What `gradlew -t :app:dev` opens. The system forgets where the user was when an app is installed again, so
 * this keeps it in a file: after a change you are back on the same page, scrolled to the same place.
 */
class DevActivity : MainActivity() {
    private val kept get() = File(noBackupFilesDir, "dev-state")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState ?: takeKept())
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        val parcel = Parcel.obtain()
        // What cannot be written, such as a binder, only costs the place.
        runCatching {
            parcel.writeBundle(outState)
            kept.writeBytes(parcel.marshall())
        }
        parcel.recycle()
    }

    /** Only once: if the new code cannot read it and crashes, the next start is a fresh one. */
    private fun takeKept(): Bundle? {
        val bytes = runCatching { kept.readBytes() }.getOrNull() ?: return null
        kept.delete()
        val parcel = Parcel.obtain()
        parcel.unmarshall(bytes, 0, bytes.size)
        parcel.setDataPosition(0)
        return parcel.readBundle(classLoader).also { parcel.recycle() }
    }
}
