package io.github.bitdan.alula.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.selection.SelectionContainer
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
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.IssueList
import io.github.bitdan.alula.protocol.IssueRow
import io.github.bitdan.alula.protocol.IssueView
import io.github.bitdan.alula.protocol.Project
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.matches
import io.github.bitdan.alula.sync.namesIssue
import io.github.bitdan.alula.sync.splitIntoChunks
import kotlinx.coroutines.launch

// Starting from an issue on GitHub. What it says is never read as Markdown.

/** A new object for every try, also for the same words. */
private class Asked(val repo: String?, val search: String = "")

/** The open issues of a project. [onChoose] gets one that was read in full. */
@Composable
fun IssuePicker(computer: Computer, project: Project, onChoose: (IssueView) -> Unit) {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val query = rememberTextFieldState()
    var asked by remember { mutableStateOf(Asked(null)) }
    var answered by remember { mutableStateOf<Asked?>(null) }
    var list by remember { mutableStateOf<IssueList?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    var isListed by remember { mutableStateOf(false) }
    var isReading by remember { mutableStateOf(false) }
    LaunchedEffect(asked) {
        failure = null
        when (val answer = logic.ask<Answer<IssueList>> { computer.getIssues(project.path, asked.repo, asked.search, it) }) {
            is Answer.Got -> {
                list = answer.value
                failure = answer.value.stop?.let { describe(ActionResult.Stopped(it), resources) }
            }
            is Answer.Failed -> failure = describe(answer.result, resources, R.string.project_gone)
        }
        isListed = failure == null
        answered = asked
    }

    val isLoading = answered !== asked
    val typed = query.text.trim().toString()
    val read = { issue: String ->
        if (!isReading) {
            isReading = true
            failure = null
            scope.launch {
                when (val answer = logic.ask<Answer<IssueView>> { computer.getIssue(project.path, list?.repo, issue, it) }) {
                    is Answer.Got -> onChoose(answer.value)
                    is Answer.Failed -> failure = describe(answer.result, resources, R.string.project_gone)
                }
                isReading = false
            }
        }
    }
    SheetPage {
        list?.let { known ->
            Repositories(known) {
                query.edit { replace(0, length, "") }
                asked = Asked(it)
            }
        }
        SearchBox(query, label = stringResource(R.string.issue_filter))
        val isOne = namesIssue(typed)
        if (typed.isNotEmpty() && (isOne || typed != asked.search)) {
            Group {
                val label = stringResource(if (isOne) R.string.issue_open else R.string.issue_find, typed)
                GroupRow(label, icon = R.drawable.ic_search, enabled = !isReading && !isLoading) {
                    if (isOne) read(typed) else asked = Asked(list?.repo, typed)
                }
            }
        }
        if (isReading) Hint(stringResource(R.string.issue_reading)) else if (isLoading) Hint(stringResource(R.string.issue_listing))
        failure?.let { Failure(it) }
        if (!isListed && !isLoading && !isReading) SideButton(stringResource(R.string.retry)) { asked = Asked(asked.repo, asked.search) }
        val known = list?.takeIf { !isLoading && it.stop == null } ?: return@SheetPage
        // GitHub also looks into the text, so what it found is shown as it is.
        val rows = known.issues.filter { isOne || typed == asked.search || matches(typed, it.title, *it.labels.toTypedArray()) }
        if (rows.isEmpty()) {
            if (failure == null) Hint(stringResource(if (typed.isEmpty()) R.string.issue_none else R.string.issue_no_match))
        } else {
            Group { GroupRows(rows) { GroupRow(it.title, note = aboutOf(it), enabled = !isReading) { read(it.number.toString()) } } }
        }
        if (known.more) Hint(stringResource(R.string.issue_more))
    }
}

@Composable
private fun Repositories(list: IssueList, onChoose: (String) -> Unit) {
    var isOpen by remember(list.repo) { mutableStateOf(false) }
    Group {
        when {
            list.repos.size < 2 -> InfoRow(stringResource(R.string.issue_repo), list.repo)
            isOpen -> GroupRows(list.repos) { GroupRow(it, isChosen = it == list.repo) { if (it == list.repo) isOpen = false else onChoose(it) } }
            else -> GroupRow(stringResource(R.string.issue_repo), list.repo) { isOpen = true }
        }
    }
}

@Composable
private fun aboutOf(issue: IssueRow): String {
    val resources = LocalResources.current
    val ago = issue.at?.let { agoText(it, System.currentTimeMillis(), resources) }.orEmpty()
    return (listOf("#${issue.number}") + issue.labels.take(2) + ago).filter { it.isNotEmpty() }.joinToString(" · ")
}

/** The issue a new chat is about. */
@Composable
fun IssueCard(issue: IssueView, enabled: Boolean, onRead: () -> Unit, onRemove: () -> Unit) = Group {
    Row(Modifier.fillMaxWidth().padding(start = 14.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Text(aboutOf(issue), Modifier.weight(1f), color = if (issue.isOpen) palette.muted else palette.warning, fontSize = 13.sp, lineHeight = 18.sp)
        if (enabled) SymbolButton(R.drawable.ic_close, stringResource(R.string.issue_remove), onClick = onRemove)
    }
    Column(Modifier.padding(start = 14.dp, end = 14.dp, bottom = 10.dp), Arrangement.spacedBy(4.dp)) {
        Text(issue.title, fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold)
        if (issue.text.isNotEmpty()) Text(issue.text, color = palette.muted, fontSize = 14.sp, lineHeight = 20.sp, maxLines = 3, overflow = TextOverflow.Ellipsis)
    }
    GroupLine()
    val open = Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onRead).heightIn(min = 48.dp).padding(horizontal = 14.dp, vertical = 12.dp)
    Text(stringResource(R.string.issue_read_all), open, color = palette.accent, fontSize = 15.sp, lineHeight = 22.sp)
}

@Composable
private fun aboutOf(issue: IssueView): String {
    val state = if (issue.isOpen) null else stringResource(R.string.issue_closed)
    return listOfNotNull(issue.name, "@${issue.author}", state).joinToString(" · ")
}

/** All that goes to the agent besides what the user wrote. */
@Composable
fun IssueText(issue: IssueView) {
    val chunks = remember(issue) { splitIntoChunks(issue.text) }
    SheetPage {
        SelectionContainer {
            Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
                Text(aboutOf(issue), color = palette.muted, fontSize = 13.sp)
                Text(issue.title, fontSize = 17.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold)
                // One text, however long: a gap between the parts would look like one in the issue.
                Column { for (chunk in chunks) Text(chunk, fontSize = 15.sp, lineHeight = 22.sp) }
            }
        }
        if (issue.text.isEmpty()) Hint(stringResource(R.string.issue_no_body))
        if (issue.comments > 0) Hint(stringResource(R.string.issue_comments, issue.comments))
    }
}

/** The name of the new branch. */
@Composable
fun BranchField(branch: TextFieldState, enabled: Boolean) = Group {
    val label = stringResource(R.string.issue_branch)
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 14.dp, vertical = 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Text(label, fontSize = 16.sp, lineHeight = 22.sp)
        PlainField(branch, label, Modifier.weight(1f), enabled = enabled)
    }
}
