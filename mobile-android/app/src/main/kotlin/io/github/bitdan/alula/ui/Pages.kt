package io.github.bitdan.alula.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer

// What the pages above a conversation have in common.

@Composable
fun PageHeader(title: String, note: String, onBack: (() -> Unit)?, onClose: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onBack != null) SymbolButton(R.drawable.ic_back, stringResource(R.string.back), onClick = onBack)
        Column(Modifier.weight(1f).padding(start = if (onBack == null) 12.dp else 0.dp)) {
            Text(
                title,
                Modifier.semantics { heading() },
                fontSize = 17.sp,
                lineHeight = 22.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.MiddleEllipsis,
            )
            if (note.isNotEmpty()) Text(note, color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1, overflow = TextOverflow.StartEllipsis)
        }
        PlainButton(stringResource(R.string.close), onClick = onClose)
    }
    HorizontalDivider(color = palette.border)
}

@Composable
fun Small(text: String, modifier: Modifier = Modifier) = Text(text, modifier, color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)

@Composable
fun Waiting(what: Loaded<*>) {
    Column(Modifier.padding(horizontal = 2.dp, vertical = 16.dp), Arrangement.spacedBy(8.dp)) {
        Hint(what.failure ?: stringResource(what.loading))
        if (what.failure != null && what.isOnline) SideButton(stringResource(R.string.retry), Modifier.padding(horizontal = 14.dp), onClick = what.retry)
    }
}

class Loaded<T>(val value: T?, val failure: String?, val isOnline: Boolean, @param:StringRes val loading: Int = R.string.loading_short, val retry: () -> Unit) {
    val isWaiting = value == null || failure != null
}

/** Asks when it is first shown, and again once the connection is back. What [renews] is also asked for when [reason] changes. */
@Composable
fun <T> rememberLoaded(
    computer: Computer,
    reason: Any? = null,
    renews: Boolean = false,
    whenMissing: Int = R.string.file_missing,
    @StringRes loading: Int = R.string.loading_short,
    ask: Computer.((Answer<T>) -> Unit) -> Unit,
): Loaded<T> {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    var tries by remember { mutableIntStateOf(0) }
    var value by remember { mutableStateOf<T?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(isOnline, reason, tries) {
        // Not under the eyes of somebody who is reading it.
        if (value != null && !renews) return@LaunchedEffect
        failure = null
        when (val answer = logic.ask<Answer<T>> { computer.ask(it) }) {
            is Answer.Got -> value = answer.value
            is Answer.Failed -> failure = describe(answer.result, resources, whenMissing)
        }
    }
    return Loaded(value, failure, isOnline, loading) { tries += 1 }
}
