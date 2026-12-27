package io.github.bitdan.alula.platform

import android.annotation.SuppressLint
import android.app.ActivityManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.NotificationManagerCompat
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.notify.InView
import io.github.bitdan.alula.notify.Notifier
import io.github.bitdan.alula.notify.isBusy
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedWatcher

/** A limit, in case the app never gets to say that it is over. */
private const val MAX_AWAKE = 2 * 60 * 60 * 1000L

/** Keeps the app connected while nobody looks at it, and tells the user what happens there. Only [ended] is for any thread. */
class Background(
    private val context: Context,
    private val thread: LogicThread,
    private val paired: PairedComputers,
    private val notices: SystemNotices,
) : PairedWatcher {
    private val notifier = Notifier(paired, notices)
    private val awake = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "alula:busy")
        .apply { setReferenceCounted(false) }
    private var isForeground = false

    /** The service runs, and the connections with it. */
    private var isRunning = false
    private var isAwake = false
    private var looksAt: InView = InView.Everything

    fun setForeground(isForeground: Boolean) {
        this.isForeground = isForeground
        val state = paired.state.value
        if (isForeground) {
            stop()
            notifier.setInView(looksAt)
        } else if (state.settings.staysConnected && state.computers.isNotEmpty()) {
            notices.setConnectedTo(connectedTo(), isShown = false)
            isRunning = ConnectionService.start(context)
            // Otherwise nothing new arrives, and what is on the screen now stays seen.
            if (isRunning) notifier.setInView(InView.Nothing)
        }
        paired.setForeground(isForeground, isRunning)
        keepAwake()
    }

    /** What the window shows, as long as there is one in front. */
    fun lookAt(inView: InView) {
        looksAt = inView
        if (isForeground) notifier.setInView(inView)
    }

    /** The system or the user ended the service. */
    fun ended() = thread.post {
        if (!isRunning) return@post
        isRunning = false
        paired.setForeground(isForeground)
        keepAwake()
    }

    override fun changed(computer: PairedComputer) {
        notifier.changed(computer)
        if (!isRunning) return
        notices.setConnectedTo(connectedTo(), isShown = true)
        keepAwake()
    }

    override fun removed(id: String) {
        notifier.removed(id)
        if (paired.state.value.computers.isEmpty()) stop()
        keepAwake()
    }

    private fun stop() {
        if (!isRunning) return
        isRunning = false
        ConnectionService.stop(context)
    }

    private fun connectedTo() = paired.state.value.computers.map { it.computer.state.value }.filter { it.status == LinkStatus.Online }.map { it.name }

    /** While an agent works, the device may not sleep: it would hear of the end only minutes later. A file would not get on. */
    private fun keepAwake() {
        val isWanted = isRunning && paired.state.value.computers.any { isBusy(it.computer.state.value) || it.computer.transfers.state.value.isMoving }
        if (isAwake == isWanted) return
        isAwake = isWanted
        if (isWanted) awake.acquire(MAX_AWAKE) else if (awake.isHeld) awake.release()
    }
}

/** What the system allows. The user changes it outside the app. */
data class BackgroundLimits(
    val canNotify: Boolean,
    /** The app is cut off from the network when the device is not used for a while. */
    val isLimited: Boolean,
)

fun readBackgroundLimits(context: Context) = BackgroundLimits(
    canNotify = NotificationManagerCompat.from(context).areNotificationsEnabled(),
    isLimited = isRestricted(context) || !context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName),
)

private fun isRestricted(context: Context) = context.getSystemService(ActivityManager::class.java).isBackgroundRestricted

fun openNotificationSettings(context: Context) =
    context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))

@SuppressLint("BatteryLife")
fun askForBackground(context: Context) {
    val self = Uri.fromParts("package", context.packageName, null)
    val details = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, self)
    // The question is about saving battery only. What the user has forbidden is allowed again in the details.
    if (isRestricted(context)) return context.startActivity(details)
    try {
        context.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, self))
    } catch (_: ActivityNotFoundException) {
        context.startActivity(details)
    }
}
