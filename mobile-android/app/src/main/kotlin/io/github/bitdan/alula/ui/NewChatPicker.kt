package io.github.bitdan.alula.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.res.stringResource
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedState
import io.github.bitdan.alula.sync.groupSessions

/** Who the new chat is with: an agent in a project, or a computer. */
@Composable
fun NewChatPicker(
    state: PairedState,
    selected: PairedComputer,
    onClose: () -> Unit,
    onAgent: (PairedComputer, NewChatStart, NewChatFirst?) -> Unit,
    onComputer: (PairedComputer) -> Unit,
    onAddComputer: () -> Unit,
) = Sheet(stringResource(R.string.new_chat), onClose) {
    val several = state.computers.size > 1
    val canStart by selected.computer.state.watch { it.access != Access.Read }
    val projects = fromEach(state.computers) { if (it.access == Access.Read) emptyList() else it.sessions }
        // Pinned ones as well: they are in a project like any other.
        .flatMap { (paired, sessions) -> groupSessions(sessions.map { it.copy(session = it.session.copy(pinned = false)) }).projects.map { paired to it } }
        .sortedByDescending { it.second.at }
    SheetPage {
        if (projects.isNotEmpty()) {
            Group(stringResource(R.string.new_for_agent)) {
                GroupRows(projects) { (paired, group) ->
                    val count = stringResource(R.string.session_count, group.sessions.size)
                    GroupRow(group.name, note = if (several) "${nameOf(paired)} · $count" else count, icon = R.drawable.ic_folder) {
                        onAgent(paired, NewChatStart(group.sessions.first().session.project, group.name), null)
                    }
                }
            }
        }
        Group(stringResource(R.string.new_for_device)) {
            GroupRows(state.computers) { paired ->
                val isOnline by paired.computer.state.watch { it.status == LinkStatus.Online }
                GroupRow(nameOf(paired), note = stringResource(if (isOnline) R.string.status_online else R.string.device_offline), icon = R.drawable.ic_computer) { onComputer(paired) }
            }
        }
        Group(stringResource(R.string.new_other)) {
            // On the computer used last.
            val note = if (several) nameOf(selected) else null
            if (canStart) {
                GroupRow(stringResource(R.string.new_from_issue), note = note, icon = R.drawable.ic_issue) { onAgent(selected, NewChatStart(), NewChatFirst.Issue) }
                GroupLine()
                GroupRow(stringResource(R.string.open_folder), note = note, icon = R.drawable.ic_folder) { onAgent(selected, NewChatStart(), NewChatFirst.Folder) }
                GroupLine()
            }
            GroupRow(stringResource(R.string.connect_computer), icon = R.drawable.ic_add, onClick = onAddComputer)
        }
    }
}
