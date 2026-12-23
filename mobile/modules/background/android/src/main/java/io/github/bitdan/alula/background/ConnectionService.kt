package io.github.bitdan.alula.background

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/** Does nothing itself: while it runs, the system lets the app keep its connection in the background. */
class ConnectionService : Service() {
  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // Also before stopping: a service started for the foreground must get there, or the app is killed.
    val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING else 0
    try {
      ServiceCompat.startForeground(this, Notices.CONNECTION_ID, Notices.connection(this, text), type)
    } catch (_: IllegalStateException) {
      // Not allowed any more: the app was in the background for too long.
      stop(startId)
      return START_NOT_STICKY
    }
    isRunning = true
    if (intent?.action == ACTION_STOP) stop(startId)
    return START_NOT_STICKY
  }

  /** The app was swiped away. Its process may live on for a while, so it has to be told to stop trying. */
  override fun onTaskRemoved(rootIntent: Intent?) {
    onRemoved?.invoke()
    stop(ANY)
  }

  override fun onDestroy() {
    isRunning = false
    super.onDestroy()
  }

  override fun onBind(intent: Intent?): IBinder? = null

  /** Goes on when it was started again after `startId`: the app may come to the front only for a moment. */
  private fun stop(startId: Int) {
    isRunning = false
    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    stopSelf(startId)
  }

  companion object {
    private const val ACTION_STOP = "stop"
    private const val ANY = -1

    @Volatile
    var onRemoved: (() -> Unit)? = null

    @Volatile
    private var isRunning = false

    @Volatile
    private var text = ""

    /** False when the system refuses. */
    fun start(context: Context, text: String): Boolean {
      this.text = text
      return try {
        ContextCompat.startForegroundService(context, Intent(context, ConnectionService::class.java))
        true
      } catch (_: IllegalStateException) {
        false
      }
    }

    fun stop(context: Context) {
      val intent = Intent(context, ConnectionService::class.java)
      try {
        // Handled after a start that is still on its way.
        context.startService(intent.setAction(ACTION_STOP))
      } catch (_: IllegalStateException) {
        context.stopService(intent)
      }
    }

    fun setText(context: Context, text: String) {
      if (this.text == text) return
      this.text = text
      if (isRunning) Notices.show(context, Notices.CONNECTION_ID, Notices.connection(context, text))
    }
  }
}
