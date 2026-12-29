package io.github.bitdan.alula.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleStartEffect
import java.time.ZoneId

/** One receiver for the visible chat. Absolute message times need no periodic timer. */
@Composable
internal fun rememberTransferZone(): ZoneId {
    val context = LocalContext.current
    var zone by remember(context) { mutableStateOf(ZoneId.systemDefault()) }
    LifecycleStartEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                zone = ZoneId.systemDefault()
            }
        }
        ContextCompat.registerReceiver(context, receiver, IntentFilter(Intent.ACTION_TIMEZONE_CHANGED), ContextCompat.RECEIVER_NOT_EXPORTED)
        // A change while the app was stopped may not have delivered a broadcast.
        zone = ZoneId.systemDefault()
        onStopOrDispose { context.unregisterReceiver(receiver) }
    }
    return zone
}
