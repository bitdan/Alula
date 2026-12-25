package io.github.bitdan.alula.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.KnownAddress
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedState

@Composable
fun Settings(paired: PairedComputers, state: PairedState, selected: PairedComputer, onAddComputer: () -> Unit, onClose: () -> Unit) {
    val logic = LocalLogic.current
    var diagnosedId by rememberSaveable { mutableStateOf<String?>(null) }
    val diagnosed = state.computers.find { it.id == diagnosedId }
    if (diagnosed != null) {
        Sheet(stringResource(R.string.diagnosis), onClose, onBack = { diagnosedId = null }) { DiagnosisPage(paired, diagnosed) }
        return
    }
    Sheet(stringResource(R.string.settings), onClose) {
        SheetPage {
            Group(stringResource(R.string.computers)) {
                for (item in state.computers) {
                    ComputerRow(
                        item,
                        isSelected = item.id == selected.id,
                        onSelect = {
                            logic.post { paired.select(item.id) }
                            onClose()
                        },
                        onRemove = { logic.post { paired.forget(item.id) } },
                        onDiagnose = { diagnosedId = item.id },
                    )
                    GroupLine()
                }
                PlainButton(stringResource(R.string.add_computer), Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
                    onClose()
                    onAddComputer()
                }
            }
            NotificationSettings(paired, state.settings)
            UpdateSettings()
        }
    }
}

@Composable
private fun ComputerRow(item: PairedComputer, isSelected: Boolean, onSelect: () -> Unit, onRemove: () -> Unit, onDiagnose: () -> Unit) {
    val name by item.computer.state.watch { it.name.ifEmpty { item.addresses.first() } }
    val status by item.computer.state.watch { it.status }
    val waiting by item.computer.state.watch { state -> state.sessions.count { it.session.state == SessionState.Asking } }
    val inUse by item.computer.state.watch { it.address }
    var isAsking by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).selectable(isSelected, role = Role.RadioButton, onClick = onSelect).heightIn(min = 60.dp).padding(start = 4.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(isSelected, onClick = null, Modifier.padding(10.dp))
            Column {
                Text(name, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(stringResource(describe(status)), color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
                if (waiting > 0) Text("${stringResource(R.string.waiting_for_you)} · $waiting", color = palette.warning, fontSize = 13.sp)
            }
        }
        PlainButton(stringResource(R.string.remove_computer)) { isAsking = true }
    }
    Column(Modifier.padding(start = 48.dp, bottom = 6.dp)) {
        // The one in use comes first.
        for (address in item.knownAddresses.sortedByDescending { it.address == inUse }) {
            AddressRow(address, isInUse = address.address == inUse)
        }
        // In line with the text above it.
        PlainButton(stringResource(R.string.diagnosis), Modifier.offset(x = (-14).dp), onClick = onDiagnose)
    }
    if (isAsking) {
        AlertDialog(
            onDismissRequest = { isAsking = false },
            confirmButton = {
                PlainButton(stringResource(R.string.remove_computer)) {
                    isAsking = false
                    onRemove()
                }
            },
            dismissButton = { PlainButton(stringResource(R.string.cancel)) { isAsking = false } },
            title = { Text(stringResource(R.string.remove_computer)) },
            text = { Text(stringResource(R.string.remove_confirm, name)) },
            containerColor = palette.surface,
        )
    }
}

@Composable
private fun AddressRow(known: KnownAddress, isInUse: Boolean) {
    val copy = rememberCopy()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(vertical = 4.dp)) {
            Text(
                describe(known, isInUse),
                color = if (isInUse) palette.accent else palette.muted,
                fontSize = 13.sp,
                lineHeight = 18.sp,
            )
            Text(known.address, fontFamily = FontFamily.Monospace, fontSize = 13.sp, lineHeight = 18.sp)
        }
        SymbolButton(R.drawable.ic_copy, stringResource(R.string.copy_address, known.address)) { copy(known.address) }
    }
}
