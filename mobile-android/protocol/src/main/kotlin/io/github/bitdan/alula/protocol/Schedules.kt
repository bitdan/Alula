package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement

public data class SchedulePlan(
    val name: String = "",
    val prompt: String = "",
    val project: String = "",
    val agent: String = "Claude",
    val mode: String = "default",
    val model: String = "",
    val effort: String = "",
    val time: String = "09:00",
    val repeat: String = "daily",
) {
    override fun toString(): String = "SchedulePlan(..)"
}

public data class ScheduleRun(val at: String, val zone: String, val outcome: String, val session: String)
public data class ScheduleTask(
    val id: String, val plan: SchedulePlan, val paused: Boolean, val archived: Boolean,
    val next: String, val runs: List<ScheduleRun>,
)
public data class Schedules(val zone: String, val tasks: List<ScheduleTask>)

public fun decodeSchedules(data: JsonElement?): Schedules {
    val root = data.fields()
    return Schedules(root["zone"].text(), root["tasks"].list().map { task ->
        val row = task.fields()
        val plan = SchedulePlan(
            name = row["name"].text(),
            prompt = row["prompt"].text(),
            project = row["project"].text(),
            agent = row["agent"].text(),
            mode = row["mode"].text(),
            model = row["model"].text(),
            effort = row["effort"].text(),
            time = row["time"].text(),
            repeat = row["repeat"].text(),
        )
        ScheduleTask(row["id"].text(), plan, row["paused"].flag(), row["archived"].flag(), row["next"].text(),
            row["runs"].list().map { run ->
                val r = run.fields()
                ScheduleRun(r["at"].text(), r["zone"].text(), r["outcome"].text(), r["session"].text())
            })
    })
}
