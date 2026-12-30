package io.github.bitdan.alula

import android.view.accessibility.AccessibilityNodeInfo
import androidx.activity.compose.setContent
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableStateOf
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.bitdan.alula.protocol.SchedulePlan
import io.github.bitdan.alula.ui.ScheduleEditor
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ScheduleDeviceTest {
    @Test fun weeklyScheduleKeepsThePrompt() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val automation = instrumentation.uiAutomation
        val initial = SchedulePlan(prompt = "inspect", project = "/tmp/demo")
        val plan = mutableStateOf(initial)
        ActivityScenario.launch(MainActivity::class.java).use { activity ->
            activity.onActivity {
                it.setContent { MaterialTheme { ScheduleEditor(plan.value, true) { next -> plan.value = next } } }
            }
            fun find(node: AccessibilityNodeInfo?, title: String): AccessibilityNodeInfo? {
                if (node == null) return null
                if (node.text?.toString() == title) return node
                for (i in 0 until node.childCount) find(node.getChild(i), title)?.let { return it }
                return null
            }
            fun click(label: Int) {
                val title = instrumentation.targetContext.getString(label)
                val deadline = System.nanoTime() + 10_000_000_000L
                while (System.nanoTime() < deadline) {
                    var node = find(automation.rootInActiveWindow, title)
                    while (node != null) {
                        if (node.isClickable && node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) return
                        node = node.parent
                    }
                    Thread.sleep(150)
                }
                error("Missing control: $title in ${automation.rootInActiveWindow?.packageName}")
            }
            click(R.string.sched_weekly)
            click(R.string.sched_day3)
            instrumentation.waitForIdleSync()
            assertEquals(initial.copy(repeat = "weekly:3"), plan.value)
        }
    }
}
