package io.github.bitdan.alula.ui

import android.text.format.Formatter
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.ChangeKind
import io.github.bitdan.alula.protocol.ChangedFile
import io.github.bitdan.alula.protocol.Changes
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.FileContent
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.DiffMark
import io.github.bitdan.alula.sync.FileLink
import io.github.bitdan.alula.sync.diffMark
import io.github.bitdan.alula.sync.textLines

// What a session changed, and the files in its folder. Only to look at.

/** Opens a file that the conversation speaks of. Null when this device can not. */
val LocalOpenFile = staticCompositionLocalOf<((FileLink) -> Unit)?> { null }

/** Every line is a text of its own, so each has to keep its full height. */
private val LineStyle = CodeStyle.copy(lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None))

sealed interface FilesPage {
    data object List : FilesPage
    data class Diff(val file: ChangedFile) : FilesPage
    data class Text(val file: FileLink) : FilesPage
}

/** Above everything else, beginning with [first]. */
@Composable
fun FilesView(computer: Computer, sessionKey: String, first: FilesPage, onClose: () -> Unit) {
    val mayRead by computer.state.watch { it.access != Access.Read }
    val state by computer.state.watch { it.find(sessionKey)?.session?.state }
    var pages by remember { mutableStateOf(listOf(first)) }
    val page = pages.last()
    val back = { pages = pages.dropLast(1) }
    // Stays while something in it is looked at.
    val list = rememberLazyListState()
    val changes = if (first == FilesPage.List) rememberLoaded<Changes>(computer, state, renews = true, whenMissing = R.string.missing) { getChanges(sessionKey, it) } else null

    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        BackHandler(pages.size > 1, back)
        Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) {
            Column(Modifier.safeDrawingPadding()) {
                Header(page, if (pages.size > 1) back else null, onClose)
                key(page) {
                    when (page) {
                        FilesPage.List -> if (changes != null) ChangesList(changes, list) { pages = pages + FilesPage.Diff(it) }
                        is FilesPage.Diff -> {
                            val file = page.file
                            val open = { pages = pages + FilesPage.Text(FileLink(file.path, null)) }
                            DiffPage(rememberLoaded<FileContent>(computer) { getDiff(sessionKey, file.path, it) }, file, open.takeIf { mayRead && file.change != ChangeKind.Delete })
                        }
                        is FilesPage.Text -> TextPage(rememberLoaded<FileContent>(computer) { readFile(sessionKey, page.file.path, it) }, page.file.line)
                    }
                }
            }
        }
    }
}

@Composable
private fun Header(page: FilesPage, onBack: (() -> Unit)?, onClose: () -> Unit) {
    val path = when (page) {
        FilesPage.List -> null
        is FilesPage.Diff -> page.file.path
        is FilesPage.Text -> page.file.path
    }
    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onBack != null) SymbolButton(R.drawable.ic_back, stringResource(R.string.back), onClick = onBack)
        Column(Modifier.weight(1f).padding(start = if (onBack == null) 12.dp else 0.dp)) {
            Text(
                path?.let(::fileName) ?: stringResource(R.string.changes),
                Modifier.semantics { heading() },
                fontSize = 17.sp,
                lineHeight = 22.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.MiddleEllipsis,
            )
            val folder = path?.let(::folderOf).orEmpty()
            if (folder.isNotEmpty()) Text(folder, color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1, overflow = TextOverflow.StartEllipsis)
        }
        PlainButton(stringResource(R.string.close), onClick = onClose)
    }
    HorizontalDivider(color = palette.border)
}

@Composable
private fun ChangesList(changes: Loaded<Changes>, list: LazyListState, onOpen: (ChangedFile) -> Unit) {
    val known = changes.value
    LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = 20.dp)) {
        if (changes.isWaiting) item(key = "waiting") { Waiting(changes) }
        if (known == null) return@LazyColumn
        val base = known.base
        item(key = "about") {
            val about = when {
                base != null && known.files.isEmpty() -> stringResource(R.string.no_changes_since, base)
                base != null -> stringResource(R.string.changes_since, base)
                known.files.isEmpty() -> stringResource(R.string.no_changes)
                else -> stringResource(R.string.changes_noted)
            }
            Hint(about, Modifier.padding(horizontal = 2.dp, vertical = 10.dp))
        }
        items(known.files) { ChangedRow(it, onOpen) }
        if (known.more) item(key = "more") { Hint(stringResource(R.string.more_changes), Modifier.padding(horizontal = 2.dp, vertical = 12.dp)) }
    }
}

@Composable
private fun ChangedRow(file: ChangedFile, onOpen: (ChangedFile) -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(enabled = !file.isOutside, role = Role.Button) { onOpen(file) }
            .heightIn(min = 60.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        Arrangement.spacedBy(3.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                fileName(file.path),
                Modifier.weight(1f),
                color = if (file.isOutside) palette.muted else palette.text,
                fontSize = 16.sp,
                lineHeight = 22.sp,
                maxLines = 1,
                overflow = TextOverflow.MiddleEllipsis,
            )
            Counts(file)
        }
        Small(listOf(stringResource(describe(file.change)), folderOf(file.path)).filter { it.isNotEmpty() }.joinToString(" · "))
        file.from?.let { Small(stringResource(R.string.renamed_from, it)) }
        if (file.isGuess) Small(stringResource(R.string.change_guess))
        if (file.isOutside) Small(stringResource(R.string.change_outside))
    }
    HorizontalDivider(Modifier.padding(start = 16.dp), color = palette.border)
}

@Composable
private fun Small(text: String) = Text(text, color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)

@Composable
private fun Counts(file: ChangedFile) {
    file.added?.let { Text("+$it", color = palette.ok, fontSize = 13.sp) }
    file.deleted?.let { Text("−$it", color = palette.danger, fontSize = 13.sp) }
}

@Composable
private fun DiffPage(diff: Loaded<FileContent>, file: ChangedFile, onOpen: (() -> Unit)?) {
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 16.dp, end = 4.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Text(stringResource(describe(file.change)), color = palette.muted, fontSize = 13.sp)
        Counts(file)
        Box(Modifier.weight(1f))
        if (onOpen != null) PlainButton(stringResource(R.string.open_file), onClick = onOpen)
    }
    HorizontalDivider(color = palette.border)
    val lines = remember(diff.value) { textLines(diff.value?.text.orEmpty()) }
    ContentView(diff, R.string.diff_empty, rememberLazyListState()) {
        items(lines) { line ->
            // Color is not the only sign: every line keeps its + or -.
            val color = when (if (line.number == null) DiffMark.Same else diffMark(line.text)) {
                DiffMark.Place -> palette.accent
                DiffMark.Added -> palette.ok
                DiffMark.Deleted -> palette.danger
                DiffMark.Same -> palette.text
            }
            Text(line.text, Modifier.fillMaxWidth().padding(horizontal = 12.dp), color = color, style = LineStyle)
        }
    }
}

@Composable
private fun TextPage(file: Loaded<FileContent>, line: Int?) {
    val content = file.value
    val lines = remember(content) { textLines(content?.text.orEmpty()) }
    // A few lines above it, to see where it is.
    val list = remember(content) { LazyListState(maxOf(0, lines.indexOfFirst { it.number == line } - 3)) }
    val widest = (lines.lastOrNull { it.number != null }?.number ?: 1).toString()
    ContentView(file, R.string.file_empty, list) {
        items(lines) { row ->
            Row(Modifier.fillMaxWidth().background(if (row.number != null && row.number == line) palette.selected else Color.Transparent).padding(end = 12.dp)) {
                DisableSelection {
                    Box(Modifier.alignByBaseline().padding(start = 8.dp), Alignment.TopEnd) {
                        // Takes the room that every number has, at any size of the letters.
                        Text(widest, Modifier.alpha(0f).clearAndSetSemantics {}, style = LineStyle)
                        Text(row.number?.toString().orEmpty(), color = palette.muted, style = LineStyle)
                    }
                }
                Text(row.text, Modifier.weight(1f).alignByBaseline().padding(start = 10.dp), style = LineStyle)
            }
        }
    }
}

/** The lines, or why there are none. */
@Composable
private fun ContentView(content: Loaded<FileContent>, whenEmpty: Int, list: LazyListState, lines: LazyListScope.() -> Unit) {
    val known = content.value ?: return Waiting(content)
    val unseen = known.unseen
    val instead = if (unseen != null) describe(unseen) else whenEmpty.takeIf { known.text.isEmpty() }
    if (instead != null) return Hint(stringResource(instead), Modifier.padding(horizontal = 2.dp, vertical = 16.dp))
    val cut = known.cut
    if (cut != null) {
        val size = Formatter.formatShortFileSize(LocalContext.current, cut)
        Text(stringResource(R.string.content_cut, size), Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = palette.warning, fontSize = 13.sp, lineHeight = 18.sp)
        HorizontalDivider(color = palette.border)
    }
    SelectionContainer { LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(vertical = 10.dp), content = lines) }
}

@Composable
private fun Waiting(what: Loaded<*>) {
    Column(Modifier.padding(horizontal = 2.dp, vertical = 16.dp), Arrangement.spacedBy(8.dp)) {
        Hint(stringResource(what.failure ?: R.string.loading_short))
        if (what.failure != null && what.isOnline) SideButton(stringResource(R.string.retry), Modifier.padding(horizontal = 14.dp), onClick = what.retry)
    }
}

private class Loaded<T>(val value: T?, val failure: Int?, val isOnline: Boolean, val retry: () -> Unit) {
    val isWaiting = value == null || failure != null
}

/** Asks when it is first shown, and again once the connection is back. What [renews] is also asked for when [reason] changes. */
@Composable
private fun <T> rememberLoaded(
    computer: Computer,
    reason: SessionState? = null,
    renews: Boolean = false,
    whenMissing: Int = R.string.file_missing,
    ask: Computer.((Answer<T>) -> Unit) -> Unit,
): Loaded<T> {
    val logic = LocalLogic.current
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    var tries by remember { mutableIntStateOf(0) }
    var value by remember { mutableStateOf<T?>(null) }
    var failure by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(isOnline, reason, tries) {
        // Not under the eyes of somebody who is reading it.
        if (value != null && !renews) return@LaunchedEffect
        when (val answer = logic.ask<Answer<T>> { computer.ask(it) }) {
            is Answer.Got -> {
                value = answer.value
                failure = null
            }
            is Answer.Failed -> failure = if (answer.result == ActionResult.Refused(ErrorCode.NotFound)) whenMissing else describe(answer.result)
        }
    }
    return Loaded(value, failure, isOnline) { tries += 1 }
}

private fun fileName(path: String): String = path.substring(path.lastIndexOfAny(charArrayOf('/', '\\')) + 1)

private fun folderOf(path: String): String = path.dropLast(fileName(path).length).trimEnd('/', '\\')
