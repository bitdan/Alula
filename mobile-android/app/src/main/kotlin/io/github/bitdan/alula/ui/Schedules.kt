package io.github.bitdan.alula.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.SchedulePlan
import io.github.bitdan.alula.protocol.ScheduleTask
import io.github.bitdan.alula.protocol.Schedules
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.PairedComputer
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
private fun label(value: String): String = when (value) {
    "daily" -> stringResource(R.string.sched_daily)
    "weekdays" -> stringResource(R.string.sched_weekdays)
    "once" -> stringResource(R.string.sched_once)
    "weekly" -> stringResource(R.string.sched_weekly)
    "weekly:1" -> stringResource(R.string.sched_day1)
    "weekly:2" -> stringResource(R.string.sched_day2)
    "weekly:3" -> stringResource(R.string.sched_day3)
    "weekly:4" -> stringResource(R.string.sched_day4)
    "weekly:5" -> stringResource(R.string.sched_day5)
    "weekly:6" -> stringResource(R.string.sched_day6)
    "weekly:7" -> stringResource(R.string.sched_day7)
    "default" -> stringResource(R.string.sched_default)
    "plan" -> stringResource(R.string.sched_plan)
    "acceptEdits" -> stringResource(R.string.sched_edits)
    "read-only" -> stringResource(R.string.sched_read)
    "auto" -> stringResource(R.string.sched_auto)
    "Running" -> stringResource(R.string.sched_running)
    "Asking" -> stringResource(R.string.sched_asking)
    "Done" -> stringResource(R.string.sched_done)
    "Failed" -> stringResource(R.string.sched_failed)
    "Missed" -> stringResource(R.string.sched_missed)
    "Busy" -> stringResource(R.string.sched_busy)
    "Interrupted" -> stringResource(R.string.sched_interrupted)
    else -> value.removePrefix("once:")
}

@Composable
fun ScheduleEntry(paired: PairedComputer, ways: ChatWays) {
    val reader by paired.computer.state.watch { it.access == Access.Read }
    if (reader) return
    var open by remember { mutableStateOf(false) }
    val title = stringResource(R.string.sched_title) + " · " + nameOf(paired)
    TextButton(onClick = { open = true }) { Text(title) }
    if (!open) return
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    var data by remember { mutableStateOf<Schedules?>(null) }
    var failure by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var draft by remember { mutableStateOf<SchedulePlan?>(null) }
    var editing by remember { mutableStateOf<String?>(null) }
    fun request(action: String, id: String? = null, plan: SchedulePlan? = null) {
        if (busy) return
        busy = true
        failure = ""
        scope.launch {
            try {
                when (val answer = logic.ask<Answer<Schedules>> { paired.computer.schedules(action, id, plan, it) }) {
                    is Answer.Got -> {
                        data = answer.value
                        if (plan != null) draft = null
                    }
                    is Answer.Failed -> failure = describe(answer.result, resources)
                }
            } finally { busy = false }
        }
    }
    LaunchedEffect(Unit) {
        request("list")
        while (true) {
            delay(5000)
            if (draft == null && failure.isEmpty()) request("list")
        }
    }
    fun back() {
        if (draft == null) open = false else if (!busy) { draft = null; failure = "" }
    }
    Dialog(onDismissRequest = ::back, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize()) {
            Column(Modifier.safeDrawingPadding().imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                data?.let { Text(it.zone, style = MaterialTheme.typography.bodySmall) }
                val plan = draft
                Row {
                    TextButton(onClick = ::back) { Text(stringResource(if (plan == null) R.string.sched_close else R.string.sched_cancel)) }
                    if (plan == null) {
                        TextButton({ request("list") }, enabled = !busy) { Text(stringResource(R.string.sched_refresh)) }
                        Button({ editing = null; draft = SchedulePlan(); failure = "" }, enabled = !busy && data != null) { Text(stringResource(R.string.sched_add)) }
                    } else {
                        Button({ request(if (editing == null) "create" else "edit", editing, plan) },
                            enabled = !busy && plan.project.isNotBlank() && plan.prompt.isNotBlank() && plan.time.isNotBlank()) {
                            Text(stringResource(R.string.sched_save))
                        }
                    }
                }
                if (busy && (data == null || draft != null)) LinearProgressIndicator(Modifier.fillMaxWidth())
                if (failure.isNotEmpty()) Text(failure, color = MaterialTheme.colorScheme.error)
                if (plan != null) {
                    ScheduleEditor(plan, !busy) { draft = it }
                } else {
                    if (data?.tasks?.isEmpty() == true) Text(stringResource(R.string.sched_empty))
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        items(data?.tasks.orEmpty(), key = { it.id }) { task ->
                            ScheduleRow(task, paired, !busy, { request(it, task.id) }, {
                                editing = task.id; draft = task.plan; failure = ""
                            }) { key -> open = false; ways.onSession(paired, key) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ScheduleRow(task: ScheduleTask, paired: PairedComputer, enabled: Boolean,
                        act: (String) -> Unit, edit: () -> Unit, show: (String) -> Unit) {
    val p = task.plan
    val sessions by paired.computer.state.watch { it.sessions }
    val active = task.runs.any { it.outcome == "Running" || it.outcome == "Asking" }
    val restricted = p.mode in listOf("full-access", "bypassPermissions")
    var expanded by remember(task.id) { mutableStateOf(false) }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(p.name.ifBlank { p.prompt }, maxLines = 2, style = MaterialTheme.typography.titleMedium)
            Text(p.time + "  ·  " + label(p.repeat), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleMedium)
            Text(listOf(p.agent, label(p.mode), p.model, p.effort).filter { it.isNotBlank() }.joinToString(" · "), style = MaterialTheme.typography.bodyMedium)
            var promptOpen by remember(task.id) { mutableStateOf(false) }
            TextButton({ promptOpen = !promptOpen }) {
                Text(stringResource(R.string.sched_prompt) + if (promptOpen) " ▴" else " ▾")
            }
            if (promptOpen) Text(p.prompt, style = MaterialTheme.typography.bodyMedium)
            Text(p.project, style = MaterialTheme.typography.bodySmall)
            if (task.archived) Text(stringResource(R.string.sched_archived))
            if (task.paused) Text(stringResource(R.string.sched_paused))
            if (!task.paused && task.next.isNotBlank()) Text(stringResource(R.string.sched_next) + " · " + task.next)
            if (restricted) Text(stringResource(R.string.sched_computer))
            FlowRow {
                if (!restricted || !task.paused) TextButton({ act(if (task.paused) "resume" else "pause") }, enabled = enabled) {
                    Text(stringResource(if (task.paused) R.string.sched_resume else R.string.sched_pause))
                }
                if (!restricted) {
                    TextButton({ act("run") }, enabled = enabled && !active) { Text(stringResource(R.string.sched_run)) }
                    TextButton(edit, enabled = enabled) { Text(stringResource(R.string.sched_edit)) }
                }
            }
            if (task.runs.size > 1) TextButton({ expanded = !expanded }) {
                Text(stringResource(R.string.sched_history) + " (${task.runs.size}) " + if (expanded) "▴" else "▾")
            }
            for (run in if (expanded) task.runs else task.runs.take(1)) {
                val local = sessions.firstOrNull { !it.isGone && it.session.id == run.session }
                val line = label(run.outcome) + " · " + run.at + " " + run.zone
                if (local != null) TextButton({ show(local.key) }) { Text(line + " ›") } else Text(line)
            }
        }
    }
}

@Composable
internal fun ScheduleEditor(p: SchedulePlan, enabled: Boolean, change: (SchedulePlan) -> Unit) {
    Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(p.name, { change(p.copy(name = it)) }, Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.sched_name)) }, singleLine = true)
        OutlinedTextField(p.project, { change(p.copy(project = it)) }, Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.sched_project)) }, singleLine = true)
        OutlinedTextField(p.prompt, { change(p.copy(prompt = it)) }, Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.sched_prompt)) }, singleLine = false)
        OutlinedTextField(p.time, { change(p.copy(time = it)) }, Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.sched_time)) }, singleLine = true)
        Choice(R.string.sched_repeat, p.repeat.substringBefore(':'), listOf("daily", "weekdays", "weekly", "once"), enabled) {
            change(p.copy(repeat = when (it) { "weekly" -> "weekly:1"; "once" -> "once:"; else -> it }))
        }
        if (p.repeat.startsWith("weekly:")) Choice(R.string.sched_weekly, p.repeat, (1..7).map { "weekly:$it" }, enabled) { change(p.copy(repeat = it)) }
        if (p.repeat.startsWith("once:")) OutlinedTextField(p.repeat.substringAfter(':'), { change(p.copy(repeat = "once:$it")) },
            Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.sched_date)) }, singleLine = true)
        Choice(R.string.sched_agent, p.agent, listOf("Claude", "Codex"), enabled) {
            change(p.copy(agent = it, mode = if (it == "Claude") "default" else "read-only", model = "", effort = ""))
        }
        Choice(R.string.sched_mode, p.mode, if (p.agent == "Claude") listOf("default", "plan", "acceptEdits") else listOf("read-only", "plan", "auto"), enabled) { change(p.copy(mode = it)) }
        OutlinedTextField(p.model, { change(p.copy(model = it)) }, Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.sched_model)) }, singleLine = true)
        OutlinedTextField(p.effort, { change(p.copy(effort = it)) }, Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.sched_effort)) }, singleLine = true)
    }
}

@Composable
private fun Choice(title: Int, value: String, options: List<String>, enabled: Boolean, select: (String) -> Unit) {
    Text(stringResource(title))
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        options.forEach { option -> FilterChip(value == option, { if (value != option) select(option) }, { Text(label(option)) }, enabled = enabled) }
    }
}
