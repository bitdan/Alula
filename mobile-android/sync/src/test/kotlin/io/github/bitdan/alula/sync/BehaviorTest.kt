package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.list
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** The rules in protocol/behavior, step by step. The iOS app is tested against the same files. */
@RunWith(Parameterized::class)
class BehaviorTest(@Suppress("unused") private val name: String, private val script: Script) {
    @Test
    fun behaves() = script.run()

    companion object {
        @JvmStatic
        @Parameterized.Parameters(name = "{0}")
        fun scripts(): List<Array<Any>> = listOf("connection", "messages", "sessions", "actions", "finish", "images", "notices")
            .flatMap { readBehavior(it).list() }
            .map(::Script)
            .map { arrayOf(it.name, it) }
    }
}
