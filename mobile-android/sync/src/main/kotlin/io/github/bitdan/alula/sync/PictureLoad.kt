package io.github.bitdan.alula.sync

/** A viewer may join a download that another page started. */
internal class PictureLoad {
    private val observers = mutableListOf<(Int) -> Unit>()
    private val results = mutableListOf<(PictureResult) -> Unit>()
    private var latest: Int? = null

    fun join(progress: ((Int) -> Unit)?, result: (PictureResult) -> Unit) {
        results += result
        if (progress != null) {
            observers += progress
            latest?.let(progress)
        }
    }

    fun report(percent: Int) {
        latest = percent
        observers.toList().forEach { it(percent) }
    }

    fun finish(result: PictureResult) = results.forEach { it(result) }
}
