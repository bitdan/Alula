package io.github.bitdan.alula.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Test

class PictureViewerTest {
    private val zoom = Zoom().apply {
        page = Size(400f, 400f)
        picture = Size(800f, 400f)
    }

    @Test fun pinchKeepsItsAnchorAndDoubleTapResets() {
        zoom.change(2f, Offset(100f, 200f), Offset.Zero)
        assertEquals(Offset(100f, 0f), zoom.offset)
        zoom.change(0f, Offset(300f, 120f), Offset.Zero)
        assertEquals(1f, zoom.scale)
        assertEquals(Offset.Zero, zoom.offset)
    }

    @Test fun panStaysInsideAfterResizeAndPreviewReplacement() {
        zoom.change(2f, Offset(200f, 200f), Offset(900f, 900f))
        assertEquals(Offset(200f, 0f), zoom.offset)
        zoom.page = Size(200f, 400f)
        assertEquals(Offset(100f, 0f), zoom.offset)
        zoom.picture = Size(100f, 800f)
        assertEquals(Offset.Zero, zoom.offset)
    }

    @Test fun pinchIsBounded() {
        zoom.change(20f, Offset(200f, 200f), Offset.Zero)
        assertEquals(8f, zoom.scale)
        zoom.change(0.01f, Offset(200f, 200f), Offset.Zero)
        assertEquals(1f, zoom.scale)
    }
}
