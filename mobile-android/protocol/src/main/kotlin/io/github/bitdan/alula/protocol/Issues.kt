package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement

// Starting from an issue on GitHub. What it says was written by other people, and is only ever text.

public data class IssueRow(
    val number: Long,
    val title: String,
    val labels: List<String>,
    /** Unix milliseconds of the last change. Null when the computer does not know. */
    val at: Long?,
)

/** The open issues of [repo], one of the [repos] of a project. */
public data class IssueList(
    val repos: List<String>,
    val repo: String,
    val issues: List<IssueRow>,
    val more: Boolean,
    /** Why there are none. Another repository may still have some. */
    val stop: Stop? = null,
)

/** One issue as it goes to the agent. [mark] names what was seen, so that nothing else is sent. */
public data class IssueView(
    val mark: String,
    val repo: String,
    val number: Long,
    val url: String,
    val title: String,
    val author: String,
    val isOpen: Boolean,
    val text: String,
    /** How many comments are left out. */
    val comments: Long,
    /** What the user might ask for. */
    val ask: String,
    /** A name for the new branch. */
    val branch: String,
) {
    public val name: String get() = "$repo#$number"
}

/** The issue of a new session: what was seen, and the branch to work on. */
public data class StartIssue(val mark: String, val branch: String)

/** The answer to `issue.list`, unless there is a [decodeIssuesStop]. */
public fun decodeIssues(data: JsonElement?): IssueList {
    val list = data.fields()
    return IssueList(
        repos = list["repos"].list().map { it.text() },
        repo = list["repo"].text(),
        issues = list["issues"].list().map { value ->
            val issue = value.fields()
            IssueRow(issue["number"].count(), issue["title"].text(), issue["labels"].list().map { it.text() }, issue["at"].numberOrNull())
        },
        more = list["more"].flag(),
        stop = decodeStop(data),
    )
}

/** Null when it is known which repositories there are. */
public fun decodeIssuesStop(data: JsonElement?): Stop? = if (data.fields()["repos"].list().isEmpty()) decodeStop(data) else null

/** The answer to `issue.get`, unless there is a [decodeStop]. */
public fun decodeIssue(data: JsonElement?): IssueView {
    val issue = data.fields()
    return IssueView(
        mark = issue["mark"].text(),
        repo = issue["repo"].text(),
        number = issue["number"].count(),
        url = issue["url"].text(),
        title = issue["title"].text(),
        author = issue["author"].text(),
        isOpen = issue["state"].text() != "closed",
        text = issue["text"].text(),
        comments = issue["comments"].count(),
        ask = issue["ask"].text(),
        branch = issue["branch"].text(),
    )
}
