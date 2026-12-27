package io.github.bitdan.alula.ui

import android.content.ClipData
import androidx.annotation.DrawableRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.LogicThread
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

// Small things that several screens are made of.

/** The part of a state that [select] gives. Only a change of that part draws anything again. [key]: what [select] depends on. */
@Composable
fun <S, T> StateFlow<S>.watch(key: Any? = null, select: (S) -> T): State<T> {
    val whole = collectAsState()
    return remember(whole, key) { derivedStateOf { select(whole.value) } }
}

/** Where connections and sessions live. */
val LocalLogic = staticCompositionLocalOf<LogicThread> { error("No logic thread") }

/** For what must not end with the page that began it. */
val LocalAppScope = staticCompositionLocalOf<CoroutineScope> { error("No scope") }

/** Shows a message until the user has read it. */
@Composable
fun rememberNotice(): (Int) -> Unit {
    var text by remember { mutableStateOf<Int?>(null) }
    text?.let { shown ->
        AlertDialog(
            onDismissRequest = { text = null },
            confirmButton = { PlainButton(stringResource(R.string.close)) { text = null } },
            text = { Text(stringResource(shown)) },
            containerColor = palette.surface,
        )
    }
    return remember { { text = it } }
}

@Composable
fun SymbolButton(
    @DrawableRes icon: Int,
    label: String,
    modifier: Modifier = Modifier,
    isFilled: Boolean = false,
    isQuiet: Boolean = false,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val colors = if (isFilled) {
        IconButtonDefaults.iconButtonColors(
            containerColor = palette.primary,
            contentColor = palette.onPrimary,
            disabledContainerColor = palette.border,
            disabledContentColor = palette.muted,
        )
    } else {
        IconButtonDefaults.iconButtonColors(
            contentColor = if (isQuiet) palette.muted else palette.text,
            disabledContentColor = if (isQuiet) palette.border else palette.muted,
        )
    }
    IconButton(onClick, modifier, enabled, colors) { Icon(painterResource(icon), label, Modifier.size(20.dp)) }
}

private val Padding = PaddingValues(horizontal = 14.dp)

@Composable
fun MainButton(label: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    val colors = ButtonDefaults.buttonColors(palette.primary, palette.onPrimary, palette.border, palette.muted)
    Button(onClick, modifier, enabled, colors = colors, contentPadding = Padding) { Text(label) }
}

@Composable
fun SideButton(label: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    val colors = ButtonDefaults.outlinedButtonColors(contentColor = palette.text, disabledContentColor = palette.muted)
    OutlinedButton(onClick, modifier, enabled, colors = colors, border = BorderStroke(1.dp, palette.border), contentPadding = Padding) { Text(label) }
}

@Composable
fun PlainButton(label: String, modifier: Modifier = Modifier, enabled: Boolean = true, color: Color = Color.Unspecified, onClick: () -> Unit) {
    TextButton(onClick, modifier, enabled, contentPadding = Padding) { Text(label, color = color) }
}

@Composable
fun rememberCopy(): (String) -> Unit {
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    return remember(clipboard, scope) {
        { text -> scope.launch { clipboard.setClipEntry(ClipData.newPlainText(null, text).toClipEntry()) } }
    }
}

/** A text box that is one field among others; the frame is the caller's. */
@Composable
fun PlainField(
    state: TextFieldState,
    label: String,
    modifier: Modifier = Modifier,
    placeholder: String = "",
    limits: TextFieldLineLimits = TextFieldLineLimits.SingleLine,
    options: KeyboardOptions = KeyboardOptions.Default,
    enabled: Boolean = true,
) {
    BasicTextField(
        state,
        modifier.semantics { contentDescription = label },
        enabled = enabled,
        lineLimits = limits,
        keyboardOptions = options,
        textStyle = TextStyle(color = palette.text, fontSize = 16.sp, lineHeight = 22.sp),
        cursorBrush = SolidColor(palette.accent),
        decorator = { field ->
            Box(contentAlignment = if (limits == TextFieldLineLimits.SingleLine) Alignment.CenterStart else Alignment.TopStart) {
                if (state.text.isEmpty()) Text(placeholder, color = palette.muted, fontSize = 16.sp, lineHeight = 22.sp, maxLines = 1)
                field()
            }
        },
    )
}

/** A text box on its own, in a frame. */
@Composable
fun Field(state: TextFieldState, label: Int, placeholder: String = "", options: KeyboardOptions = KeyboardOptions.Default) {
    val shape = RoundedCornerShape(10.dp)
    val frame = Modifier.fillMaxWidth().background(palette.card, shape).border(1.dp, palette.border, shape).heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 12.dp)
    PlainField(state, stringResource(label), frame, placeholder, options = options)
}

@Composable
fun ErrorText(text: Int) =
    Text(stringResource(text), Modifier.semantics { liveRegion = LiveRegionMode.Assertive }, color = palette.danger, fontSize = 15.sp, lineHeight = 22.sp)
