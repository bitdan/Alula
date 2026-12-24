package io.github.bitdan.alula.platform

import android.os.Handler
import android.os.HandlerThread
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine

/** The one thread that connections, sessions and saving run on. They take no locks, so nothing else may touch them. */
class LogicThread {
    private val handler = Handler(HandlerThread("logic").apply { start() }.looper)

    /** Runs [action] there, in the order of the calls. */
    fun post(action: () -> Unit) {
        handler.post(action)
    }

    /** Returns how to call it off. */
    fun postDelayed(delay: Long, action: () -> Unit): () -> Unit {
        val runnable = Runnable(action)
        handler.postDelayed(runnable, delay)
        return { handler.removeCallbacks(runnable) }
    }

    /** Runs [start] there and waits, wherever the caller is, until it gives an answer. */
    suspend fun <T> ask(start: (answer: (T) -> Unit) -> Unit): T = suspendCancellableCoroutine { waiting ->
        post { start { if (waiting.isActive) waiting.resume(it) } }
    }
}
