package io.github.bitdan.alula.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.ArchivePreview
import io.github.bitdan.alula.protocol.ArchivedSession
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.splitIntoChunks

@Composable
internal fun ArchivePreviewPage(computer: Computer, session: ArchivedSession, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val logic = LocalLogic.current
    val online by computer.state.watch { it.status == LinkStatus.Online }
    var tries by remember { mutableIntStateOf(0) }
    var preview by remember { mutableStateOf<ArchivePreview?>(null) }
    var failure by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(online, tries) {
        if (preview != null) return@LaunchedEffect
        failure = null
        when (val answer = logic.ask<Answer<ArchivePreview>> { computer.previewArchived(session.record, it) }) {
            is Answer.Got -> preview = answer.value
            is Answer.Failed -> failure = describe(answer.result)
        }
    }
    ArchivePreviewContent(session, preview, failure, online, { tries++ }, onBack)
}

@Composable
internal fun ArchivePreviewContent(
    session: ArchivedSession,
    known: ArchivePreview?,
    failure: Int?,
    online: Boolean,
    retry: () -> Unit,
    onBack: () -> Unit,
) {
    Column {
        ListHeader(session.title, onBack)
        Hint(stringResource(R.string.archive_preview), Modifier.padding(horizontal = 18.dp))
        LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(horizontal = 18.dp, vertical = 12.dp)) {
            if (known == null) {
                item { Hint(stringResource(failure ?: R.string.loading_short)) }
                if (failure != null && online) item { SideButton(stringResource(R.string.retry)) { retry() } }
                return@LazyColumn
            }
            if (known.more) item { Hint(stringResource(R.string.archive_partial)) }
            if (known.messages.isEmpty()) item { Hint(stringResource(R.string.archive_empty)) }
            for (message in known.messages) {
                item {
                    Text(
                        if (message.isUser) stringResource(R.string.archive_you) else agentName(session.agent),
                        Modifier.padding(top = 12.dp, bottom = 4.dp),
                        color = if (message.isUser) palette.accent else palette.muted,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 14.sp,
                    )
                }
                items(splitIntoChunks(message.text)) { SelectionContainer { Text(it) } }
            }
        }
    }
}
