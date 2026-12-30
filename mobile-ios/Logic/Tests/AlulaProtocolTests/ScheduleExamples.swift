@testable import AlulaProtocol

enum ScheduleExamples {
    private static let plan: SchedulePlan = {
        var p = SchedulePlan()
        p.name = "check"
        p.prompt = "inspect"
        p.project = "/tmp/demo"
        p.recurrence = "weekly:3"
        return p
    }()

    static let requests: [String: RemoteOperation] = ["新建定时任务": .schedule(action: "create", id: nil, plan: plan)]

    static func answers() -> [String: DecodingTests.Check] {
        let run = ScheduleRun(at: "2026-12-30 09:00", zone: "UTC", outcome: "Asking", session: "s1")
        let task = ScheduleTask(id: "1", plan: plan, paused: false, archived: false, next: "", runs: [run])
        return ["定时任务等待审批": DecodingTests.answer(Schedules(zone: "UTC", tasks: [task]), decodeSchedules)]
    }
}
