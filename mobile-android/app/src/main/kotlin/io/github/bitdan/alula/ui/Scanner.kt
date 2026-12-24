package io.github.bitdan.alula.ui

import androidx.camera.compose.CameraXViewfinder
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.SurfaceRequest
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.lifecycle.awaitInstance
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch

/** Shows the camera until it sees a QR code. Only the text of the code leaves this function. */
@Composable
fun Scanner(modifier: Modifier, onFound: (String) -> Unit, onFailed: () -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()
    val found by rememberUpdatedState(onFound)
    val failed by rememberUpdatedState(onFailed)
    val worker = remember { Executors.newSingleThreadExecutor() }
    var request by remember { mutableStateOf<SurfaceRequest?>(null) }
    var isFound by remember { mutableStateOf(false) }
    DisposableEffect(worker) { onDispose { worker.shutdown() } }
    LaunchedEffect(owner) {
        val preview = Preview.Builder().build().apply { setSurfaceProvider { request = it } }
        val analysis = ImageAnalysis.Builder().build()
        val reader = CodeReader()
        analysis.setAnalyzer(worker) { image ->
            val text = image.use(reader::read) ?: return@setAnalyzer
            scope.launch {
                if (!isFound) {
                    isFound = true
                    found(text)
                }
            }
        }
        val provider = try {
            ProcessCameraProvider.awaitInstance(context).also { provider ->
                val hasBack = provider.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)
                val camera = if (hasBack) CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA
                provider.bindToLifecycle(owner, camera, preview, analysis)
            }
        } catch (_: IllegalArgumentException) {
            return@LaunchedEffect failed()
        } catch (_: IllegalStateException) {
            return@LaunchedEffect failed()
        }
        try {
            awaitCancellation()
        } finally {
            provider.unbind(preview, analysis)
            analysis.clearAnalyzer()
        }
    }
    Box(modifier) { request?.let { CameraXViewfinder(it) } }
}

/** For one thread. */
private class CodeReader {
    private val reader = QRCodeReader()
    private val hints = mapOf(DecodeHintType.TRY_HARDER to true)

    /** The brightness of the picture is its first plane, and all that a code needs. */
    fun read(image: ImageProxy): String? {
        val plane = image.planes[0]
        val bytes = ByteArray(plane.buffer.remaining()).also(plane.buffer::get)
        // The last line may end early.
        val data = if (bytes.size < plane.rowStride * image.height) bytes.copyOf(plane.rowStride * image.height) else bytes
        val source = PlanarYUVLuminanceSource(data, plane.rowStride, image.height, 0, 0, image.width, image.height, false)
        // Dark mode turns some codes inside out.
        return decode(BinaryBitmap(HybridBinarizer(source))) ?: decode(BinaryBitmap(HybridBinarizer(source.invert())))
    }

    private fun decode(bitmap: BinaryBitmap): String? = try {
        reader.decode(bitmap, hints).text
    } catch (_: ReaderException) {
        null
    } finally {
        reader.reset()
    }
}
