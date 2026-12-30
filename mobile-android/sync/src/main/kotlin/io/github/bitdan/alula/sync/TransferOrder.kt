package io.github.bitdan.alula.sync

// Stable ordering keeps unacknowledged sends in FIFO order.
internal val transferOrder: Comparator<TransferRecord> = compareBy { it.item.seq ?: Long.MAX_VALUE }
