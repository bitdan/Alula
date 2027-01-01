package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.clickable
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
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
fun ScheduleEntry(paired: PairedComputer, ways: ChatWays, several: Boolean) {
    val reader by paired.computer.state.watch { it.access == Access.Read }
    if (reader) return
    var open by remember { mutableStateOf(false) }
    val online by paired.computer.state.watch { it.status == io.github.bitdan.alula.connection.LinkStatus.Online }
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    var data by remember { mutableStateOf<Schedules?>(null) }
    var failure by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var selectedProject by remember { mutableStateOf("") }
    var query by remember { mutableStateOf("") }
    var archived by remember { mutableStateOf(false) }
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
    var selected by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(online, open) {
        if (!online && !open) return@LaunchedEffect
        while (true) {
            if (draft == null) request("list")
            delay(if (open) 5000L else 30000L)
            if (open && failure.isNotEmpty()) break
        }
    }
    Column {
        Row(Modifier.fillMaxWidth().clickable { selected = null; open = true }
            .padding(horizontal = 12.dp).heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.sched_title) + if (several) " · " + nameOf(paired) else "",
                Modifier.weight(1f), color = palette.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(stringResource(R.string.sched_manage), color = palette.accent, fontSize = 13.sp)
        }
        for (task in data?.tasks.orEmpty().filterNot { it.archived }) {
            val p = task.plan
            val project = p.project.replace('\\', '/').trimEnd('/').substringAfterLast('/')
            val last = task.runs.firstOrNull()
            val result = last?.let { label(it.outcome) } ?: stringResource(R.string.sched_never)
            ChatRow(p.name.ifBlank { p.prompt }, if (task.paused) stringResource(R.string.sched_paused) else p.time,
                "$project · $result", {
                    Box(Modifier.size(42.dp).background(androidx.compose.ui.graphics.Color(0xff307970), RoundedCornerShape(11.dp)),
                        contentAlignment = Alignment.Center) {
                        Icon(painterResource(R.drawable.ic_schedule_clock), null, Modifier.size(18.dp), androidx.compose.ui.graphics.Color.White)
                    }
                }, Modifier.clip(RoundedCornerShape(12.dp)).clickable { selected = task.id; open = true },
                lineColor = when (last?.outcome) {
                    "Asking" -> palette.warning
                    "Failed", "Interrupted" -> palette.danger
                    else -> palette.muted
                })
        }
    }
    if (!open) return
    val detail = data?.tasks?.firstOrNull { it.id == selected }
    LaunchedEffect(detail?.id) { if (detail == null) selected = null }
    fun back() {
        if (draft == null && selected != null) { selected = null; return }
        if (draft == null) open = false else if (!busy) { draft = null; failure = "" }
    }
    Dialog(onDismissRequest = ::back, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize(), color = palette.grouped) {
            Column(Modifier.safeDrawingPadding().imePadding().padding(horizontal = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                val plan = draft
                Row(Modifier.fillMaxWidth().height(56.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(::back) {
                        Icon(painterResource(R.drawable.ic_back), stringResource(if (plan == null) R.string.sched_close else R.string.sched_cancel))
                    }
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(if (plan == null) R.string.sched_title else if (editing == null) R.string.sched_add else R.string.sched_edit), fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                        Text(if (plan == null) nameOf(paired) else data?.zone.orEmpty(), fontSize = 12.sp, color = palette.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (plan == null) {
                        IconButton({ request("list") }, enabled = !busy) {
                            Icon(painterResource(R.drawable.ic_schedule_refresh), stringResource(R.string.sched_refresh))
                        }
                        if (detail == null) IconButton({ editing = null; draft = SchedulePlan(); failure = "" }, enabled = data != null && !busy) {
                            Icon(painterResource(R.drawable.ic_add), stringResource(R.string.sched_add), tint = palette.accent)
                        }
                    } else {
                        TextButton({ request(if (editing == null) "create" else "edit", editing, plan) },
                            enabled = !busy && plan.project.isNotBlank() && plan.prompt.isNotBlank() && plan.time.isNotBlank()) {
                            Text(stringResource(R.string.sched_save))
                        }
                    }
                }
                if (busy && (data == null || draft != null)) LinearProgressIndicator(Modifier.fillMaxWidth())
                if (failure.isNotEmpty()) Text(failure, color = MaterialTheme.colorScheme.error)
                if (plan != null) {
                    ScheduleEditor(plan, !busy) { draft = it }
                } else if (detail != null) {
                    Column(Modifier.verticalScroll(rememberScrollState())) {
                        ScheduleRow(detail, paired, !busy, null, { request(it, detail.id) }, {
                            editing = detail.id; draft = detail.plan; failure = ""
                        }) { key -> open = false; ways.onSession(paired, key) }
                    }
                } else {
                    val tasks = data?.tasks.orEmpty().filter { task ->
                        task.archived == archived && (selectedProject.isEmpty() || selectedProject == task.plan.project) && with(task.plan) {
                            listOf(name, project, prompt, agent).any { it.contains(query.trim(), ignoreCase = true) }
                        }
                    }
                    val projects = data?.tasks.orEmpty().map { it.plan.project }.distinct().sorted()
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        item {
                            Row(Modifier.fillMaxWidth().background(palette.border.copy(alpha = .55f), RoundedCornerShape(10.dp)).padding(3.dp)) {
                                listOf(false, true).forEach { tab ->
                                    val chosen = archived == tab
                                    Box(Modifier.weight(1f).height(34.dp).clip(RoundedCornerShape(8.dp))
                                        .background(if (chosen) palette.surface else androidx.compose.ui.graphics.Color.Transparent)
                                        .clickable { archived = tab }, contentAlignment = Alignment.Center) {
                                        Text(stringResource(if (tab) R.string.sched_archived else R.string.sched_current),
                                            fontSize = 14.sp, fontWeight = FontWeight.Medium, color = if (chosen) palette.text else palette.muted)
                                    }
                                }
                            }
                            Row(Modifier.padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                                Row(Modifier.weight(2f).height(42.dp).background(palette.surface, RoundedCornerShape(10.dp))
                                    .padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                                    Icon(painterResource(R.drawable.ic_search), null, Modifier.size(18.dp), palette.muted)
                                    BasicTextField(query, { query = it }, Modifier.weight(1f).padding(start = 8.dp),
                                        singleLine = true, textStyle = MaterialTheme.typography.bodyMedium.copy(color = palette.text),
                                        decorationBox = { field ->
                                            if (query.isEmpty()) Text(stringResource(R.string.sched_search), fontSize = 14.sp, color = palette.muted)
                                            field()
                                        })
                                    if (query.isNotEmpty()) IconButton({ query = "" }, Modifier.size(30.dp)) {
                                        Icon(painterResource(R.drawable.ic_close), stringResource(R.string.sched_close), Modifier.size(16.dp))
                                    }
                                }
                                if (projects.size > 1 || selectedProject.isNotEmpty()) {
                                    Box(Modifier.weight(1f)) {
                                        var menu by remember { mutableStateOf(false) }
                                        val all = stringResource(R.string.sched_all_projects)
                                        TextButton({ menu = true }) {
                                            Text(selectedProject.replace('\\', '/').trimEnd('/').substringAfterLast('/').ifEmpty { all } + " ▾",
                                                maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        }
                                        DropdownMenu(menu, { menu = false }) {
                                            (listOf("") + projects).forEach { path ->
                                                DropdownMenuItem({ Text(path.ifEmpty { all }) }, {
                                                    selectedProject = path
                                                    menu = false
                                                })
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if (data != null && tasks.isEmpty()) item {
                            Text(stringResource(if (data?.tasks?.isEmpty() == true) R.string.sched_empty else R.string.sched_none))
                        }
                        item { data?.let { Text(it.zone, color = palette.muted, fontSize = 12.sp) } }
                        items(tasks, key = { it.id }) { task ->
                            ScheduleRow(task, paired, !busy, { selected = task.id }, { request(it, task.id) }, {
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
                        inspect: (() -> Unit)?, act: (String) -> Unit, edit: () -> Unit, show: (String) -> Unit) {
    val p = task.plan
    val sessions by paired.computer.state.watch { it.sessions }
    val active = task.runs.any { it.outcome == "Running" || it.outcome == "Asking" }
    val restricted = p.mode in listOf("full-access", "bypassPermissions")
    var expanded by remember(task.id) { mutableStateOf(false) }
    val shape = RoundedCornerShape(15.dp)
    Column(Modifier.fillMaxWidth().clip(shape).background(palette.surface).border(0.5.dp, palette.border, shape)) {
        Row(Modifier.fillMaxWidth().then(if (inspect != null) Modifier.clickable(onClick = inspect) else Modifier)
            .padding(start = 15.dp, end = 8.dp, top = 15.dp, bottom = 15.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(p.name.ifBlank { p.prompt }, maxLines = if (inspect == null) Int.MAX_VALUE else 2, overflow = TextOverflow.Ellipsis,
                    fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                val project = p.project.replace('\\', '/').trimEnd('/').substringAfterLast('/')
                Text(listOf(p.time, label(p.repeat), project, p.agent).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                val last = task.runs.firstOrNull()
                val status = last?.let { label(it.outcome) + " · " + it.at } ?: stringResource(R.string.sched_never)
                Text((if (task.paused) stringResource(R.string.sched_paused) + " · " else "") + status,
                    style = MaterialTheme.typography.labelMedium, color = when (last?.outcome) {
                        "Done" -> palette.ok
                        "Failed", "Interrupted" -> MaterialTheme.colorScheme.error
                        "Running", "Asking" -> MaterialTheme.colorScheme.primary
                        else -> MaterialTheme.colorScheme.onSurfaceVariant
                    })
            }
            if ((!restricted || !task.paused) && (task.paused || task.next.isNotBlank())) {
                val action = stringResource(if (task.paused) R.string.sched_resume else R.string.sched_pause)
                Switch(!task.paused, { act(if (it) "resume" else "pause") },
                    modifier = Modifier.scale(.83f).semantics { contentDescription = action + " " + p.name.ifBlank { p.prompt } },
                    enabled = enabled)
            }
        }
        if (inspect != null) return@Column
        HorizontalDivider(color = palette.border)
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (!task.paused && task.next.isNotBlank()) Text(stringResource(R.string.sched_next) + " · " + task.next,
                color = palette.accent, fontSize = 14.sp, fontWeight = FontWeight.Medium)
            Text(listOf(p.agent, label(p.mode), p.model, p.effort).filter { it.isNotBlank() }.joinToString(" · "), style = MaterialTheme.typography.bodyMedium)
            Text(p.project, color = palette.muted, fontSize = 12.sp)
            if (restricted) Text(stringResource(R.string.sched_computer))
            else Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button({ act("run") }, Modifier.weight(1f), enabled = enabled && !active, shape = RoundedCornerShape(10.dp)) {
                    Text(stringResource(R.string.sched_run))
                }
                FilledTonalButton(edit, Modifier.weight(1f), enabled = enabled, shape = RoundedCornerShape(10.dp)) {
                    Text(stringResource(R.string.sched_edit))
                }
            }
            HorizontalDivider(color = palette.border)
            var promptOpen by remember(task.id) { mutableStateOf(false) }
            Row(Modifier.fillMaxWidth().clickable { promptOpen = !promptOpen }.padding(vertical = 8.dp)) {
                Text(stringResource(R.string.sched_prompt), Modifier.weight(1f), fontWeight = FontWeight.Medium)
                Icon(painterResource(if (promptOpen) R.drawable.ic_unfolded else R.drawable.ic_folded), null, Modifier.size(18.dp))
            }
            if (promptOpen) Text(p.prompt, style = MaterialTheme.typography.bodyMedium)
            HorizontalDivider(color = palette.border)
            Row(Modifier.fillMaxWidth().clickable(enabled = task.runs.size > 1) { expanded = !expanded }.padding(vertical = 8.dp)) {
                Text(stringResource(R.string.sched_history) + " (" + task.runs.size + ")", Modifier.weight(1f), fontWeight = FontWeight.Medium)
                if (task.runs.size > 1) Icon(painterResource(if (expanded) R.drawable.ic_unfolded else R.drawable.ic_folded), null, Modifier.size(18.dp))
            }
            for (run in if (expanded) task.runs else task.runs.take(1)) {
                val local = sessions.firstOrNull { !it.isGone && it.session.id == run.session }
                Row(Modifier.fillMaxWidth().clickable(enabled = local != null) { local?.let { show(it.key) } }
                    .padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(label(run.outcome), color = if (run.outcome == "Done") palette.ok else palette.text, fontSize = 14.sp)
                    Spacer(Modifier.weight(1f))
                    Column(horizontalAlignment = Alignment.End) {
                        Text(run.at, fontSize = 13.sp)
                        Text(run.zone, color = palette.muted, fontSize = 11.sp)
                    }
                    if (local != null) Icon(painterResource(R.drawable.ic_folded), null, Modifier.size(16.dp))
                }
            }
        }
    }
}

@Composable
internal fun ScheduleEditor(p: SchedulePlan, enabled: Boolean, change: (SchedulePlan) -> Unit) {
    val context = LocalContext.current
    Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp)) {
        ScheduleGroup {
            ScheduleInput(R.string.sched_name, p.name, enabled) { change(p.copy(name = it)) }
            ScheduleInput(R.string.sched_project, p.project, enabled) { change(p.copy(project = it)) }
            ScheduleInput(R.string.sched_prompt, p.prompt, enabled, multiline = true) { change(p.copy(prompt = it)) }
        }
        ScheduleGroup {
            Row(Modifier.fillMaxWidth().clickable(enabled = enabled) {
                android.app.TimePickerDialog(context, { _, hour, minute ->
                    change(p.copy(time = "%02d:%02d".format(java.util.Locale.ROOT, hour, minute)))
                }, p.time.substringBefore(':').toIntOrNull() ?: 9, p.time.substringAfter(':').toIntOrNull() ?: 0, true).show()
            }.padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(R.drawable.ic_schedule_clock), null, Modifier.size(20.dp), palette.accent)
                Text(stringResource(R.string.sched_time), Modifier.weight(1f).padding(start = 8.dp), fontSize = 14.sp)
                Text(p.time, color = palette.accent, fontSize = 19.sp, fontWeight = FontWeight.SemiBold)
            }
            Choice(R.string.sched_repeat, p.repeat.substringBefore(':'), listOf("daily", "weekdays", "weekly", "once"), enabled) {
                change(p.copy(repeat = when (it) { "weekly" -> "weekly:1"; "once" -> "once:"; else -> it }))
            }
            if (p.repeat.startsWith("weekly:")) {
                Choice(R.string.sched_weekly, p.repeat, (1..7).map { "weekly:$it" }, enabled) { change(p.copy(repeat = it)) }
            }
            if (p.repeat.startsWith("once:")) {
                ScheduleInput(R.string.sched_date, p.repeat.substringAfter(':'), enabled) { change(p.copy(repeat = "once:$it")) }
            }
        }
        ScheduleGroup {
            Choice(R.string.sched_agent, p.agent, listOf("Claude", "Codex"), enabled) {
                change(p.copy(agent = it, mode = if (it == "Claude") "default" else "read-only", model = "", effort = ""))
            }
            val modes = if (p.agent == "Claude") listOf("default", "plan", "acceptEdits") else listOf("read-only", "plan", "auto")
            Choice(R.string.sched_mode, p.mode, modes, enabled) { change(p.copy(mode = it)) }
            ScheduleInput(R.string.sched_model, p.model, enabled) { change(p.copy(model = it)) }
            ScheduleInput(R.string.sched_effort, p.effort, enabled) { change(p.copy(effort = it)) }
        }
    }
}

@Composable
private fun ScheduleGroup(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().background(palette.surface, RoundedCornerShape(15.dp))
        .padding(horizontal = 15.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
}

@Composable
private fun ScheduleInput(title: Int, value: String, enabled: Boolean, multiline: Boolean = false, change: (String) -> Unit) {
    val hint = stringResource(title)
    BasicTextField(value, change, Modifier.fillMaxWidth().semantics { contentDescription = hint },
        enabled = enabled, singleLine = !multiline, minLines = if (multiline) 3 else 1,
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = palette.text),
        decorationBox = { field ->
            Column(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
                Text(hint, color = palette.muted, fontSize = 13.sp)
                Spacer(Modifier.height(5.dp))
                field()
                HorizontalDivider(Modifier.padding(top = 6.dp), color = palette.border)
            }
        })
}

@Composable
private fun Choice(title: Int, value: String, options: List<String>, enabled: Boolean, select: (String) -> Unit) {
    Text(stringResource(title), color = palette.muted, fontSize = 13.sp)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        options.forEach { option ->
            val chosen = value == option
            Text(label(option), Modifier.clip(RoundedCornerShape(9.dp))
                .background(if (chosen) palette.selected else palette.card)
                .clickable(enabled = enabled) { if (!chosen) select(option) }
                .padding(horizontal = 12.dp, vertical = 10.dp),
                fontSize = 14.sp, color = if (chosen) palette.accent else palette.text,
                fontWeight = if (chosen) FontWeight.SemiBold else FontWeight.Normal)
        }
    }
}
