package io.github.bitdan.alula.background

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

/** Building, showing and withdrawing notifications. */
internal object Notices {
  const val CONNECTION_ID = 1
  const val EXTRA_TAG = "io.github.bitdan.alula.tag"
  private const val SESSION_ID = 2

  private const val CONNECTION = "connection"
  const val ATTENTION = "attention"
  const val DONE = "done"

  /** Names are in the user's language, so they are set again on every start. */
  fun setChannels(context: Context, connection: String, attention: String, done: String) {
    val manager = context.getSystemService(NotificationManager::class.java)
    val quiet = NotificationChannel(CONNECTION, connection, NotificationManager.IMPORTANCE_LOW)
    quiet.setShowBadge(false)
    manager.createNotificationChannel(quiet)
    manager.createNotificationChannel(NotificationChannel(ATTENTION, attention, NotificationManager.IMPORTANCE_HIGH))
    manager.createNotificationChannel(NotificationChannel(DONE, done, NotificationManager.IMPORTANCE_DEFAULT))
  }

  fun connection(context: Context, text: String): Notification =
    builder(context, CONNECTION, null)
      .setContentTitle(text)
      .setOngoing(true)
      .setSilent(true)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .build()

  /** On a locked screen that hides private content, only `summary` is seen. */
  fun session(context: Context, tag: String, channel: String, title: String, body: String, summary: String): Notification {
    val public = builder(context, channel, tag).setContentTitle(summary).build()
    return builder(context, channel, tag)
      .setContentTitle(title)
      .setContentText(body)
      .setStyle(NotificationCompat.BigTextStyle().bigText(body))
      .setSubText(summary.takeIf { it != body && it != title })
      .setAutoCancel(true)
      .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setPublicVersion(public)
      .build()
  }

  fun show(context: Context, tag: String, notification: Notification) = show(context, tag, SESSION_ID, notification)

  fun show(context: Context, id: Int, notification: Notification) = show(context, null, id, notification)

  fun cancel(context: Context, tag: String) = NotificationManagerCompat.from(context).cancel(tag, SESSION_ID)

  @SuppressLint("MissingPermission")
  private fun show(context: Context, tag: String?, id: Int, notification: Notification) {
    val manager = NotificationManagerCompat.from(context)
    if (manager.areNotificationsEnabled()) manager.notify(tag, id, notification)
  }

  private fun builder(context: Context, channel: String, tag: String?): NotificationCompat.Builder {
    val open = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: Intent()
    open.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
    if (tag != null) open.putExtra(EXTRA_TAG, tag)
    val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    return NotificationCompat.Builder(context, channel)
      .setSmallIcon(R.drawable.alula_notification)
      .setContentIntent(PendingIntent.getActivity(context, tag.hashCode(), open, flags))
  }
}
