package io.github.bitdan.alula.platform

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import io.github.bitdan.alula.MainActivity
import io.github.bitdan.alula.R
import io.github.bitdan.alula.notify.NoticeKind
import io.github.bitdan.alula.notify.NoticeSink
import io.github.bitdan.alula.notify.ReceivedNotice
import io.github.bitdan.alula.notify.SessionNotice
import io.github.bitdan.alula.notify.SessionPlace
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.sync.safeFileName
import io.github.bitdan.alula.ui.agentName
import io.github.bitdan.alula.ui.titleOf

const val CONNECTION_NOTICE = 1
private const val SESSION_NOTICE = 2
private const val RECEIVED_NOTICE = 3

private const val CONNECTION = "connection"
private const val ATTENTION = "attention"
private const val DONE = "done"
private const val RECEIVED = "received"

private const val EXTRA_COMPUTER = "io.github.bitdan.alula.computer"
private const val EXTRA_SESSION = "io.github.bitdan.alula.session"

private const val MAX_LENGTH = 400

/** Shows and withdraws the notifications of the system. */
class SystemNotices(private val context: Context) : NoticeSink {
    private val manager = NotificationManagerCompat.from(context)

    @Volatile
    private var connectedTo = emptyList<String>()

    init {
        // Whatever an earlier process left is not looked after any more.
        manager.cancelAll()
    }

    /** Names are in the user's language, so they are set again on every start. */
    fun setChannels() {
        val quiet = NotificationChannel(CONNECTION, context.getString(R.string.channel_connection), NotificationManager.IMPORTANCE_LOW)
        quiet.setShowBadge(false)
        manager.createNotificationChannel(quiet)
        manager.createNotificationChannel(NotificationChannel(ATTENTION, context.getString(R.string.channel_attention), NotificationManager.IMPORTANCE_HIGH))
        manager.createNotificationChannel(NotificationChannel(RECEIVED, context.getString(R.string.received_files), NotificationManager.IMPORTANCE_DEFAULT))
        manager.createNotificationChannel(NotificationChannel(DONE, context.getString(R.string.channel_done), NotificationManager.IMPORTANCE_DEFAULT))
    }

    /** What the system shows as long as the app stays connected in the background. */
    fun connection(): Notification {
        val names = connectedTo
        val text = if (names.isEmpty()) context.getString(R.string.connection_lost) else context.getString(R.string.connected_to, names.joinToString())
        return builder(CONNECTION)
            .setContentTitle(text)
            .setOngoing(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .build()
    }

    /** [isShown]: the notification is there now, so it changes with this. */
    fun setConnectedTo(names: List<String>, isShown: Boolean) {
        if (connectedTo == names) return
        connectedTo = names
        if (isShown) post(null, CONNECTION_NOTICE, connection())
    }

    override fun show(notice: SessionNotice) {
        val channel = if (notice.kind == NoticeKind.Done) DONE else ATTENTION
        val summary = summaryOf(notice)
        val body = notice.card?.let(::textOf) ?: summary
        val title = notice.title.ifEmpty { summary }
        // All that is seen on a locked screen that hides private content.
        val public = builder(channel, tagOf(notice.place), notice.place.computer, notice.place.session).setContentTitle(summary).build()
        val notification = builder(channel, tagOf(notice.place), notice.place.computer, notice.place.session)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setSubText(summary.takeIf { it != body && it != title })
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .build()
        post(tagOf(notice.place), SESSION_NOTICE, notification)
    }

    override fun withdraw(place: SessionPlace) = manager.cancel(tagOf(place), SESSION_NOTICE)

    override fun show(notice: ReceivedNotice) {
        val summary = context.getString(R.string.notice_received, notice.name, notice.count)
        val latest = when (val content = notice.latest) {
            is TransferContent.Text -> content.text.take(MAX_LENGTH)
            is TransferContent.File -> safeFileName(content.name)
            TransferContent.Unknown -> ""
        }
        val public = builder(RECEIVED, notice.computer, notice.computer).setContentTitle(summary).build()
        val notification = builder(RECEIVED, notice.computer, notice.computer)
            .setContentTitle(summary)
            .setContentText(latest)
            .setStyle(NotificationCompat.BigTextStyle().bigText(latest))
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .build()
        post(notice.computer, RECEIVED_NOTICE, notification)
    }

    override fun withdrawReceived(computer: String) = manager.cancel(computer, RECEIVED_NOTICE)

    private fun summaryOf(notice: SessionNotice): String {
        val text = when (notice.kind) {
            NoticeKind.Asking -> R.string.notice_asking
            NoticeKind.Failed -> R.string.notice_failed
            NoticeKind.Done -> R.string.notice_done
        }
        return context.getString(text, agentName(notice.agent))
    }

    private fun textOf(card: CardContent): String {
        val kind = context.getString(titleOf(card))
        val detail = detailOf(card)
        val text = if (detail.isEmpty()) kind else context.getString(R.string.notice_detail, kind, detail)
        return if (text.length > MAX_LENGTH) "${text.take(MAX_LENGTH)}…" else text
    }

    @SuppressLint("MissingPermission")
    private fun post(tag: String?, id: Int, notification: Notification) {
        if (manager.areNotificationsEnabled()) manager.notify(tag, id, notification)
    }

    /** Tapped, it leads to the [session], or to the chat with the [computer]. */
    private fun builder(channel: String, tag: String? = null, computer: String? = null, session: String? = null): NotificationCompat.Builder {
        // The same as from the home screen, so that it leads to the window that is there already.
        val open = Intent(context, MainActivity::class.java)
            .setAction(Intent.ACTION_MAIN)
            .addCategory(Intent.CATEGORY_LAUNCHER)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        // The system tells such intents apart by the identifier, not by the extras.
        if (computer != null) open.setIdentifier(tag).putExtra(EXTRA_COMPUTER, computer).putExtra(EXTRA_SESSION, session)
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notice)
            .setContentIntent(PendingIntent.getActivity(context, 0, open, flags))
    }
}

/** Where a notification leads: to a session, or to the chat with the computer when [session] is null. */
class NoticePlace(val computer: String, val session: String?)

/** That of the notification that was tapped. Once: the window keeps its intent. */
fun takePlace(intent: Intent): NoticePlace? {
    val computer = intent.getStringExtra(EXTRA_COMPUTER)
    val session = intent.getStringExtra(EXTRA_SESSION)
    intent.removeExtra(EXTRA_COMPUTER)
    intent.removeExtra(EXTRA_SESSION)
    // Opened again from the recent apps, the system brings the old intent along.
    if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
    return computer?.let { NoticePlace(it, session) }
}

private fun tagOf(place: SessionPlace) = "${place.computer}/${place.session}"

private fun detailOf(card: CardContent): String = when (card) {
    is CardContent.Command -> card.command
    is CardContent.Files -> card.files.joinToString("\n") { it.path }
    is CardContent.Questions -> card.questions.joinToString("\n") { it.question }
    is CardContent.Tool -> card.name
    is CardContent.Delegation -> card.title
    // Such a command may hold secrets, and it needs a careful look in the app anyway.
    is CardContent.Setup -> ""
    is CardContent.Permissions, is CardContent.Plan, is CardContent.Computer -> ""
}
