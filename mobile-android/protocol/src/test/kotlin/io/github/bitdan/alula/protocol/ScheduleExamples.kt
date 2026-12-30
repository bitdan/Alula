package io.github.bitdan.alula.protocol

internal object ScheduleExamples {
    private val plan = SchedulePlan("check", "inspect", "/tmp/demo", repeat = "weekly:3")
    private val run = ScheduleRun("2026-12-30 09:00", "UTC", "Asking", "s1")
    private val task = ScheduleTask("1", plan, false, false, "", listOf(run))
    val requests: Map<String, RemoteOperation> = mapOf("新建定时任务" to RemoteOperation.Schedule("create", null, plan))
    val answers: Map<String, Answer<*>> = mapOf("定时任务等待审批" to Answer(Schedules("UTC", listOf(task)), ::decodeSchedules))
}
