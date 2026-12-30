package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.protocol.TransferState

internal const val PREVIEW_START = 32L * 1024

internal fun isPreviewPhoto(name: String): Boolean =
    name.endsWith(".jpg", true) || name.endsWith(".jpeg", true)

/** A private prefix for display only. Double the input between attempts, up to 2 MiB. */
public class PartialPhoto internal constructor(public val path: String, public val count: Int)

public val TransferRecord.partialPhoto: PartialPhoto?
    get() {
        if (item.asFile) return null
        val path = part ?: return null
        if (state != TransferState.Moving && state != TransferState.Waiting) return null
        val file = item.content as? TransferContent.File ?: return null
        val available = minOf(item.have, file.size)
        if (available < PREVIEW_START) return null
        val count = Integer.highestOneBit(minOf(available, 2L * 1024 * 1024).toInt())
        return PartialPhoto(path, count)
    }
