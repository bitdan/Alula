package io.github.bitdan.alula.updater

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.pm.PackageInfoCompat
import expo.modules.kotlin.Promise
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.io.File
import java.security.MessageDigest

class UpdaterModule : Module() {
  private val context: Context
    get() = appContext.reactContext?.applicationContext ?: throw Exceptions.ReactContextLost()

  override fun definition() = ModuleDefinition {
    Name("AlulaUpdater")

    Constants {
      val installed = context.packageManager.getPackageInfo(context.packageName, 0)
      mapOf(
        "versionCode" to PackageInfoCompat.getLongVersionCode(installed).toDouble(),
        "version" to installed.versionName,
        "publicKey" to BuildConfig.PUBLIC_KEY,
        "manifestUrl" to BuildConfig.MANIFEST_URL,
      )
    }

    AsyncFunction("isIntact") { uri: Uri, size: Double, sha256: String ->
      val file = File(requireNotNull(uri.path))
      file.isFile && file.length() == size.toLong() && digest(file) == sha256
    }

    Function("mayInstall") {
      Build.VERSION.SDK_INT < Build.VERSION_CODES.O || context.packageManager.canRequestPackageInstalls()
    }

    Function("askToAllow") { askToAllow() }

    /** Resolves to an InstallResult, see src/update/updater.ts. */
    AsyncFunction("install") { uri: Uri, promise: Promise ->
      Installation.start(context, File(requireNotNull(uri.path)), { appContext.currentActivity }) { promise.resolve(it) }
    }
  }

  private fun digest(file: File): String {
    val digest = MessageDigest.getInstance("SHA-256")
    file.inputStream().use { input ->
      val buffer = ByteArray(1 shl 16)
      while (true) {
        val count = input.read(buffer)
        if (count < 0) break
        digest.update(buffer, 0, count)
      }
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
  }

  private fun askToAllow() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val activity = appContext.currentActivity ?: return
    val self = Uri.fromParts("package", context.packageName, null)
    try {
      activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, self))
    } catch (_: ActivityNotFoundException) {
      activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, self))
    }
  }
}
