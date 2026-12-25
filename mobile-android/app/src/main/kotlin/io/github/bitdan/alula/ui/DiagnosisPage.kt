package io.github.bitdan.alula.ui

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleStartEffect
import io.github.bitdan.alula.BuildConfig
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.ProbeOutcome
import io.github.bitdan.alula.connection.ProbeResult
import io.github.bitdan.alula.sync.AddressProblem
import io.github.bitdan.alula.sync.Diagnosis
import io.github.bitdan.alula.sync.KnownAddress
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.Verdict
import io.github.bitdan.alula.sync.judge
import io.github.bitdan.alula.sync.report
import io.github.bitdan.alula.sync.usualPort
import kotlinx.coroutines.launch

/** Which address of a computer leads to it, and what to do about the others. */
@Composable
fun DiagnosisPage(paired: PairedComputers, item: PairedComputer) {
    val logic = LocalLogic.current
    val copy = rememberCopy()
    val diagnosis = remember(paired, item.id) { Diagnosis(paired, item.id) }
    val state by diagnosis.state.watch { it }
    val name by item.computer.state.watch { it.name.ifEmpty { item.addresses.first() } }
    val status by item.computer.state.watch { it.status }
    val inUse by item.computer.state.watch { it.address }
    var hasCopied by remember(state) { mutableStateOf(false) }

    // Once more after a visit to another app, which is where a proxy is set up.
    LifecycleStartEffect(diagnosis) {
        logic.post(diagnosis::start)
        onStopOrDispose { logic.post(diagnosis::stop) }
    }
    LaunchedEffect(diagnosis, inUse, item.addresses) { logic.post(diagnosis::refresh) }

    // Always as high as it gets. A sheet that grows with the results moves under the finger, and was seen to
    // close itself after the font size of the system had changed.
    SheetPage(Modifier.fillMaxHeight()) {
        val verdict = judge(state, status)
        Column(Modifier.padding(horizontal = 14.dp), Arrangement.spacedBy(4.dp)) {
            Text(name, color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
            Text(
                stringResource(describe(verdict, status)),
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                color = if (verdict == Verdict.Connected || verdict == Verdict.Works) palette.ok else palette.text,
                fontSize = 16.sp,
                lineHeight = 24.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
        Group(stringResource(R.string.addresses)) {
            GroupRows(item.knownAddresses) { known ->
                CheckedAddress(
                    known,
                    isInUse = known.address == inUse,
                    isChecking = known.address in state.results && state.results[known.address] == null,
                    result = state.results[known.address],
                    onRemove = { logic.post { diagnosis.remove(known.address) } }.takeIf { item.addresses.size > 1 },
                )
            }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            MainButton(stringResource(R.string.check_again), enabled = !state.isChecking) { logic.post(diagnosis::start) }
            SideButton(stringResource(if (hasCopied) R.string.copied else R.string.copy_report), enabled = !state.isChecking) {
                copy(report(item.knownAddresses, inUse, status, state, BuildConfig.VERSION_NAME, "Android ${Build.VERSION.RELEASE}"))
                hasCopied = true
            }
        }
        AddAddress(diagnosis, usualPort(item.knownAddresses, inUse))
        Hint(stringResource(R.string.addresses_hint))
    }
}

/** [onRemove] is null for the last one, which stays. */
@Composable
private fun CheckedAddress(known: KnownAddress, isInUse: Boolean, isChecking: Boolean, result: ProbeResult?, onRemove: (() -> Unit)?) {
    var isAsking by remember { mutableStateOf(false) }
    Row(Modifier.padding(start = 14.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.Top) {
        Column(Modifier.weight(1f).padding(end = if (onRemove == null) 14.dp else 0.dp), Arrangement.spacedBy(2.dp)) {
            Text(describe(known, isInUse), color = if (isInUse) palette.accent else palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
            Text(known.address, fontFamily = FontFamily.Monospace, fontSize = 15.sp, lineHeight = 22.sp)
            val color = when (result?.outcome) {
                null -> palette.muted
                ProbeOutcome.Works -> palette.ok
                else -> palette.danger
            }
            val text = if (result != null) describe(result) else stringResource(if (isChecking) R.string.probe_checking else R.string.probe_not_checked)
            Text(text, color = color, fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold)
            result?.let { adviceFor(it.outcome, known, isLast = onRemove == null) }?.let { Text(it, color = palette.muted, fontSize = 14.sp, lineHeight = 20.sp) }
        }
        if (onRemove != null) SymbolButton(R.drawable.ic_close, stringResource(R.string.remove_address, known.address)) { isAsking = true }
    }
    if (isAsking) {
        AlertDialog(
            onDismissRequest = { isAsking = false },
            confirmButton = {
                PlainButton(stringResource(R.string.remove)) {
                    isAsking = false
                    onRemove?.invoke()
                }
            },
            dismissButton = { PlainButton(stringResource(R.string.cancel)) { isAsking = false } },
            text = { Text(stringResource(R.string.remove_address_confirm, known.address)) },
            containerColor = palette.surface,
        )
    }
}

@Composable
private fun AddAddress(diagnosis: Diagnosis, port: String) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val text = rememberTextFieldState()
    var problem by remember { mutableStateOf<AddressProblem?>(null) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Hint(stringResource(R.string.add_address_hint, port))
        // Not a keyboard for numbers: IPv6 has letters too.
        Field(text, R.string.add_address, "192.168.1.5", KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Uri))
        problem?.let { ErrorText(describe(it)) }
        SideButton(stringResource(R.string.add_address), Modifier.fillMaxWidth(), enabled = text.text.isNotBlank()) {
            val written = text.text.toString()
            scope.launch {
                problem = logic.ask { answer -> answer(diagnosis.add(written)) }
                if (problem == null) text.clearText()
            }
        }
    }
}
