package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedState

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Settings(paired: PairedComputers, state: PairedState, selected: PairedComputer, onAddComputer: () -> Unit, onClose: () -> Unit) {
    val logic = LocalLogic.current
    ModalBottomSheet(onClose, containerColor = palette.grouped, contentColor = palette.text) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 20.dp)) {
            Text(stringResource(R.string.settings), Modifier.semantics { heading() }, fontSize = 20.sp, fontWeight = FontWeight.Bold)
            Text(stringResource(R.string.computers), Modifier.padding(start = 14.dp, top = 16.dp, bottom = 6.dp), color = palette.muted, fontSize = 13.sp)
            Column(Modifier.clip(RoundedCornerShape(14.dp)).background(palette.surface)) {
                for (item in state.computers) {
                    ComputerRow(
                        item,
                        isSelected = item.id == selected.id,
                        onSelect = {
                            logic.post { paired.select(item.id) }
                            onClose()
                        },
                        onRemove = { logic.post { paired.forget(item.id) } },
                    )
                    HorizontalDivider(Modifier.padding(start = 14.dp), color = palette.border)
                }
                PlainButton(stringResource(R.string.add_computer), Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
                    onClose()
                    onAddComputer()
                }
            }
            Spacer(Modifier.height(16.dp))
            NotificationSettings(paired, state.settings)
        }
    }
}

@Composable
private fun ComputerRow(item: PairedComputer, isSelected: Boolean, onSelect: () -> Unit, onRemove: () -> Unit) {
    val name by item.computer.state.watch { it.name.ifEmpty { item.addresses.first() } }
    val status by item.computer.state.watch { it.status }
    val waiting by item.computer.state.watch { state -> state.sessions.count { it.session.state == SessionState.Asking } }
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
