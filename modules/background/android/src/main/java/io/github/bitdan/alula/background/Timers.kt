package io.github.bitdan.alula.background

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.content.ContextCompat

/**
 * Timers that also run in the background, where React Native stops its own. Long ones wake the
 * device; short ones wait until it is awake anyway.
 */
internal class Timers(private val context: Context, private val fired: (Int) -> Unit) {
  private val handler = Handler(Looper.getMainLooper())
  private val alarms = context.getSystemService(AlarmManager::class.java)
  private val lock =
    context.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "alula:timer").apply {
      setReferenceCounted(false)
    }
  private val short = HashMap<Int, Runnable>()
  private val long = HashSet<Int>()

  private val receiver =
    object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getIntExtra(EXTRA_ID, 0)
        val isWanted = synchronized(this@Timers) { long.remove(id) }
        if (isWanted) fire(id)
      }
    }

  init {
    ContextCompat.registerReceiver(context, receiver, IntentFilter(ACTION), ContextCompat.RECEIVER_NOT_EXPORTED)
  }

  @Synchronized
  fun set(id: Int, delay: Long) {
    if (delay >= LONG_MS) {
      long.add(id)
      alarms.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + delay, alarm(id))
      return
    }
    val run = Runnable {
      val isWanted = synchronized(this) { short.remove(id) != null }
      if (isWanted) fire(id)
    }
    short[id] = run
    handler.postDelayed(run, delay)
  }

  @Synchronized
  fun clear(id: Int) {
    short.remove(id)?.let(handler::removeCallbacks)
    if (long.remove(id)) alarms.cancel(alarm(id))
  }

  @Synchronized
  fun close() {
    short.values.forEach(handler::removeCallbacks)
    short.clear()
    long.forEach { alarms.cancel(alarm(it)) }
    long.clear()
    context.unregisterReceiver(receiver)
    if (lock.isHeld) lock.release()
  }

  private fun fire(id: Int) {
    // Long enough for the app to send something and hear back.
    lock.acquire(AWAKE_MS)
    fired(id)
  }

  private fun alarm(id: Int): PendingIntent {
    val intent = Intent(ACTION).setPackage(context.packageName).putExtra(EXTRA_ID, id)
    return PendingIntent.getBroadcast(context, id, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  private companion object {
    const val ACTION = "io.github.bitdan.alula.TIMER"
    const val EXTRA_ID = "id"
    const val LONG_MS = 60_000L
    const val AWAKE_MS = 10_000L
  }
}
