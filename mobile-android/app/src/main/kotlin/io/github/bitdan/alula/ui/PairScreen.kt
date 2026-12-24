package io.github.bitdan.alula.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.PairResult
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.PairingLink
import io.github.bitdan.alula.protocol.PairingLinkException
import io.github.bitdan.alula.protocol.parsePairingLink
import io.github.bitdan.alula.sync.PairedComputers
import kotlinx.coroutines.launch

private const val MAX_NAME = 60

/** Nothing is connected to before the user has seen the addresses and said yes. */
@Composable
fun PairScreen(paired: PairedComputers, onCancel: (() -> Unit)?, onPaired: () -> Unit) {
    var link by remember { mutableStateOf<PairingLink?>(null) }
    Box(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier.widthIn(max = 520.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(20.dp),
            Arrangement.spacedBy(12.dp),
        ) {
            val confirmed = link
            if (confirmed == null) FindLink(onCancel) { link = it } else Confirm(paired, confirmed, onCancel = { link = null }, onPaired)
        }
    }
}

@Composable
private fun FindLink(onCancel: (() -> Unit)?, onFound: (PairingLink) -> Unit) {
    val context = LocalContext.current
    val hasCamera = remember { context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    val text = rememberTextFieldState()
    var isScanning by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<Int?>(null) }
    val read = { value: String ->
        isScanning = false
        try {
            onFound(parsePairingLink(value))
        } catch (problem: PairingLinkException) {
            error = describe(problem.error)
        }
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { isGranted ->
        isScanning = isGranted
        error = if (isGranted) null else R.string.camera_denied
    }
    BackHandler(enabled = isScanning) { isScanning = false }

    Title(R.string.pair_title)
    Text(stringResource(R.string.pair_intro), color = palette.muted, fontSize = 15.sp, lineHeight = 22.sp)
    if (isScanning) {
        val onFailed = {
            isScanning = false
            error = R.string.camera_failed
        }
        Scanner(Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(12.dp)), onFound = read, onFailed)
        PlainButton(stringResource(R.string.cancel)) { isScanning = false }
    } else if (hasCamera) {
        MainButton(stringResource(R.string.scan), Modifier.fillMaxWidth()) { permission.launch(Manifest.permission.CAMERA) }
    }
    Label(R.string.paste)
    // Not kept by the keyboard: the link has a secret in it.
    val options = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Password)
    Field(text, R.string.paste, "alula://pair?…", options)
    error?.let { ErrorText(it) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SideButton(stringResource(R.string.next), enabled = text.text.isNotBlank()) {
            read(text.text.toString())
            text.clearText()
        }
        if (onCancel != null) PlainButton(stringResource(R.string.cancel), onClick = onCancel)
    }
}

@Composable
private fun Confirm(paired: PairedComputers, link: PairingLink, onCancel: () -> Unit, onPaired: () -> Unit) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val resolver = LocalContext.current.contentResolver
    val name = rememberTextFieldState(remember { Settings.Global.getString(resolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL })
    var isPairing by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<Int?>(null) }
    // Pairing cannot be taken back halfway: the code works only once.
    BackHandler { if (!isPairing) onCancel() }

    Title(R.string.confirm_title)
    Label(R.string.addresses)
    for (address in link.addresses) Text(address, fontFamily = FontFamily.Monospace, fontSize = 15.sp, lineHeight = 22.sp)
    Text(stringResource(R.string.confirm_hint), color = palette.muted, fontSize = 15.sp, lineHeight = 22.sp)
    Label(R.string.device_name)
    Field(name, R.string.device_name)
    error?.let { ErrorText(it) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        MainButton(stringResource(if (isPairing) R.string.status_connecting else R.string.connect), enabled = !isPairing) {
            isPairing = true
            error = null
            val deviceName = name.text.toString().trim().take(MAX_NAME).ifEmpty { Build.MODEL }
            scope.launch {
                val result = logic.ask { paired.pair(link, deviceName, it) }
                isPairing = false
                when (result) {
                    is PairResult.Paired -> onPaired()
                    is PairResult.Refused -> error = if (result.code == ErrorCode.PairFailed) R.string.pair_rejected else R.string.pair_failed
                    PairResult.Unreachable -> error = R.string.pair_unreachable
                }
            }
        }
        PlainButton(stringResource(R.string.cancel), enabled = !isPairing, onClick = onCancel)
    }
}

@Composable
private fun Title(text: Int) = Text(stringResource(text), Modifier.semantics { heading() }, fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.Bold)

@Composable
private fun Label(text: Int) = Text(stringResource(text), Modifier.padding(top = 8.dp), color = palette.muted, fontSize = 13.sp)

@Composable
private fun ErrorText(text: Int) =
    Text(stringResource(text), Modifier.semantics { liveRegion = LiveRegionMode.Assertive }, color = palette.danger, fontSize = 15.sp, lineHeight = 22.sp)

@Composable
private fun Field(state: TextFieldState, label: Int, placeholder: String = "", options: KeyboardOptions = KeyboardOptions.Default) {
    val shape = RoundedCornerShape(10.dp)
    val frame = Modifier.fillMaxWidth().background(palette.card, shape).border(1.dp, palette.border, shape).heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 12.dp)
    PlainField(state, stringResource(label), frame, placeholder, options = options)
}
