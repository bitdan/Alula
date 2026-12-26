package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.SessionProgress
import io.github.bitdan.alula.protocol.StepState
import io.github.bitdan.alula.protocol.TaskState

// What to make of the progress of a session. The cases are in protocol/behavior/progress.json.

/** How many of all: the steps that are done, or what still runs. */
public data class PartOf(val part: Int, val all: Int)

/** What there is to see, for the strip above the text box. Null where there is nothing. */
public data class ProgressCounts(val plan: PartOf?, val agents: PartOf?, val tasks: PartOf?) {
    val isEmpty: Boolean get() = plan == null && agents == null && tasks == null
}

public fun countProgress(progress: SessionProgress?): ProgressCounts {
    fun <T> List<T>?.part(isPart: (T) -> Boolean): PartOf? = if (isNullOrEmpty()) null else PartOf(count(isPart), size)
    return ProgressCounts(
        plan = progress?.plan.part { it.state == StepState.Done },
        agents = progress?.agents.part { it.state == TaskState.Running },
        tasks = progress?.tasks.part { it.state == TaskState.Running },
    )
}

/** Seconds that something has run, or took. The clocks of the two devices may differ a little. */
public fun secondsOf(since: Long, took: Long?, now: Long): Long = maxOf(1, (took ?: (now - since)) / 1000)

private val PullPage = Regex("""https://github\.com/[A-Za-z0-9_][A-Za-z0-9_-]*/(?!\.{1,2}/)[A-Za-z0-9._-]+/pull/[1-9][0-9]{0,17}""")

/** Whether this is the page of a pull request. Nothing else that a computer calls one is opened. */
public fun isPullPage(url: String): Boolean = PullPage.matches(url)
