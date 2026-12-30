package io.github.bitdan.alula

import android.os.ParcelFileDescriptor
import androidx.activity.compose.setContent
import androidx.compose.runtime.SideEffect
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.bitdan.alula.sync.transferClock
import io.github.bitdan.alula.sync.transferDivider
import io.github.bitdan.alula.ui.rememberTransferZone
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class TransferZoneDeviceTest {
    /** Opt in on a test device with -e changeTimeZone true. */
    @Test fun visibleTransferFollowsSystemZone() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("changeTimeZone") == "true")
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        fun shell(command: String): String =
            ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command))
                .bufferedReader().use { it.readText().trim() }

        val original = shell("getprop persist.sys.timezone")
        val auto = shell("settings get global auto_time_zone")
        check(original.matches(Regex("[A-Za-z0-9_+./-]+")) && auto in listOf("0", "1"))
        val times = LinkedBlockingQueue<String>()
        ActivityScenario.launch(MainActivity::class.java).use { activity ->
            activity.onActivity {
                it.setContent {
                    val zone = rememberTransferZone()
                    val at = 1_767_283_200_000L
                    SideEffect { times.offer("${transferDivider(at, null, zone)} ${transferClock(at, zone)}") }
                }
            }
            fun expectTime(expected: String) {
                val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
                var last: String? = null
                while (last != expected && System.nanoTime() < deadline) {
                    last = times.poll(deadline - System.nanoTime(), TimeUnit.NANOSECONDS) ?: break
                }
                assertEquals(expected, last)
            }
            try {
                shell("settings put global auto_time_zone 0")
                shell("cmd alarm set-timezone Asia/Shanghai")
                expectTime("2026-01-02 00:00")
                shell("cmd alarm set-timezone Etc/UTC")
                expectTime("2026-01-01 16:00")
            } finally {
                shell("cmd alarm set-timezone $original")
                shell("settings put global auto_time_zone $auto")
            }
        }
    }
}
