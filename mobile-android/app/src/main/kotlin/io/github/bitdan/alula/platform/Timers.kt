package io.github.bitdan.alula.platform

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.content.ContextCompat

private const val ACTION = "io.github.bitdan.alula.TIMER"
private const val EXTRA_ID = "id"

/** Shorter ones wait until the device is awake anyway. */
private const val WAKES_FROM = 60_000L

/** Long enough for the app to send something and hear back. */
private const val AWAKE_FOR = 10_000L

/** Timers for the logic thread. Long ones also run while the device sleeps, and wake it. */
class Timers(private val context: Context, private val thread: LogicThread) {
    private val alarms = context.getSystemService(AlarmManager::class.java)
    private val lock = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "alula:timer")
        .apply { setReferenceCounted(false) }

    // Only for the logic thread.
    private val waiting = HashMap<Int, () -> Unit>()
    private var lastId = 0

    init {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                // The device may sleep again as soon as this returns.
                lock.acquire(AWAKE_FOR)
                val id = intent.getIntExtra(EXTRA_ID, 0)
                thread.post { waiting.remove(id)?.invoke() }
            }
        }
        ContextCompat.registerReceiver(context, receiver, IntentFilter(ACTION), ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    /** Returns how to call it off. */
    fun set(delay: Long, run: () -> Unit): () -> Unit {
        if (delay < WAKES_FROM) return thread.postDelayed(delay, run)
        lastId += 1
        val id = lastId
        waiting[id] = run
        // Not exact: that needs a permission meant for clocks, and nothing here depends on the second.
        alarms.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + delay, alarm(id))
        return { if (waiting.remove(id) != null) alarms.cancel(alarm(id)) }
    }

    private fun alarm(id: Int): PendingIntent {
        val intent = Intent(ACTION).setPackage(context.packageName).putExtra(EXTRA_ID, id)
        return PendingIntent.getBroadcast(context, id, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }
}
