package io.github.bitdan.alula.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Ability
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.BackgroundTask
import io.github.bitdan.alula.protocol.HandOverKind
import io.github.bitdan.alula.protocol.PlanStep
import io.github.bitdan.alula.protocol.PullRequest
import io.github.bitdan.alula.protocol.PullRequests
import io.github.bitdan.alula.protocol.PullState
import io.github.bitdan.alula.protocol.PullSummary
import io.github.bitdan.alula.protocol.SessionProgress
import io.github.bitdan.alula.protocol.StepState
import io.github.bitdan.alula.protocol.Subagent
import io.github.bitdan.alula.protocol.TaskOutput
import io.github.bitdan.alula.protocol.TaskState
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.PartOf
import io.github.bitdan.alula.sync.countProgress
import io.github.bitdan.alula.sync.isPullPage
import io.github.bitdan.alula.sync.secondsOf
import io.github.bitdan.alula.sync.textLines
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// How far a session is: its plan, subagents and background tasks, and the pull requests it opened.

sealed interface ProgressPage {
    data object Plan : ProgressPage
    data object Agents : ProgressPage
    data object Tasks : ProgressPage
    data class Task(val id: String) : ProgressPage
    data object Pulls : ProgressPage

    /** One pull request, by its address. */
    data class Pull(val url: String) : ProgressPage

    /** What would go to the agent, from the checks that were looked at. */
    data class HandOver(val mark: String, val what: HandOverKind) : ProgressPage
}

private const val ASKED_AGAIN_AFTER = 2000L

/** One line above the text box that says what there is. Takes no room when there is nothing. */
@Composable
fun ProgressStrip(progress: SessionProgress?, pulls: PullSummary?, onOpen: (ProgressPage) -> Unit) {
    val counts = remember(progress) { countProgress(progress) }
    if (counts.isEmpty && pulls == null) return
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        counts.plan?.let { (done, all) -> Chip(stringResource(R.string.strip_plan, done, all), isRunning = false) { onOpen(ProgressPage.Plan) } }
        counts.agents?.let { RunningChip(it, R.string.strip_agents, R.string.strip_agents_running) { onOpen(ProgressPage.Agents) } }
        counts.tasks?.let { RunningChip(it, R.string.strip_tasks, R.string.strip_tasks_running) { onOpen(ProgressPage.Tasks) } }
        pulls?.let {
            Chip(stringResource(R.string.strip_pulls, it.count), isRunning = false, { Icon(painterResource(R.drawable.ic_pull), null, Modifier.size(14.dp), colorOf(it.state)) }) {
                onOpen(ProgressPage.Pulls)
            }
        }
    }
}

@Composable
private fun RunningChip(count: PartOf, all: Int, running: Int, onClick: () -> Unit) {
    val isRunning = count.part > 0
    Chip(if (isRunning) stringResource(running, count.part) else stringResource(all, count.all), isRunning, onClick = onClick)
}

@Composable
private fun Chip(text: String, isRunning: Boolean, sign: (@Composable () -> Unit)? = null, onClick: () -> Unit) {
    // Taller to the finger than to the eye.
    Box(Modifier.clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp), Alignment.Center) {
        Row(
            Modifier.border(1.dp, palette.border, CircleShape).background(palette.surface, CircleShape).heightIn(min = 32.dp).padding(horizontal = 12.dp, vertical = 5.dp),
            Arrangement.spacedBy(6.dp),
            Alignment.CenterVertically,
        ) {
            if (isRunning) Box(Modifier.size(7.dp).background(palette.accent, CircleShape))
            sign?.invoke()
            Text(text, fontSize = 13.sp, lineHeight = 18.sp, maxLines = 1)
        }
    }
}

/** In a row of the list: the sign and how many. */
@Composable
fun PullBadge(pulls: PullSummary, modifier: Modifier = Modifier) {
    val color = colorOf(pulls.state)
    val label = "${stringResource(R.string.strip_pulls, pulls.count)}, ${stringResource(describe(pulls.state))}"
    Row(modifier.clearAndSetSemantics { contentDescription = label }, Arrangement.spacedBy(3.dp), Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_pull), null, Modifier.size(14.dp), color)
        Text(pulls.count.toString(), color = color, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
}

@Composable
fun colorOf(state: PullState?): Color = when (state) {
    PullState.Open -> palette.ok
    PullState.Merged -> palette.merged
    PullState.Closed -> palette.danger
    PullState.Draft, null -> palette.muted
}

@Composable
private fun colorOf(state: TaskState): Color = when (state) {
    TaskState.Running -> palette.accent
    TaskState.Done -> palette.ok
    TaskState.Failed -> palette.danger
    TaskState.Stopped, TaskState.Interrupted, TaskState.Unknown -> palette.muted
}

/** Above everything else, beginning with [first]. [onOpenPull] leads to a new pull request. */
@Composable
fun ProgressView(computer: Computer, sessionKey: String, first: ProgressPage, onOpenPull: (() -> Unit)? = null, onClose: () -> Unit) {
    val progress by computer.state.watch { it.conversations[sessionKey]?.progress }
    var pages by remember { mutableStateOf(listOf(first)) }
    val page = pages.last()
    val back = { pages = pages.dropLast(1) }
    val list = rememberLazyListState()
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        BackHandler(pages.size > 1, back)
        Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) {
            Column(Modifier.safeDrawingPadding()) {
                PageHeader(stringResource(titleOf(page)), "", if (pages.size > 1) back else null, onClose)
                key(page) {
                    when (page) {
                        ProgressPage.Plan -> Listed(progress?.plan, progress, list) { StepRow(it) }
                        ProgressPage.Agents -> {
                            val now by rememberSeconds(progress?.agents.orEmpty().any { it.state == TaskState.Running })
                            Listed(progress?.agents, progress, list) { AgentRow(it, now) }
                        }
                        ProgressPage.Tasks -> {
                            val now by rememberSeconds(progress?.tasks.orEmpty().any { it.state == TaskState.Running })
                            Listed(progress?.tasks, progress, list) { task -> TaskRow(task, now) { pages = pages + ProgressPage.Task(task.id) } }
                        }
                        is ProgressPage.Task -> TaskPage(computer, sessionKey, page.id, progress?.tasks?.find { it.id == page.id })
                        ProgressPage.Pulls -> PullsPage(computer, sessionKey, onOpenPull) { pages = pages + ProgressPage.Pull(it) }
                        is ProgressPage.Pull -> PullPage(computer, sessionKey, page.url) { mark, what -> pages = pages + ProgressPage.HandOver(mark, what) }
                        is ProgressPage.HandOver -> HandOverPage(computer, sessionKey, page.mark, page.what, onBack = back)
                    }
                }
            }
        }
    }
}

private fun titleOf(page: ProgressPage): Int = when (page) {
    ProgressPage.Plan -> R.string.plan
    ProgressPage.Agents -> R.string.subagents
    ProgressPage.Tasks -> R.string.background_tasks
    is ProgressPage.Task -> R.string.background_task
    ProgressPage.Pulls -> R.string.pull_requests
    is ProgressPage.Pull -> R.string.pull_request
    is ProgressPage.HandOver -> if (page.what == HandOverKind.Checks) R.string.hand_checks else R.string.hand_reviews
}

/** The time, every second while something [isRunning]. */
@Composable
private fun rememberSeconds(isRunning: Boolean) = produceState(System.currentTimeMillis(), isRunning) {
    value = System.currentTimeMillis()
    while (isRunning) {
        delay(1000)
        value = System.currentTimeMillis()
    }
}

@Composable
private fun <T> Listed(items: List<T>?, progress: SessionProgress?, list: LazyListState, row: @Composable (T) -> Unit) {
    if (items.isNullOrEmpty()) return Hint(stringResource(R.string.nothing_there), Modifier.padding(horizontal = 2.dp, vertical = 16.dp))
    LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = 20.dp)) {
        items(items) { row(it) }
        if (progress?.more == true) item(key = "more") { Hint(stringResource(R.string.more_progress), Modifier.padding(horizontal = 2.dp, vertical = 12.dp)) }
    }
}

@Composable
fun PageRow(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 16.dp, vertical = 10.dp), Arrangement.spacedBy(3.dp, Alignment.CenterVertically), content = content)
    HorizontalDivider(Modifier.padding(start = 16.dp), color = palette.border)
}

@Composable
fun Title(text: String, color: Color = palette.text, weight: FontWeight? = null) = Text(text, color = color, fontSize = 16.sp, lineHeight = 22.sp, fontWeight = weight)

@Composable
fun State(text: String, color: Color) = Text(text, color = color, fontSize = 13.sp, lineHeight = 18.sp)

@Composable
private fun StepRow(step: PlanStep) = PageRow(Modifier.semantics(mergeDescendants = true) {}) {
    val isActive = step.state == StepState.Active
    Title(step.text, if (step.state == StepState.Pending) palette.muted else palette.text, FontWeight.SemiBold.takeIf { isActive })
    State(stringResource(describe(step.state)), if (isActive) palette.accent else if (step.state == StepState.Done) palette.ok else palette.muted)
}

@Composable
private fun AgentRow(agent: Subagent, now: Long) = PageRow(Modifier.semantics(mergeDescendants = true) {}) {
    Title(agent.title)
    State("${stringResource(describe(agent.state))} · ${elapsedText(secondsOf(agent.since, agent.took, now))}", colorOf(agent.state))
}

@Composable
private fun TaskRow(task: BackgroundTask, now: Long, onOpen: () -> Unit) = PageRow(Modifier.clickable(role = Role.Button, onClick = onOpen)) {
    Title(task.title)
    TaskStatus(task, now)
}

@Composable
private fun TaskStatus(task: BackgroundTask, now: Long) {
    val state = stringResource(if (task.isStopping && task.state == TaskState.Running) R.string.task_stopping else describe(task.state))
    val exit = task.exit?.takeIf { task.state == TaskState.Failed }?.let { stringResource(R.string.exit_code, it) }
    State(listOfNotNull(state, exit, elapsedText(secondsOf(task.since, task.took, now))).joinToString(" · "), colorOf(task.state))
    val problem = if (task.state == TaskState.Running) task.stopError else task.error
    if (!problem.isNullOrEmpty()) State(problem, palette.danger)
}

/** [task] is null once the computer does not list it any more. */
@Composable
private fun TaskPage(computer: Computer, sessionKey: String, id: String, task: BackgroundTask?) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    val mayStop by computer.state.watch { it.access != Access.Read }
    val isRunning = task?.state == TaskState.Running
    val now by rememberSeconds(isRunning)
    val output = rememberOutput(computer, sessionKey, id, isRunning)
    val known = output.value
    val lines = remember(known?.output) { textLines(known?.output.orEmpty()) }
    val list = rememberLazyListState()
    val isAtEnd by remember { derivedStateOf { !list.canScrollForward } }
    // Before anything was scrolled, the command and the state are worth more than the last line.
    var follows by remember { mutableStateOf(false) }
    LaunchedEffect(list) { list.interactionSource.interactions.collect { follows = false } }
    LaunchedEffect(list.isScrollInProgress) { if (!list.isScrollInProgress) follows = isAtEnd && list.canScrollBackward }
    LaunchedEffect(lines) { if (follows) list.scrollToItem(maxOf(0, list.layoutInfo.totalItemsCount - 1)) }

    Box(Modifier.fillMaxSize()) {
        SelectionContainer {
            LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = 24.dp)) {
                item(key = "about") {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), Arrangement.spacedBy(8.dp)) {
                        if (task == null) {
                            Small(stringResource(R.string.task_missing))
                        } else {
                            Title(task.title, weight = FontWeight.SemiBold)
                            DisableSelection { TaskStatus(task, now) }
                        }
                        if (isRunning && mayStop) {
                            DisableSelection {
                                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    SideButton(stringResource(if (task.isStopping) R.string.task_stopping else R.string.stop), enabled = isOnline && !task.isStopping) {
                                        scope.launch { describe(logic.ask<ActionResult> { computer.stopTask(sessionKey, id, it) })?.let(notice) }
                                    }
                                    Small(stringResource(R.string.stop_task_hint))
                                }
                            }
                        }
                    }
                    HorizontalDivider(color = palette.border)
                }
                if (output.isWaiting) item(key = "waiting") { Waiting(output) }
                if (known == null) return@LazyColumn
                item(key = "command") { CommandText(known) }
                item(key = "output") {
                    DisableSelection {
                        Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 6.dp), Arrangement.spacedBy(4.dp)) {
                            Small(stringResource(R.string.output))
                            when {
                                known.isUnreadable -> State(stringResource(R.string.output_unreadable), palette.warning)
                                known.output.isEmpty() -> Small(stringResource(if (isRunning) R.string.no_output_yet else R.string.no_output))
                                known.isCut -> State(stringResource(R.string.output_cut), palette.warning)
                            }
                        }
                    }
                }
                items(lines) { Text(it.text, Modifier.fillMaxWidth().padding(horizontal = 16.dp), style = LineStyle) }
            }
        }
        if (!isAtEnd) {
            Pill(Modifier.align(Alignment.BottomEnd), onClick = {
                scope.launch {
                    list.scrollToItem(maxOf(0, list.layoutInfo.totalItemsCount - 1))
                    follows = true
                }
            }) {
                Icon(painterResource(R.drawable.ic_latest), null, Modifier.size(16.dp))
                Text(stringResource(R.string.latest), fontSize = 14.sp)
            }
        }
    }
}

@Composable
private fun CommandText(known: TaskOutput) {
    val command = known.command?.takeIf { it.isNotEmpty() } ?: return
    Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp), Arrangement.spacedBy(4.dp)) {
        CodeView(command, stringResource(R.string.command))
        if (known.isCommandCut) State(stringResource(R.string.command_cut), palette.warning)
    }
}

/** Asks again and again while it runs and is looked at, and once more after it ended. */
@Composable
private fun rememberOutput(computer: Computer, sessionKey: String, id: String, isRunning: Boolean): Loaded<TaskOutput> {
    val logic = LocalLogic.current
    val lifecycle = LocalLifecycleOwner.current
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    var tries by remember { mutableIntStateOf(0) }
    var value by remember { mutableStateOf<TaskOutput?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    val resources = LocalResources.current
    LaunchedEffect(isOnline, isRunning, tries) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            do {
                val answer = logic.ask<Answer<TaskOutput>> { computer.getTaskOutput(sessionKey, id, value, it) }
                when (answer) {
                    is Answer.Got -> {
                        value = answer.value
                        failure = null
                    }
                    is Answer.Failed -> {
                        failure = describe(answer.result, resources, R.string.task_missing)
                        return@repeatOnLifecycle
                    }
                }
                delay(ASKED_AGAIN_AFTER)
            } while (isRunning)
        }
    }
    return Loaded(value, failure, isOnline, retry = { tries += 1 })
}

/** For the list of sessions, where only the pull requests can be looked at. */
@Composable
private fun PullsPage(computer: Computer, sessionKey: String, onOpenPull: (() -> Unit)?, onOpen: (String) -> Unit) {
    // The computer does not say when one changes, but the summary does.
    val summary by computer.state.watch { it.find(sessionKey)?.session?.pulls }
    val loaded = rememberLoaded<PullRequests>(computer, summary, renews = true, whenMissing = R.string.missing) { getPulls(sessionKey, it) }
    val context = LocalContext.current
    val notice = rememberNotice()
    val canFinish by computer.state.watch { it.canFinish }
    val canOpen by computer.state.watch { it.access != Access.Read && it.find(sessionKey)?.session?.abilities?.contains(Ability.OpenPull) == true }
    val known = loaded.value
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 20.dp)) {
        if (onOpenPull != null && canOpen) item(key = "new") { SideButton(stringResource(R.string.open_pull), Modifier.padding(start = 16.dp, top = 12.dp), onClick = onOpenPull) }
        if (loaded.isWaiting) item(key = "waiting") { Waiting(loaded) }
        if (known == null) return@LazyColumn
        if (known.pulls.isEmpty()) item(key = "empty") { Hint(stringResource(R.string.nothing_there), Modifier.padding(horizontal = 2.dp, vertical = 16.dp)) }
        items(known.pulls) { pull -> PullRow(pull, hasPage = canFinish) { if (canFinish) onOpen(pull.url) else openPull(context, pull.url)?.let(notice) } }
        if (known.more) item(key = "more") { Hint(stringResource(R.string.more_progress), Modifier.padding(horizontal = 2.dp, vertical = 12.dp)) }
    }
}

@Composable
private fun PullRow(pull: PullRequest, hasPage: Boolean, onOpen: () -> Unit) {
    val label = stringResource(if (hasPage) R.string.pull_details else R.string.open_in_browser)
    PageRow(Modifier.clickable(onClickLabel = label, role = Role.Button, onClick = onOpen)) {
        PullAbout(pull)
        Text(label, color = palette.accent, fontSize = 13.sp, lineHeight = 18.sp)
    }
}

@Composable
fun PullAbout(pull: PullRequest) {
    val color = colorOf(pull.state)
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_pull), null, Modifier.size(16.dp), color)
        State(stringResource(describe(pull.state)), color)
        pull.added?.let { State("+$it", palette.ok) }
        pull.deleted?.let { State("−$it", palette.danger) }
    }
    if (!pull.title.isNullOrEmpty()) Title(pull.title.orEmpty())
    Small("${pull.repo} #${pull.number}")
}

/** Why it was not opened, or null. */
fun openPull(context: Context, url: String): Int? {
    if (!isPullPage(url)) return R.string.pull_not_a_page
    return openPage(context, url)
}

/** Why it was not opened, or null. Only for what was checked before. */
fun openPage(context: Context, url: String): Int? {
    return try {
        context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()).addCategory(Intent.CATEGORY_BROWSABLE))
        null
    } catch (_: ActivityNotFoundException) {
        R.string.no_browser
    }
}
