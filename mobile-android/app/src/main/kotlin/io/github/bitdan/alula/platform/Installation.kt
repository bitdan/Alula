package io.github.bitdan.alula.platform

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.core.content.IntentCompat
import io.github.bitdan.alula.update.InstallResult
import java.io.File
import java.io.IOException

private const val TAG = "AlulaUpdate"

/** One attempt to replace the app with an APK. The system asks the user, every time. */
class Installation private constructor(
    private val sessionId: Int,
    private val window: () -> Activity?,
    private val finish: (InstallResult) -> Unit,
) {
    private fun report(intent: Intent) {
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) return ask(intent)
        Log.i(TAG, "Status $status: ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
        end(
            when (status) {
                PackageInstaller.STATUS_SUCCESS -> InstallResult.Done
                PackageInstaller.STATUS_FAILURE_ABORTED -> InstallResult.Cancelled
                PackageInstaller.STATUS_FAILURE_CONFLICT -> InstallResult.OtherSigner
                PackageInstaller.STATUS_FAILURE_STORAGE -> InstallResult.NoSpace
                PackageInstaller.STATUS_FAILURE_BLOCKED -> InstallResult.Blocked
                PackageInstaller.STATUS_FAILURE_INVALID -> InstallResult.Invalid
                else -> InstallResult.Failed
            },
        )
    }

    private fun ask(intent: Intent) {
        val question = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
        val shownBy = window()
        // The app was left in the meantime, and the system lets nothing open from the background.
        if (question == null || shownBy == null) return end(InstallResult.Cancelled)
        shownBy.startActivity(question)
    }

    private fun end(result: InstallResult) {
        if (current === this) current = null
        finish(result)
    }

    companion object {
        @Volatile
        private var current: Installation? = null

        /** Takes a moment: the system gets a copy of the APK. */
        fun start(context: Context, apk: File, window: () -> Activity?, finish: (InstallResult) -> Unit) {
            val installer = context.packageManager.packageInstaller
            current?.end(InstallResult.Cancelled)
            // Left over when the user walked away from the question. They hold a copy of the APK.
            for (old in installer.mySessions) runCatching { installer.abandonSession(old.sessionId) }

            var sessionId = -1
            try {
                sessionId = installer.createSession(paramsFor(context, apk))
                installer.openSession(sessionId).use { session ->
                    session.openWrite("alula.apk", 0, apk.length()).use { output ->
                        apk.inputStream().use { it.copyTo(output, 1 shl 16) }
                        session.fsync(output)
                    }
                    current = Installation(sessionId, window, finish)
                    session.commit(InstallReceiver.senderFor(context, sessionId))
                }
            } catch (problem: IOException) {
                Log.w(TAG, "Could not hand over the APK", problem)
                runCatching { installer.abandonSession(sessionId) }
                current = null
                finish(if (freeSpace(context) < apk.length() * 2) InstallResult.NoSpace else InstallResult.Failed)
            }
        }

        fun report(intent: Intent) {
            val sessionId = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
            current?.takeIf { it.sessionId == sessionId }?.report(intent)
        }

        private fun paramsFor(context: Context, apk: File) = SessionParams(SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(apk.length())
            setInstallReason(PackageManager.INSTALL_REASON_USER)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) setRequireUserAction(SessionParams.USER_ACTION_REQUIRED)
        }
    }
}

class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = Installation.report(intent)

    companion object {
        /** Mutable, because the system adds the outcome to it. It can only reach this receiver. */
        fun senderFor(context: Context, sessionId: Int) = PendingIntent.getBroadcast(
            context,
            sessionId,
            Intent(context, InstallReceiver::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0),
        ).intentSender
    }
}
