package io.github.bitdan.alula.updater

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.core.content.IntentCompat
import java.io.File
import java.io.IOException

/** One attempt to replace the app with an APK. The system asks the user, every time. */
internal class Installation private constructor(
  private val sessionId: Int,
  private val activity: () -> Activity?,
  private val finish: (String) -> Unit,
) {
  private fun report(intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) return ask(intent)
    Log.i(TAG, "Status $status: ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
    end(
      when (status) {
        PackageInstaller.STATUS_SUCCESS -> "done"
        PackageInstaller.STATUS_FAILURE_ABORTED -> "cancelled"
        PackageInstaller.STATUS_FAILURE_CONFLICT -> "signature"
        PackageInstaller.STATUS_FAILURE_STORAGE -> "space"
        PackageInstaller.STATUS_FAILURE_BLOCKED -> "blocked"
        PackageInstaller.STATUS_FAILURE_INVALID -> "invalid"
        else -> "failed"
      },
    )
  }

  private fun ask(intent: Intent) {
    val question = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
    val shownBy = activity()
    // The app was left in the meantime, and the system lets nothing open from the background.
    if (question == null || shownBy == null) return end("cancelled")
    shownBy.startActivity(question)
  }

  private fun end(result: String) {
    if (current === this) current = null
    finish(result)
  }

  companion object {
    private const val TAG = "AlulaUpdater"

    @Volatile
    private var current: Installation? = null

    fun start(context: Context, apk: File, activity: () -> Activity?, finish: (String) -> Unit) {
      val installer = context.packageManager.packageInstaller
      current?.end("cancelled")
      // Left over when the user walked away from the question. They hold a copy of the APK.
      for (old in installer.mySessions) runCatching { installer.abandonSession(old.sessionId) }

      var sessionId = -1
      try {
        sessionId = installer.createSession(paramsFor(context, apk))
        val installation = Installation(sessionId, activity, finish)
        installer.openSession(sessionId).use { session ->
          session.openWrite("alula.apk", 0, apk.length()).use { output ->
            apk.inputStream().use { it.copyTo(output, 1 shl 16) }
            session.fsync(output)
          }
          current = installation
          session.commit(InstallReceiver.senderFor(context, sessionId))
        }
      } catch (error: IOException) {
        Log.w(TAG, "Could not hand over the APK", error)
        runCatching { installer.abandonSession(sessionId) }
        current = null
        finish(if (context.filesDir.usableSpace < apk.length() * 2) "space" else "failed")
      }
    }

    fun report(intent: Intent) {
      val sessionId = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
      current?.takeIf { it.sessionId == sessionId }?.report(intent)
    }

    private fun paramsFor(context: Context, apk: File) =
      PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
        setAppPackageName(context.packageName)
        setSize(apk.length())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) setInstallReason(PackageManager.INSTALL_REASON_USER)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
          setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
        }
      }
  }
}

class InstallReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) = Installation.report(intent)

  companion object {
    /** Mutable, because the system adds the outcome to it. It can only reach this receiver. */
    fun senderFor(context: Context, sessionId: Int) =
      PendingIntent.getBroadcast(
        context,
        sessionId,
        Intent(context, InstallReceiver::class.java),
        PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0),
      ).intentSender
  }
}
