package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.CheckState
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryKind
import io.github.bitdan.alula.protocol.PullDetail

// What there is to know before a session is finished.

/** A pull request as the user wants it. [mark] is that of what was looked at. */
public data class PullOrder(val mark: String, val title: String, val body: String, val base: String, val isDraft: Boolean)

/** A question that comes back goes in front of what was begun. */
public fun joinDraft(question: String, text: String): String = if (text.isBlank()) question else "$question\n\n$text"

/** How many questions go when the conversation goes back to before [id]. */
public fun questionsFrom(entries: List<Entry>, id: String): Int = entries.dropWhile { it.id != id }.count { it.kind == EntryKind.User }

public val PullDetail.hasFailed: Boolean get() = checks.any { it.state == CheckState.Failed }

public val PullDetail.hasWishes: Boolean get() = reviews.any { it.asks }

private val SafePage = Regex("""https://[A-Za-z0-9.-]+(/[^\s\\@]*)?""")

/** The site that the address of a check leads to. Null when it is not to be opened. */
public fun siteOf(url: String): String? = if (SafePage.matches(url)) url.removePrefix("https://").substringBefore('/') else null
