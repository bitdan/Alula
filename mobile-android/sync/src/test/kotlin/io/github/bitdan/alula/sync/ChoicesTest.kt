package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.IssueView
import io.github.bitdan.alula.protocol.PermissionMode
import io.github.bitdan.alula.protocol.Project
import io.github.bitdan.alula.protocol.Question
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.decodeAccess
import io.github.bitdan.alula.protocol.decodeStartOptions
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The pure rules in protocol/behavior/choices.json. */
class ChoicesTest {
    private val cases = readBehavior("choices").fields()

    private fun casesOf(name: String) = cases[name].list().map { it.list() }

    private fun question(value: JsonElement) = Question("", "", emptyList(), value.fields()["multi"].flag(), other = true)

    @Test
    fun answersQuestions() {
        for ((question, before, option, after) in casesOf("options")) {
            assertEquals(questionAnswer(after), toggleOption(questionAnswer(before), option.count().toInt(), question(question)))
        }
        for ((question, before, text, after) in casesOf("written")) {
            assertEquals(questionAnswer(after), writeAnswer(questionAnswer(before), text.text(), question(question)))
        }
        for ((answer, isAnswered) in casesOf("answered")) assertEquals(isAnswered.flag(), questionAnswer(answer).isAnswered)
    }

    @Test
    fun putsQuotesFirst() = casesOf("messages").forEach { (quotes, text, message) ->
        assertEquals(message.text(), composeMessage(quotes.list().map { it.text() }, text.text()))
    }

    @Test
    fun knowsWhatIsAllowed() = casesOf("allowed").forEach { (access, isFullAuto, isAllowed) ->
        assertEquals(isAllowed.flag(), mayUse(PermissionMode("m", "M", isFullAuto.flag()), decodeAccess(access)))
    }

    @Test
    fun namesFolders() = casesOf("folders").forEach { (path, name) -> assertEquals(name.text(), folderName(path.text())) }

    @Test
    fun choosesFirst() {
        val options = decodeStartOptions(cases["start_options"])
        for (case in cases["first"].list().map { it.fields() }) {
            val start = case["start"].fields()
            val project = start["project"]?.fields()?.let { Project(it["path"].text(), it["name"].text()) }
            val choice = checkNotNull(
                firstChoice(options, NewChatStart(project, start["folder"].textOrNull(), start["agent"].textOrNull()), decodeAccess(case["access"])),
            )
            val actual = mapOf(
                "project" to choice.project?.path, "agent" to choice.agent, "model" to choice.model, "effort" to choice.effort, "mode" to choice.mode,
            )
            for ((what, expected) in case["choice"].fields()) assertEquals(what, expected.textOrNull(), actual[what])
        }
        assertNull(firstChoice(options.copy(agents = emptyList()), NewChatStart(), decodeAccess(null)))
    }

    @Test
    fun knowsWhenOneIssueIsMeant() = casesOf("issue_names").forEach { (typed, isOne) -> assertEquals(typed.text(), isOne.flag(), namesIssue(typed.text())) }

    @Test
    fun startsFromAnIssue() {
        val issue = IssueView("m", "li/app", 7, "", "", "li", true, "", 0, "", "agent/issue-7")
        for (case in cases["issue_starts"].list().map { it.fields() }) {
            var chat = NewChat(Project("F:/a", "a"), "claude", null, null, null, issue = issue, branch = case["branch"].text())
            case["project"].textOrNull()?.let { chat = chat.withProject(Project(it, it)) }
            val start = checkNotNull(chat.start(case["text"].text()))
            val expected = case["start"].fields()
            assertEquals(expected["text"].text(), start.text)
            assertEquals(expected["worktree"].flag(), start.worktree)
            assertEquals(expected["mark"].textOrNull(), start.issue?.mark)
            assertEquals(expected["branch"].textOrNull(), start.issue?.branch)
        }
    }

    @Test
    fun keepsTheEffortIfItCan() {
        val options = decodeStartOptions(cases["start_options"])
        val choice = NewChat(null, "claude", "opus", "high", null)
        for ((model, effort) in casesOf("models")) assertEquals(effort.textOrNull(), choice.withModel(model.text(), options).effort)
    }
}
