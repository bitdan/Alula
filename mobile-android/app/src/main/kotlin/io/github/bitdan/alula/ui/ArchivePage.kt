package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Ability
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Archive
import io.github.bitdan.alula.protocol.ArchivedSession
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.matches

/** What was archived on the computer, used last first. */
@Composable
fun ColumnScope.ArchivePage(computer: Computer, actions: SessionActions) {
    val logic = LocalLogic.current
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    val mayChange by computer.state.watch { it.access != Access.Read }
    val now = remember { System.currentTimeMillis() }
    val query = rememberTextFieldState()
    var tries by remember { mutableIntStateOf(0) }
    var archive by remember { mutableStateOf<Archive?>(null) }
    var failure by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(isOnline, actions.archiveChanges, tries) {
        when (val answer = logic.ask<Answer<Archive>>(computer::getArchive)) {
            is Answer.Got -> {
                archive = answer.value
                failure = null
            }
            is Answer.Failed -> failure = describe(answer.result)
        }
    }

    val known = archive
    val found = known?.sessions.orEmpty().filter { matches(query.text.toString(), it.title, it.folder, it.project?.name.orEmpty(), it.branch.orEmpty()) }
    val hint = when {
        failure != null -> failure
        known == null -> R.string.loading_short
        known.sessions.isEmpty() -> R.string.no_archived
        found.isEmpty() -> R.string.nothing_found
        else -> null
    }
    if (known != null && known.sessions.size >= SEARCHED_FROM) SearchBox(query, Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
    LazyColumn(Modifier.weight(1f, fill = false), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 20.dp)) {
        if (hint != null) item(key = "hint") { Hint(stringResource(hint), Modifier.padding(vertical = 8.dp)) }
        if (failure != null && isOnline) item(key = "retry") { SideButton(stringResource(R.string.retry), Modifier.padding(bottom = 8.dp)) { tries += 1 } }
        itemsIndexed(found, { _, it -> it.record }) { index, session ->
            Column(Modifier.clip(cardPart(index, found.lastIndex)).background(palette.surface)) {
                if (index > 0) GroupLine()
                ArchivedRow(session, now, mayChange && isOnline, actions)
            }
        }
        if (known?.more == true && query.text.isEmpty()) item(key = "more") { Hint(stringResource(R.string.more_archived), Modifier.padding(vertical = 12.dp)) }
    }
}

/** There is nothing to see behind it, so a tap opens the menu right away. */
@Composable
private fun ArchivedRow(session: ArchivedSession, now: Long, enabled: Boolean, actions: SessionActions) {
    var isMenuOpen by remember { mutableStateOf(false) }
    val close = { isMenuOpen = false }
    Box {
        Column(
            Modifier
                .fillMaxWidth()
                .clickable(enabled, role = Role.DropdownList) { isMenuOpen = true }
                .heightIn(min = 60.dp)
                .padding(horizontal = 14.dp, vertical = 10.dp),
            Arrangement.spacedBy(3.dp),
        ) {
            Text(session.title, fontSize = 16.sp, lineHeight = 22.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val ago = agoText(session.touched, now, LocalResources.current)
            val place = listOfNotNull(agentName(session.agent), session.project?.name ?: session.folder, session.branch, ago).filter { it.isNotEmpty() }.joinToString(" · ")
            Text(place, color = palette.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        DropdownMenu(isMenuOpen, close, containerColor = palette.surface) {
            MenuItem(R.string.unarchive_and_open, onClose = close) { actions.restore(session, opens = true) }
            MenuItem(R.string.unarchive, onClose = close) { actions.restore(session, opens = false) }
            if (Ability.Delete in session.abilities) MenuItem(R.string.delete_session, isDangerous = true, onClose = close) { actions.askToDelete(session) }
        }
    }
}
