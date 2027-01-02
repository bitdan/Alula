package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.AgentOptions
import io.github.bitdan.alula.protocol.IssueView
import io.github.bitdan.alula.protocol.PermissionMode
import io.github.bitdan.alula.protocol.Project
import io.github.bitdan.alula.protocol.Question
import io.github.bitdan.alula.protocol.QuestionAnswer
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.protocol.StartIssue
import io.github.bitdan.alula.protocol.StartOptions

// What the user may choose, and what a choice means for the others.

public fun mayUse(mode: PermissionMode, access: Access): Boolean =
    access == Access.FullAuto || (access == Access.Operate && !mode.fullAuto)

/** Where a new chat starts from: the session it was opened from, or nothing. */
public data class NewChatStart(
    val project: Project? = null,
    val agent: String? = null,
)

public data class ChatDefaults(val agent: String, val model: String?, val effort: String?, val mode: String?)

/** What a new chat will be. What is null is as usual on the computer. */
public data class NewChat(
    val project: Project?,
    val agent: String,
    val model: String?,
    val effort: String?,
    val mode: String?,
    val isWorktree: Boolean = false,
    /** What it is about. Always done in a new worktree. */
    val issue: IssueView? = null,
    /** The branch for the [issue]. Blank is what the computer proposed. */
    val branch: String = "",
    val reuse: LocalSession? = null,
) {
    /** Another agent has other models and modes. */
    public fun with(agent: AgentOptions, access: Access): NewChat {
        val usual = agent.modes.find { it.id == agent.mode }
        // What is usual on the computer may be more than this device is allowed.
        val mode = usual?.takeIf { mayUse(it, access) } ?: agent.modes.find { mayUse(it, access) }
        return copy(agent = agent.id, model = agent.options.model, effort = agent.options.effort, mode = mode?.id)
    }

    /** Keeps the effort when the other model has it too. */
    public fun withModel(id: String, options: StartOptions): NewChat {
        val efforts = options.agents.find { it.id == agent }?.options?.models?.find { it.id == id }?.efforts.orEmpty()
        return copy(model = id, effort = effort?.takeIf { known -> efforts.any { it.id == known } })
    }

    /** An issue belongs to its project. */
    public fun withProject(next: Project): NewChat = if (next.path == project?.path) copy(project = next) else copy(project = next, issue = null, reuse = null)

    public fun trees(options: StartOptions?, sessions: List<LocalSession>): List<LocalSession> {
        val path = project?.path ?: return emptyList()
        if (options?.canReuse != true || issue != null) return emptyList()
        val candidates = sessions.filter { !it.isGone && it.session.project?.path == path && !it.session.branch.isNullOrBlank() }
        val busy = candidates.filter { local ->
            val session = local.session
            session.background || session.state == SessionState.Running || session.state == SessionState.Asking || session.state == SessionState.Preparing
        }.mapTo(HashSet()) { it.session.branch }
        val available = candidates.filterNot { it.session.branch in busy }
        // Activity can reorder sessions sharing a branch. Keep the selected source first.
        val selected = available.find { it.key == reuse?.key }
        return (listOfNotNull(selected) + available).distinctBy { it.session.branch }
    }

    public fun validPlace(trees: List<LocalSession>): Boolean = reuse == null || trees.any {
        it.key == reuse.key && it.session.id == reuse.session.id && it.session.branch == reuse.session.branch
    }

    /** Null without a project. */
    public fun start(text: String): RemoteOperation.SessionStart? =
        project?.let {
            RemoteOperation.SessionStart(
                it.path, agent, text, model, effort, mode, worktree = issue != null || (isWorktree && reuse == null),
                issue = startIssue, reuse = reuse?.session?.id?.takeIf { issue == null },
            )
        }

    private val startIssue get() = issue?.let { StartIssue(it.mark, branch.trim().ifEmpty { it.branch }) }
}

/** Null when no agent is installed. */
public fun firstChoice(options: StartOptions, start: NewChatStart, access: Access, last: ChatDefaults? = null): NewChat? {
    val project = start.project ?: options.projects.firstOrNull()
    val installed = options.agents.filterNot { it.isMissing }
    val agent = installed.find { it.id == start.agent } ?: installed.find { it.id == last?.agent }
        ?: installed.find { it.id == options.agent } ?: installed.firstOrNull() ?: return null
    val usual = NewChat(project, agent.id, null, null, null).with(agent, access)
    if (last == null || last.agent != agent.id) return usual
    val mode = agent.modes.find { it.id == last.mode && mayUse(it, access) }
    val choice = usual.copy(mode = mode?.id ?: usual.mode)
    val model = agent.options.models.find { it.id == last.model } ?: return choice
    val effort = last.effort?.takeIf { id -> model.efforts.any { it.id == id } }
    return choice.copy(model = model.id, effort = effort)
}

private val ISSUE_NAME = Regex("""([^\s/#]+/[^\s/#]+)?#?[1-9][0-9]*""")

/** Whether somebody means one issue, and does not look for words. The computer decides which one. */
public fun namesIssue(typed: String): Boolean {
    val name = typed.trim()
    return name.startsWith("https://github.com/") || ISSUE_NAME.matches(name)
}

public fun folderName(path: String): String = path.split('/', '\\').lastOrNull { it.isNotEmpty() } ?: path

public fun toggleOption(answer: QuestionAnswer, option: Int, question: Question): QuestionAnswer = when {
    option in answer.options -> answer.copy(options = answer.options - option)
    question.multi -> answer.copy(options = (answer.options + option).sorted())
    // With one choice only, an own answer and an option exclude each other.
    else -> QuestionAnswer(listOf(option), "")
}

public fun writeAnswer(answer: QuestionAnswer, text: String, question: Question): QuestionAnswer =
    QuestionAnswer(if (question.multi || text.isBlank()) answer.options else emptyList(), text)

public val QuestionAnswer.isAnswered: Boolean get() = options.isNotEmpty() || text.isNotBlank()

/** Quotes first, each marked the way Markdown does. */
public fun composeMessage(quotes: List<String>, text: String): String {
    val quoted = quotes.map { quote -> quote.split('\n').joinToString("\n") { "> $it" } }
    return (quoted + text.trim()).filter { it.isNotEmpty() }.joinToString("\n\n")
}
