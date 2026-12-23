package io.github.bitdan.alula.background

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.NotificationManagerCompat
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class BackgroundModule : Module() {
  private val context: Context
    get() = appContext.reactContext?.applicationContext ?: throw Exceptions.ReactContextLost()

  private val power by lazy { context.getSystemService(PowerManager::class.java) }
  private val awake by lazy {
    power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "alula:busy").apply { setReferenceCounted(false) }
  }
  private var timers: Timers? = null

  override fun definition() = ModuleDefinition {
    Name("AlulaBackground")
    Events("onTimer", "onOpen", "onRemoved")

    OnCreate {
      timers = Timers(context) { id -> sendEvent("onTimer", mapOf("id" to id)) }
      ConnectionService.onRemoved = { sendEvent("onRemoved") }
    }

    OnDestroy {
      ConnectionService.onRemoved = null
      timers?.close()
      if (awake.isHeld) awake.release()
      ConnectionService.stop(context)
    }

    OnNewIntent { intent -> takeTag(intent)?.let { sendEvent("onOpen", mapOf("tag" to it)) } }

    /** The notification the app was started from, once. */
    Function("takeOpened") { takeTag(appContext.currentActivity?.intent) }

    Function("setChannels") { connection: String, attention: String, done: String ->
      Notices.setChannels(context, connection, attention, done)
    }

    Function("start") { text: String -> ConnectionService.start(context, text) }
    Function("stop") { ConnectionService.stop(context) }
    Function("setText") { text: String -> ConnectionService.setText(context, text) }
    Function("setAwake") { isAwake: Boolean -> setAwake(isAwake) }

    Function("setTimer") { id: Int, delay: Double -> timers?.set(id, delay.toLong()) }
    Function("clearTimer") { id: Int -> timers?.clear(id) }

    Function("notify") { tag: String, isUrgent: Boolean, title: String, body: String, summary: String ->
      val channel = if (isUrgent) Notices.ATTENTION else Notices.DONE
      Notices.show(context, tag, Notices.session(context, tag, channel, title, body, summary))
    }
    Function("cancel") { tag: String -> Notices.cancel(context, tag) }

    Function("canNotify") { NotificationManagerCompat.from(context).areNotificationsEnabled() }
    Function("isUnrestricted") { power.isIgnoringBatteryOptimizations(context.packageName) }
    Function("askUnrestricted") { askUnrestricted() }
  }

  /** A limit, in case the app never gets to say that it is over. */
  private fun setAwake(isAwake: Boolean) {
    if (isAwake) awake.acquire(MAX_AWAKE_MS) else if (awake.isHeld) awake.release()
  }

  private fun takeTag(intent: Intent?): String? {
    val tag = intent?.getStringExtra(Notices.EXTRA_TAG)
    intent?.removeExtra(Notices.EXTRA_TAG)
    return tag
  }

  @SuppressLint("BatteryLife")
  private fun askUnrestricted() {
    val activity = appContext.currentActivity ?: return
    val self = Uri.fromParts("package", context.packageName, null)
    try {
      activity.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, self))
    } catch (_: ActivityNotFoundException) {
      activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, self))
    }
  }

  private companion object {
    const val MAX_AWAKE_MS = 2 * 60 * 60 * 1000L
  }
}
