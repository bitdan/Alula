package io.github.bitdan.alula.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.material3.Checkbox
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.markdown.parseMarkdown
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Card
import io.github.bitdan.alula.protocol.CardAnswer
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.ChangeKind
import io.github.bitdan.alula.protocol.Decision
import io.github.bitdan.alula.protocol.PermissionRequest
import io.github.bitdan.alula.protocol.Question
import io.github.bitdan.alula.protocol.QuestionAnswer
import io.github.bitdan.alula.protocol.Remember
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.isAnswered
import io.github.bitdan.alula.sync.toggleOption
import io.github.bitdan.alula.sync.writeAnswer
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** What was put into a card so far. */
private class CardInput(card: Card) {
    val questions = (card.content as? CardContent.Questions)?.questions.orEmpty()
    val answers = mutableStateListOf(*Array(questions.size) { QuestionAnswer(emptyList(), "") })
    val ownAnswers = questions.map { TextFieldState() }
    val feedback = TextFieldState()
    var isSentBack by mutableStateOf(false)
}

/**
 * Outlives scrolling away and changing to another session. By everything that a card says: after a
 * restart, the computer may use the same id for another card.
 */
private val inputs = HashMap<Pair<String, Card>, CardInput>()

/** Something the agent waits for. Leaves the conversation once the computer says it is settled. */
@Composable
fun CardView(computer: Computer, sessionKey: String, card: Card) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val input = remember(sessionKey, card) { inputs.getOrPut(sessionKey to card) { CardInput(card) } }
    val isAnswered by computer.state.watch(card.id) { card.id in it.answeredCards }
    val canOperate by computer.state.watch { it.access != Access.Read && it.status == LinkStatus.Online }
    val isReader by computer.state.watch { it.access == Access.Read }
    val enabled = canOperate && !isAnswered
    val answer = { value: CardAnswer ->
        scope.launch {
            val result = logic.ask<ActionResult> { computer.answerCard(sessionKey, card.id, value, it) }
            describe(result)?.let(notice)
            if (result == ActionResult.Done && value == CardAnswer.Decide(Decision.Deny)) input.isSentBack = true
        }
        Unit
    }

    val shape = RoundedCornerShape(12.dp)
    Column(
        Modifier.fillMaxWidth().alpha(if (isAnswered) 0.6f else 1f).background(palette.card, shape).border(1.dp, palette.accent, shape).padding(14.dp),
        Arrangement.spacedBy(10.dp),
    ) {
        DisableSelection { Text(stringResource(titleOf(card.content)), Modifier.semantics { heading() }, fontSize = 15.sp, fontWeight = FontWeight.SemiBold) }
        CardBody(card.content)
        DisableSelection {
            if (card.content is CardContent.Questions) Questions(input, enabled, answer)
            if (card.content is CardContent.Plan) {
                if (input.isSentBack && !isAnswered) Note(stringResource(R.string.plan_still_waiting), isUrgent = true)
                if (Decision.Deny in card.decisions) CardField(input.feedback, stringResource(R.string.feedback), enabled)
            }
            val hasButtons = card.decisions.isNotEmpty() && !(isReader && card.content is CardContent.Setup)
            if (hasButtons) Decisions(card, enabled) { decision ->
                val feedback = input.feedback.text.trim().toString().ifEmpty { null }
                answer(CardAnswer.Decide(decision, feedback.takeIf { decision == Decision.Deny && card.content is CardContent.Plan }))
            }
            if (isAnswered) Note(stringResource(R.string.answer_sent))
        }
    }
}

@Composable
private fun Note(text: String, isUrgent: Boolean = false) =
    Text(text, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = if (isUrgent) palette.accent else palette.muted, fontSize = 13.sp, lineHeight = 18.sp)

@Composable
private fun Decisions(card: Card, enabled: Boolean, onDecide: (Decision) -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (decision in card.decisions) {
            val label = stringResource(labelOf(decision, card))
            if (decision == Decision.Allow) MainButton(label, enabled = enabled) { onDecide(decision) } else SideButton(label, enabled = enabled) { onDecide(decision) }
        }
    }
}

@StringRes
private fun labelOf(decision: Decision, card: Card): Int {
    val isPlan = card.content is CardContent.Plan
    return when (decision) {
        Decision.Allow -> if (isPlan) R.string.approve_plan else R.string.allow
        Decision.AllowRemember -> when {
            isPlan -> R.string.approve_plan_and_edits
            card.remember == Remember.Always -> R.string.allow_always
            else -> R.string.allow_session
        }
        Decision.Deny -> if (isPlan) R.string.reject_plan else R.string.deny
        Decision.Cancel -> R.string.cancel_turn
    }
}

/** Nothing is left out or folded away without saying so: whoever allows a command has to see all of it. */
@Composable
private fun CardBody(content: CardContent) {
    when (content) {
        is CardContent.Command -> {
            Words(content.reason)
            Code(content.command)
            if (content.folder.isNotEmpty()) Note(stringResource(R.string.folder, content.folder))
        }
        is CardContent.Files -> {
            Words(content.reason)
            for (file in content.files) {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    val change = when (file.change) {
                        ChangeKind.Add -> R.string.change_add
                        ChangeKind.Update -> R.string.change_update
                        ChangeKind.Delete -> R.string.change_delete
                    }
                    Text("${stringResource(change)} ${file.path}", style = CodeStyle)
                    if (file.diff.isNotEmpty()) DiffView(file.diff)
                    if (file.cut != null) Text(stringResource(R.string.diff_cut), color = palette.danger, fontSize = 13.sp, lineHeight = 18.sp)
                }
            }
        }
        is CardContent.Permissions -> {
            Words(content.reason)
            for (permission in content.permissions) Text("• ${kindOf(permission)} ${permission.path.orEmpty()}", style = CodeStyle)
        }
        is CardContent.Tool -> {
            Words(content.name)
            if (content.detail.isNotEmpty()) Code(content.detail)
        }
        is CardContent.Delegation -> {
            Words(content.title)
            Words(content.text)
            val worktree = if (content.worktree) stringResource(R.string.new_worktree) else ""
            Note(listOf(content.folder, worktree, content.mode).filter { it.isNotEmpty() }.joinToString(" · "))
        }
        is CardContent.Setup -> {
            DisableSelection { Note(stringResource(R.string.setup_hint)) }
            Code(content.command)
            val folder = if (content.folder == ".") stringResource(R.string.worktree_root) else content.folder
            Note(stringResource(R.string.folder, folder))
            Note(stringResource(R.string.setup_repo, content.repo))
            if (content.env.isNotEmpty()) {
                Note(stringResource(R.string.setup_env))
                Code(content.env.joinToString("\n"))
            }
        }
        is CardContent.Plan -> MarkdownView(remember(content.text) { parseMarkdown(content.text) })
        is CardContent.Questions -> Unit
        is CardContent.Computer -> {
            Words(content.text)
            Text(stringResource(R.string.on_computer), color = palette.warning, fontSize = 13.sp, lineHeight = 18.sp)
        }
    }
}

@Composable
private fun kindOf(permission: PermissionRequest): String = when (permission.kind) {
    "network" -> stringResource(R.string.permission_network)
    "read" -> stringResource(R.string.permission_read)
    "write" -> stringResource(R.string.permission_write)
    else -> permission.kind
}

@Composable
private fun Words(text: String) {
    if (text.isNotEmpty()) Text(text, fontSize = 15.sp, lineHeight = 22.sp)
}

/** Wrapped, unlike other code: the end of a long line must not be out of sight. */
@Composable
private fun Code(text: String) =
    Text(text, Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(palette.code).padding(10.dp), style = CodeStyle)

@Composable
private fun Questions(input: CardInput, enabled: Boolean, onAnswer: (CardAnswer) -> Unit) {
    input.questions.forEachIndexed { index, question ->
        val answer = input.answers[index]
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (question.header.isNotEmpty()) Note(question.header)
            Text(question.question, fontSize = 15.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold)
            if (question.multi) Note(stringResource(R.string.multi_hint))
            question.options.indices.forEach { option ->
                Option(question, option, option in answer.options, enabled) { input.answers[index] = toggleOption(answer, option, question) }
            }
            if (question.other || question.options.isEmpty()) OwnAnswer(input, index, question, enabled)
        }
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        MainButton(stringResource(R.string.submit), enabled = enabled && input.answers.all { it.isAnswered }) {
            onAnswer(CardAnswer.Answer(input.answers.map { it.copy(text = it.text.trim()) }))
        }
        SideButton(stringResource(R.string.skip), enabled = enabled) { onAnswer(CardAnswer.Skip) }
    }
}

@Composable
private fun Option(question: Question, index: Int, isChosen: Boolean, enabled: Boolean, onToggle: () -> Unit) {
    val option = question.options[index]
    val shape = RoundedCornerShape(10.dp)
    val action = if (question.multi) {
        Modifier.toggleable(isChosen, enabled, role = Role.Checkbox, onValueChange = { onToggle() })
    } else {
        Modifier.selectable(isChosen, enabled, role = Role.RadioButton, onClick = onToggle)
    }
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(if (isChosen) palette.selected else palette.background)
            .border(1.dp, if (isChosen) palette.accent else palette.border, shape)
            .then(action)
            .heightIn(min = 48.dp)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        if (question.multi) Checkbox(isChosen, onCheckedChange = null, enabled = enabled) else RadioButton(isChosen, onClick = null, enabled = enabled)
        Column(Modifier.weight(1f)) {
            Text(option.label, fontSize = 15.sp, lineHeight = 22.sp)
            if (option.description.isNotEmpty()) Note(option.description)
        }
    }
}

@Composable
private fun OwnAnswer(input: CardInput, index: Int, question: Question, enabled: Boolean) {
    val field = input.ownAnswers[index]
    LaunchedEffect(field) {
        snapshotFlow { field.text.toString() }.drop(1).collect { input.answers[index] = writeAnswer(input.answers[index], it, question) }
    }
    // Choosing an option instead empties the box.
    val isUnused = input.answers[index].text.isEmpty()
    LaunchedEffect(isUnused, input.answers[index].options) {
        if (isUnused && field.text.isNotEmpty() && input.answers[index].options.isNotEmpty()) field.clearText()
    }
    CardField(field, stringResource(R.string.own_answer), enabled)
}

@Composable
private fun CardField(state: TextFieldState, label: String, enabled: Boolean) {
    val shape = RoundedCornerShape(10.dp)
    PlainField(
        state,
        label,
        Modifier.fillMaxWidth().background(palette.background, shape).border(1.dp, palette.border, shape).heightIn(min = 48.dp, max = 140.dp).padding(horizontal = 12.dp, vertical = 12.dp),
        label,
        TextFieldLineLimits.MultiLine(),
        KeyboardOptions(KeyboardCapitalization.Sentences),
        enabled,
    )
}
