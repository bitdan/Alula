package io.github.bitdan.alula.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.clickable
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R

// Sheets with rows to choose from.

/** A sheet from below. With [onBack] it shows one of several pages, and going back leads to the one before. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheet(title: String, onClose: () -> Unit, onBack: (() -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    ModalBottomSheet(onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = palette.grouped, contentColor = palette.text) {
        BackHandler(enabled = onBack != null) { onBack?.invoke() }
        Row(Modifier.fillMaxWidth().padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            if (onBack != null) SymbolButton(R.drawable.ic_back, stringResource(R.string.back), onClick = onBack)
            Text(title, Modifier.weight(1f).padding(start = if (onBack == null) 24.dp else 0.dp).semantics { heading() }, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            SymbolButton(R.drawable.ic_close, stringResource(R.string.close), onClick = onClose)
        }
        content()
    }
}

@Composable
fun SheetPage(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 20.dp), Arrangement.spacedBy(16.dp), content = content)
}

/** Rows on one rounded card. */
@Composable
fun Group(title: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Column {
        if (title != null) Text(title, Modifier.padding(start = 14.dp, bottom = 6.dp).semantics { heading() }, color = palette.muted, fontSize = 13.sp)
        Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(palette.surface), content = content)
    }
}

/** Only says something. */
@Composable
fun InfoRow(label: String, value: String) = Row(
    Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 14.dp, vertical = 8.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    Text(label, Modifier.weight(1f), fontSize = 16.sp, lineHeight = 22.sp)
    Text(value, color = palette.muted, fontSize = 15.sp)
}

/** Leads somewhere, with [value] as what is chosen now. With [isChosen] it is one of several to choose from. */
@Composable
fun GroupRow(
    label: String,
    value: String? = null,
    note: String? = null,
    isChosen: Boolean? = null,
    enabled: Boolean = true,
    @DrawableRes icon: Int? = null,
    isWarning: Boolean = false,
    isDangerous: Boolean = false,
    onClick: () -> Unit,
) {
    val action = if (isChosen == null) {
        Modifier.clickable(enabled, role = Role.Button, onClick = onClick)
    } else {
        Modifier.selectable(isChosen, enabled, role = Role.RadioButton, onClick = onClick)
    }
    val color = if (isDangerous) palette.danger else if (isWarning) palette.warning else palette.text
    // Only the name fades: the note may say why it cannot be chosen.
    val fade = Modifier.alpha(if (enabled || isChosen == true) 1f else 0.45f)
    Row(
        action.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 14.dp, vertical = 8.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(painterResource(icon), null, fade.size(20.dp), color)
        Column(Modifier.weight(1f)) {
            Text(label, fade, color = color, fontSize = 16.sp, lineHeight = 22.sp)
            if (!note.isNullOrEmpty()) Text(note, color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
        }
        if (value != null) Text(value, fade.widthIn(max = 180.dp), color = palette.muted, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (isChosen == null && value != null) Icon(painterResource(R.drawable.ic_folded), null, Modifier.size(18.dp), palette.muted)
        if (isChosen == true) Icon(painterResource(R.drawable.ic_check), null, Modifier.size(20.dp), palette.accent)
    }
}

/** The part of one card that row [index] of a long list draws. */
fun cardPart(index: Int, last: Int): Shape {
    val top = if (index == 0) 14.dp else 0.dp
    val bottom = if (index == last) 14.dp else 0.dp
    return if (index in 1..<last) RectangleShape else RoundedCornerShape(top, top, bottom, bottom)
}

@Composable
fun GroupLine() = HorizontalDivider(Modifier.padding(start = 14.dp), color = palette.border)

/** [row] for each, with lines between them. */
@Composable
fun <T> GroupRows(items: List<T>, row: @Composable (T) -> Unit) = items.forEachIndexed { index, item ->
    if (index > 0) GroupLine()
    row(item)
}

@Composable
fun Hint(text: String, modifier: Modifier = Modifier) = Text(text, modifier.padding(horizontal = 14.dp), color = palette.muted, fontSize = 14.sp, lineHeight = 20.sp)

@Composable
fun SearchBox(query: TextFieldState, modifier: Modifier = Modifier, label: String = stringResource(R.string.search)) {
    Row(
        modifier.fillMaxWidth().clip(CircleShape).background(palette.surface).heightIn(min = 48.dp).padding(start = 14.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        Icon(painterResource(R.drawable.ic_search), null, Modifier.size(18.dp), palette.muted)
        PlainField(query, label, Modifier.weight(1f).padding(vertical = 8.dp), label)
        if (query.text.isNotEmpty()) SymbolButton(R.drawable.ic_close, stringResource(R.string.clear)) { query.clearText() }
    }
}
