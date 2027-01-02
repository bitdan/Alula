package io.github.bitdan.alula

import android.graphics.Bitmap
import android.view.accessibility.AccessibilityNodeInfo
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.ui.Modifier
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.bitdan.alula.protocol.ArchiveMessage
import io.github.bitdan.alula.protocol.ArchivePreview
import io.github.bitdan.alula.protocol.ArchivedSession
import io.github.bitdan.alula.sync.PairedSettings
import io.github.bitdan.alula.ui.AlulaTheme
import io.github.bitdan.alula.ui.ArchivePreviewContent
import io.github.bitdan.alula.ui.palette
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ArchivePreviewDeviceTest {
    @Test fun previewHasMessagesButNoEditor() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val automation = instrumentation.uiAutomation
        val session = ArchivedSession("1", "移动端聊天导航", "codex", "demo", null, null, 1L, emptySet())
        val messages = listOf(
            ArchiveMessage(true, "归档里的会话可以直接查看吗？"),
            ArchiveMessage(false, "可以。点一下会话就能查看历史消息，不会把它移回聊天列表。"),
            ArchiveMessage(true, "如果我想接着聊呢？"),
            ArchiveMessage(false, "返回归档列表，长按会话，选择「取消归档并打开」。"),
        )
        ActivityScenario.launch(MainActivity::class.java).use { activity ->
            activity.onActivity {
                it.setContent {
                    AlulaTheme(PairedSettings()) {
                        Box(Modifier.fillMaxSize().background(palette.grouped).safeDrawingPadding()) {
                            ArchivePreviewContent(session, ArchivePreview(messages, false), null, true, {}, {})
                        }
                    }
                }
            }
            fun nodes(node: AccessibilityNodeInfo): List<AccessibilityNodeInfo> =
                listOf(node) + (0 until node.childCount).mapNotNull { node.getChild(it) }.flatMap(::nodes)
            val deadline = System.nanoTime() + 10_000_000_000L
            val label = instrumentation.targetContext.getString(R.string.archive_preview)
            while (System.nanoTime() < deadline) {
                val visible = automation.rootInActiveWindow?.let(::nodes).orEmpty()
                if (visible.any { it.text?.toString() == label } && visible.any { it.text?.toString() == messages.first().text }) {
                    assertTrue(visible.any { it.text?.toString() == messages[1].text })
                    assertFalse(visible.any { it.isEditable })
                    if (InstrumentationRegistry.getArguments().getString("capturePreview") == "true") {
                        instrumentation.targetContext.openFileOutput("archive-preview.png", 0).use { output ->
                            automation.takeScreenshot().compress(Bitmap.CompressFormat.PNG, 100, output)
                        }
                    }
                    return
                }
                Thread.sleep(150)
            }
            error("Preview did not appear")
        }
    }
}
