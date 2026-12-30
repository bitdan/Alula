use super::*;

fn at(s: &str) -> Minute {
    Minute::parse(s).unwrap()
}
fn plan(dir: &std::path::Path) -> Plan {
    Plan {
        name: String::new(),
        prompt: "检查工作区".into(),
        project: dir.into(),
        backend: Backend::Claude,
        mode: "default".into(),
        repeat: Repeat::Daily,
        time: 540,
    }
}
#[test]
fn local_dates_and_recurrence() {
    assert_eq!(
        Date::parse("2024-02-28").unwrap().tomorrow().to_string(),
        "2024-02-29"
    );
    assert!(Date::parse("2100-02-29").is_none());
    assert!(Date::parse("2026-13-01").is_none());
    assert!(parse_time("24:00").is_none());
    assert!(parse_time("08:60").is_none());
    let friday = at("2026-12-25 09:00");
    assert_eq!(friday.date.weekday(), 5);
    assert_eq!(
        Repeat::Weekdays.next(540, friday),
        Some(at("2026-12-28 09:00"))
    );
    assert_eq!(
        Repeat::Weekly(5).next(540, friday),
        Some(at("2027-01-01 09:00"))
    );
    assert_eq!(Repeat::Once(friday.date).next(540, friday), None);
    assert_eq!(
        Repeat::Daily.next(541, friday),
        Some(at("2026-12-25 09:01"))
    );
    assert!(Minute::now().is_some());
}
#[test]
fn reserves_once_even_after_crash_or_clock_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Schedule::load(dir.path().into());
    let mut s = open().unwrap();
    assert!(open().is_none());
    s.save(None, plan(dir.path()), at("2026-12-25 08:59"))
        .unwrap();
    let now = at("2026-12-25 09:00");
    assert_eq!(s.reserve(now).unwrap().len(), 1);
    assert!(s.reserve(now).unwrap().is_empty());
    assert_eq!(s.run_now(1), Err(Error::Busy));
    drop(s);
    let mut s = open().unwrap();
    assert_eq!(s.tasks[0].runs[0].outcome, Outcome::Interrupted);
    assert!(s.reserve(now).unwrap().is_empty());
    assert!(s.reserve(at("2026-12-24 09:00")).unwrap().is_empty());
    assert!(s.reserve(at("2026-12-27 10:10")).unwrap().is_empty());
    assert_eq!(s.tasks[0].runs[0].outcome, Outcome::Missed);
    assert_eq!(s.reserve(at("2026-12-29 09:00")).unwrap().len(), 1);
    assert_eq!(s.tasks[0].runs[1].at, at("2026-12-28 09:00"));
    assert_eq!(s.tasks[0].runs[1].outcome, Outcome::Missed);
    assert!(s.reserve(at("2026-12-30 09:00")).unwrap().is_empty());
    assert_eq!(s.tasks[0].runs[0].outcome, Outcome::Busy);
}
#[test]
fn manual_and_paused_and_one_shot() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Schedule::load(dir.path().into()).unwrap();
    let now = at("2026-12-25 08:00");
    let mut p = plan(dir.path());
    p.repeat = Repeat::Once(now.date);
    s.save(None, p.clone(), now).unwrap();
    s.pause(1, true, now).unwrap();
    assert!(!s.pending());
    s.run_now(1).unwrap();
    assert_eq!(s.run_now(1), Err(Error::Busy));
    assert_eq!(s.reserve(now).unwrap().len(), 1);
    assert!(s.tasks[0].paused);
    s.tasks[0].runs[0].outcome = Outcome::Done;
    s.pause(1, false, now).unwrap();
    assert_eq!(s.reserve(at("2026-12-25 09:00")).unwrap().len(), 1);
    assert!(!s.pending());
    s.delete(1).unwrap();
    assert!(s.tasks.is_empty());
    p.mode = "unknown".into();
    assert_eq!(s.save(None, p, now), Err(Error::Invalid));
}
#[test]
fn cannot_run_if_reservation_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Schedule::load(dir.path().into()).unwrap();
    s.save(None, plan(dir.path()), at("2026-12-25 08:00"))
        .unwrap();
    let due = at("2026-12-25 09:00");
    s.store = None;
    s.run_now(1).unwrap();
    assert_eq!(s.reserve(due), Err(Error::Storage));
    assert!(s.write_failed());
    assert!(!s.tasks[0].manual);
    assert_eq!(s.tasks[0].next, Some(due));
    assert!(s.tasks[0].runs.is_empty());
    std::fs::write(dir.path().join("tasks.json"), r#"{"version":"2"}"#).unwrap();
    assert!(Schedule::load(dir.path().into()).is_none());
}

#[test]
fn first_run_outcome_survives_reading_and_follow_up() {
    use alula_agent::chat::Event;
    let mut session = crate::host::blank();
    session.scheduled = Some(Outcome::Running);
    session.apply(Event::TurnDone {
        status: "failed".into(),
        error: None,
    });
    session.unseen = None;
    session.apply(Event::TurnStarted);
    session.apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    assert_eq!(session.scheduled, Some(Outcome::Failed));
}

#[test]
fn task_history_survives_restart_and_archive_is_independent_of_pause() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Schedule::load(dir.path().into()).unwrap();
    let mut s = open();
    let now = at("2026-12-25 08:59");
    s.save(None, plan(dir.path()), now).unwrap();
    s.archive(1, true).unwrap();
    assert_eq!(s.reserve(at("2026-12-25 09:00")).unwrap().len(), 1);
    for n in 1..=12 {
        if n > 1 {
            s.run_now(1).unwrap();
            assert_eq!(s.reserve(at("2026-12-25 09:00")).unwrap().len(), 1);
        }
        let run = &mut s.tasks[0].runs[0];
        run.record = Some(format!("record-{n}"));
        run.outcome = Outcome::Done;
    }
    s.pause(1, true, now).unwrap();
    drop(s);
    let mut s = open();
    let task = &s.tasks()[0];
    assert!(task.archived && task.paused);
    assert_eq!(task.recent().count(), 10);
    assert_eq!(task.run(1).unwrap().record.as_deref(), Some("record-1"));
    assert_eq!(task.run(12).unwrap().record.as_deref(), Some("record-12"));
    assert!(task.run(0).is_none() && task.run(13).is_none());
    s.archive(1, false).unwrap();
    assert!(s.tasks()[0].paused);
    assert_eq!(s.tasks()[0].plan.project, dir.path());
}
