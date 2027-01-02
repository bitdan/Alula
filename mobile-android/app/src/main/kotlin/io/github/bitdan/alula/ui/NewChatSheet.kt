package io.github.bitdan.alula.ui

import android.content.Context
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.edit
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.IssueView
import io.github.bitdan.alula.protocol.StartOptions
import io.github.bitdan.alula.protocol.StopReason
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.ChatDefaults
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.NEW_CHAT
import io.github.bitdan.alula.sync.NewChat
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.firstChoice
import io.github.bitdan.alula.sync.matches
import kotlinx.coroutines.launch

private enum class ChatPage(@param:StringRes val title: Int) {
    Main(R.string.new_chat),
    Project(R.string.project),
    Folder(R.string.choose_folder),
    Issue(R.string.choose_issue),
    IssueText(R.string.issue_text),
    Place(R.string.work_in),
    Agent(R.string.agent),
    Model(R.string.model),
    Effort(R.string.effort),
    Mode(R.string.mode),
}

/** What to ask for before anything else. */
enum class NewChatFirst { Folder, Issue }

/** [onOpen] gets the new session, once the computer lists it. */
@Composable
fun NewChatSheet(paired: PairedComputer, start: NewChatStart, first: NewChatFirst? = null, onClose: () -> Unit, onOpen: (String) -> Unit) {
    val computer = paired.computer
    val defaults = LocalContext.current.getSharedPreferences("new_chat", Context.MODE_PRIVATE)
    val key = paired.id
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val access by computer.state.watch { it.access }
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    var page by remember { mutableStateOf(ChatPage.Main) }
    var options by remember(computer) { mutableStateOf<StartOptions?>(null) }
    var chat by remember(computer) { mutableStateOf<NewChat?>(null) }
    // The way to an issue leads over its project.
    var wantsIssue by remember { mutableStateOf(first == NewChatFirst.Issue) }
    var isFailed by remember { mutableStateOf(false) }
    var isStarting by remember { mutableStateOf(false) }
    var isAdding by remember { mutableStateOf(false) }
    val text = rememberTextFieldState()
    val branch = rememberTextFieldState()
    var problem by remember { mutableStateOf<String?>(null) }
    val resources = LocalResources.current
    val images by computer.state.watch { it.drafts[NEW_CHAT]?.images.orEmpty() }
    val limits by computer.state.watch { it.imageLimits }
    val forImages = stringResource(R.string.look_at_images)

    // Like the text, the pictures go with the sheet.
    DisposableEffect(computer) { onDispose { logic.post { computer.deleteDraft(NEW_CHAT) } } }

    LaunchedEffect(computer, isOnline, isFailed) {
        if (!isOnline) {
            options = null
            page = ChatPage.Main
        }
        if (options != null || isFailed || !isOnline) return@LaunchedEffect
        when (val answer = logic.ask<Answer<StartOptions>> { computer.getStartOptions(it) }) {
            is Answer.Failed -> isFailed = answer.result is ActionResult.Refused
            is Answer.Got -> {
                options = answer.value
                if (chat != null) return@LaunchedEffect
                val last = defaults.getString("$key.agent", null)?.let {
                    ChatDefaults(it, defaults.getString("$key.model", null), defaults.getString("$key.effort", null), defaults.getString("$key.mode", null))
                }
                chat = firstChoice(answer.value, start, access, last)
                if (chat != null && first != null) page = if (first == NewChatFirst.Folder) ChatPage.Folder else ChatPage.Project
            }
        }
    }

    val known = options
    val choice = chat
    val sessions by computer.state.watch { it.sessions }
    val trees = choice?.trees(known, sessions).orEmpty()
    val validPlace = choice?.validPlace(trees) != false && (choice?.isWorktree != true || known?.canUseWorktree == true)
    val back = { page = if (page == ChatPage.Folder) ChatPage.Project else ChatPage.Main }
    val choose = { next: NewChat ->
        // Words that nobody touched go with the issue they are about.
        if (next.issue == null && text.text.toString() == choice?.issue?.ask) text.clearText()
        chat = next
        problem = null
        page = if (wantsIssue && known?.canUseIssues == true) ChatPage.Issue else ChatPage.Main
        wantsIssue = false
    }
    val chooseIssue = { issue: IssueView ->
        if (text.text.isBlank() || text.text.toString() == choice?.issue?.ask) text.setTextAndPlaceCursorAtEnd(issue.ask)
        branch.setTextAndPlaceCursorAtEnd(issue.branch)
        choice?.let { choose(it.copy(issue = issue, reuse = null)) }
        Unit
    }
    val send = {
        isStarting = true
        problem = null
        scope.launch {
            try {
                val operation = choice?.copy(branch = branch.text.toString())?.start(text.text.trim().toString().ifEmpty { forImages }) ?: return@launch
                when (val answer = logic.ask<Answer<String>> { computer.startSession(operation, it) }) {
                    is Answer.Failed -> {
                        val stop = (answer.result as? ActionResult.Stopped)?.stop
                        val seen = choice.issue
                        if (stop?.why == StopReason.Changed && seen != null) {
                            problem = resources.getString(R.string.issue_changed)
                            when (val again = logic.ask<Answer<IssueView>> { computer.getIssue(choice.project?.path.orEmpty(), seen.repo, seen.number.toString(), it) }) {
                                is Answer.Got -> chat = choice.copy(issue = again.value)
                                is Answer.Failed -> problem = describe(again.result, resources, R.string.project_gone)
                            }
                        } else if (choice.reuse != null && answer.result == ActionResult.Refused(ErrorCode.NotPossible)) {
                            problem = resources.getString(R.string.reuse_gone)
                        } else if (stop != null) {
                            problem = describe(answer.result, resources)
                        } else {
                            whyNotStarted(answer.result, choice.isWorktree || choice.reuse != null || seen != null)?.let(notice)
                        }
                    }
                    is Answer.Got -> {
                        defaults.edit {
                            putString("$key.agent", choice.agent)
                            putString("$key.model", choice.model)
                            putString("$key.effort", choice.effort)
                            putString("$key.mode", choice.mode)
                        }
                        onClose()
                        onOpen(answer.value)
                    }
                }
            } finally {
                isStarting = false
            }
        }
        Unit
    }

    val project = choice?.project
    val issue = choice?.issue
    Sheet(stringResource(page.title), onClose, onBack = if (page == ChatPage.Main) null else back) {
        when {
            page == ChatPage.Folder && choice != null -> FolderPicker(computer) { choose(choice.withProject(it)) }
            page == ChatPage.Issue && project != null -> IssuePicker(computer, project, chooseIssue)
            page == ChatPage.IssueText && issue != null -> IssueText(issue)
            page == ChatPage.Main || known == null || choice == null -> SheetPage {
                Message(text) {
                    if (images.isNotEmpty()) {
                        ImageStrip(images, Modifier.padding(horizontal = 14.dp), if (isStarting) null else { image -> logic.post { computer.removeImage(NEW_CHAT, image.id) } })
                    }
                    if (isAdding) Text(stringResource(R.string.adding_images), Modifier.padding(horizontal = 14.dp), color = palette.muted, fontSize = 13.sp)
                    limits?.takeIf { known?.canUseImages == true }?.let { most ->
                        AddImages(most, if (isStarting) 0 else most.count.toInt() - images.size, isAdding, { isAdding = it }, notice) { prepared ->
                            logic.ask { answer -> answer(computer.addImages(NEW_CHAT, prepared)) }
                        }
                    }
                }
                when {
                    !isOnline -> Hint(stringResource(R.string.error_offline))
                    isFailed -> {
                        Hint(stringResource(R.string.no_start_options))
                        SideButton(stringResource(R.string.retry)) { isFailed = false }
                    }
                    known == null -> Hint(stringResource(R.string.loading_short))
                    known.projects.isEmpty() && choice?.project == null -> Hint(stringResource(R.string.no_projects))
                }
                // Leaving this page would drop the pictures that are not ready yet.
                val open = { next: ChatPage -> if (!isAdding && !isStarting) page = next }
                if (issue != null) IssueCard(issue, enabled = !isStarting, onRead = { open(ChatPage.IssueText) }) { choose(choice.copy(issue = null)) }
                if (known != null && choice != null) Summary(known, choice, trees, open)
                if (known != null && !validPlace) Failure(stringResource(R.string.reuse_gone))
                if (issue != null) BranchField(branch, enabled = !isStarting)
                problem?.let { Failure(it) }
                val hasContent = text.text.isNotBlank() || images.isNotEmpty()
                val canStart = known != null && validPlace && hasContent && !isAdding && choice?.project != null && isOnline && !isStarting
                MainButton(stringResource(if (isStarting) R.string.starting else R.string.start), Modifier.fillMaxWidth(), canStart, send)
            }
            else -> SheetPage { Choices(page, known, choice, trees, access, onFolder = { page = ChatPage.Folder }, choose) }
        }
    }
}

@Composable
private fun Message(text: TextFieldState, images: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.surface)) {
        PlainField(
            text,
            stringResource(R.string.message_label),
            Modifier.fillMaxWidth().heightIn(min = 96.dp, max = 200.dp).padding(horizontal = 14.dp, vertical = 12.dp),
            stringResource(R.string.new_chat_placeholder),
            TextFieldLineLimits.MultiLine(minHeightInLines = 3),
            KeyboardOptions(KeyboardCapitalization.Sentences),
        )
        images()
    }

@Composable
private fun Summary(options: StartOptions, chat: NewChat, trees: List<LocalSession>, onOpen: (ChatPage) -> Unit) {
    val usual = stringResource(R.string.usual)
    val agent = options.agents.find { it.id == chat.agent } ?: return
    val model = agent.options.models.find { it.id == chat.model }
    val mode = agent.modes.find { it.id == chat.mode }
    val rows = listOfNotNull(
        ChatPage.Project to (chat.project?.name ?: stringResource(R.string.choose_folder)),
        if (options.canUseIssues && chat.project != null) ChatPage.Issue to (chat.issue?.let { "#${it.number}" } ?: stringResource(R.string.issue_none_chosen)) else null,
        if (options.canUseWorktree || chat.isWorktree || trees.isNotEmpty() || chat.reuse != null || chat.issue != null) {
            ChatPage.Place to (chat.reuse?.session?.branch ?: stringResource(if (chat.isWorktree || chat.issue != null) R.string.new_worktree else R.string.project_folder))
        } else null,
        ChatPage.Agent to agentName(agent.id),
        if (agent.options.models.isEmpty()) null else ChatPage.Model to (model?.name ?: usual),
        if (model?.efforts.isNullOrEmpty()) null else ChatPage.Effort to (model.efforts.find { it.id == chat.effort }?.name ?: usual),
        if (agent.modes.isEmpty()) null else ChatPage.Mode to (mode?.name ?: usual),
    )
    Group {
        GroupRows(rows) { (page, value) ->
            val isFullAuto = page == ChatPage.Mode && mode?.fullAuto == true
            val label = if (page == ChatPage.Issue) "Issue" else stringResource(page.title)
            // An issue is always worked on in a worktree of its own.
            if (page == ChatPage.Place && chat.issue != null) return@GroupRows InfoRow(label, value)
            GroupRow(label, value, icon = R.drawable.ic_full_auto.takeIf { isFullAuto }, isWarning = isFullAuto) { onOpen(page) }
        }
    }
}

@Composable
private fun ColumnScope.Choices(page: ChatPage, options: StartOptions, chat: NewChat, trees: List<LocalSession>, access: Access, onFolder: () -> Unit, onChoose: (NewChat) -> Unit) {
    val agent = options.agents.find { it.id == chat.agent }
    val models = agent?.options?.models.orEmpty()
    when (page) {
        ChatPage.Project -> {
            val query = rememberTextFieldState()
            val project = chat.project
            val projects = (listOfNotNull(project?.takeIf { one -> options.projects.none { it.path == one.path } })) + options.projects
            Group { GroupRow(stringResource(R.string.other_folder), icon = R.drawable.ic_folder, onClick = onFolder) }
            if (projects.size >= SEARCHED_FROM) SearchBox(query)
            Group {
                GroupRows(projects.filter { matches(query.text.toString(), it.name, it.path) }) {
                    GroupRow(it.name, note = it.path, isChosen = it.path == project?.path) { onChoose(chat.withProject(it)) }
                }
            }
        }
        ChatPage.Place -> Group {
            GroupRow(stringResource(R.string.project_folder), note = stringResource(R.string.project_folder_note), isChosen = !chat.isWorktree && chat.reuse == null) { onChoose(chat.copy(isWorktree = false, reuse = null)) }
            if (options.canUseWorktree) {
                GroupLine()
                GroupRow(stringResource(R.string.new_worktree), note = stringResource(R.string.new_worktree_note), isChosen = chat.isWorktree) { onChoose(chat.copy(isWorktree = true, reuse = null)) }
            }
            for (tree in trees) {
                GroupLine()
                GroupRow(tree.session.branch.orEmpty(), note = stringResource(R.string.reuse_note), isChosen = chat.reuse?.key == tree.key) {
                    onChoose(chat.copy(isWorktree = false, reuse = tree))
                }
            }
        }
        ChatPage.Agent -> Group {
            GroupRows(options.agents) {
                val note = if (it.isMissing) it.help.ifEmpty { stringResource(R.string.agent_missing) } else null
                GroupRow(agentName(it.id), note = note, isChosen = it.id == chat.agent, enabled = !it.isMissing) { onChoose(chat.with(it, access)) }
            }
        }
        ChatPage.Model -> ModelChoices(models, chat.model, enabled = true) { onChoose(chat.withModel(it.id, options)) }
        ChatPage.Effort -> EffortChoices(models.find { it.id == chat.model }?.efforts.orEmpty(), chat.effort, enabled = true) { onChoose(chat.copy(effort = it.id)) }
        ChatPage.Mode -> ModeChoices(agent?.modes.orEmpty(), chat.mode, access, enabled = true) { onChoose(chat.copy(mode = it.id)) }
        ChatPage.Main, ChatPage.Folder, ChatPage.Issue, ChatPage.IssueText -> Unit
    }
}

@StringRes
private fun whyNotStarted(result: ActionResult, isWorktree: Boolean): Int? = when ((result as? ActionResult.Refused)?.code) {
    ErrorCode.NotFound -> R.string.project_gone
    ErrorCode.NotPossible -> if (isWorktree) R.string.no_worktree else R.string.not_started
    ErrorCode.NeedsComputer -> if (isWorktree) R.string.setup_unapproved else describe(result)
    ErrorCode.Failed -> R.string.not_started
    else -> describe(result)
}
