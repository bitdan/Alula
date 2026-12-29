package io.github.bitdan.alula.sync

// Legacy history first, then the computer's sequence, then local sends in saved FIFO order.
// Equal local keys rely on stable sorting and insertion after existing equals.
private val TransferRecord.order: Long get() = item.seq ?: if (isKnown) 0L else Long.MAX_VALUE

internal val transferOrder: Comparator<TransferRecord> = Comparator { left, right ->
    val order = left.order.compareTo(right.order)
    when {
        order != 0 -> order
        left.order == Long.MAX_VALUE -> 0
        left.order == 0L && left.item.at != right.item.at -> left.item.at.compareTo(right.item.at)
        else -> compareIds(left.id, right.id)
    }
}

// String.compareTo compares UTF-16 code units, which disagree with UTF-8 for supplementary characters.
private fun compareIds(left: String, right: String): Int {
    if (left == right) return 0
    val a = left.encodeToByteArray()
    val b = right.encodeToByteArray()
    for (i in 0 until minOf(a.size, b.size)) {
        if (a[i] != b[i]) return a[i].toUByte().compareTo(b[i].toUByte())
    }
    return a.size.compareTo(b.size)
}
