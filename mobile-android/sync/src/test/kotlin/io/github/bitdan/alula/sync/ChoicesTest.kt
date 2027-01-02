package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.IssueView
import io.github.bitdan.alula.protocol.PermissionMode
import io.github.bitdan.alula.protocol.Project
import io.github.bitdan.alula.protocol.Question
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.decodeAccess
import io.github.bitdan.alula.protocol.decodeSession
import io.github.bitdan.alula.protocol.decodeStartOptions
import io.github.bitdan.alula.protocol.encodeRequest
import kotlinx.serialization.json.Json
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
    fun restoresAvailableDefaults() {
        val options = decodeStartOptions(cases["start_options"])
        val last = ChatDefaults("claude", "haiku", "high", "full")
        val chat = checkNotNull(firstChoice(options, NewChatStart(), Access.FullAuto, last))
        assertEquals("haiku", chat.model)
        assertNull(chat.effort)
        assertEquals("full", chat.mode)
        assertEquals("default", firstChoice(options, NewChatStart(), Access.Operate, last)?.mode)
        assertEquals("codex", firstChoice(options, NewChatStart(agent = "codex"), Access.FullAuto, last)?.agent)
        val stale = last.copy(model = "gone", mode = "default")
        assertEquals(chat.copy(model = "opus", effort = "high", mode = "default"), firstChoice(options, NewChatStart(), Access.FullAuto, stale))
    }

    @Test
    fun choosesFirst() {
        val options = decodeStartOptions(cases["start_options"])
        for (case in cases["first"].list().map { it.fields() }) {
            val start = case["start"].fields()
            val project = start["project"]?.fields()?.let { Project(it["path"].text(), it["name"].text()) }
            val choice = checkNotNull(
                firstChoice(options, NewChatStart(project, start["agent"].textOrNull()), decodeAccess(case["access"])),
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
    fun reusesOnlyCurrentProjectTrees() {
        val project = Project("F:/a", "a")
        val session = decodeSession(null).copy(project = project, id = "s7", branch = "feature")
        val tree = LocalSession("stable", session)
        val other = Project("F:/b", "b")
        val all = listOf(tree.copy(isGone = true), tree.copy(session = session.copy(project = other)), tree, tree.copy(key = "another"))
        val options = decodeStartOptions(Json.parseToJsonElement("""{"reuse":true}"""))
        val chat = NewChat(project, "codex", null, null, null, reuse = tree)
        assertEquals(emptyList<LocalSession>(), chat.trees(decodeStartOptions(null), all))
        assertEquals(listOf(tree), chat.trees(options, all))
        val busy = LocalSession("busy", session.copy(background = true))
        assertEquals(emptyList<LocalSession>(), chat.trees(options, all + busy))
        assertEquals(listOf(tree), chat.trees(options, all.reversed()))
        assertEquals(false, chat.validPlace(listOf(tree.copy(session = session.copy(id = "s8")))))
        assertNull(chat.withProject(other).reuse)
        val operation = requireNotNull(chat.start("go")).copy(images = listOf("picture"))
        val args = Json.parseToJsonElement(encodeRequest("1", operation).decodeToString()).fields()["args"].fields()
        assertEquals("s7", args["reuse"].text())
        assertEquals(project.path, args["project"].text())
        assertNull(args["worktree"])
        assertNull(args["issue"])
    }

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
