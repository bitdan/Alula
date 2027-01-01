mod history;
use super::*;

pub(super) fn at(s: &str) -> Minute {
    Minute::parse(s).unwrap()
}
pub(super) fn plan(dir: &std::path::Path) -> Plan {
    Plan {
        name: String::new(),
        prompt: "检查工作区".into(),
        project: dir.into(),
        backend: Backend::Claude,
        mode: "default".into(),
        model: None,
        effort: None,
        repeat: Repeat::Daily,
        time: 540,
    }
}
#[test]
fn batch_archive_is_atomic_and_preserves_pause() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Schedule::load(dir.path().to_owned()).unwrap();
    let now = at("2026-12-25 08:00");
    for _ in 0..3 {
        s.save(None, plan(dir.path()), now).unwrap();
    }
    s.pause(2, true, now).unwrap();
    assert!(s.archive_many(&[1, 99], true).is_err());
    assert!(s.tasks().iter().all(|t| !t.archived));
    s.archive_many(&[1, 2], true).unwrap();
    drop(s);
    let mut s = Schedule::load(dir.path().to_owned()).unwrap();
    for t in s.tasks() {
        assert_eq!(t.archived, t.id != 3);
        assert_eq!(t.next.is_none(), t.id == 2);
    }
    s.archive_many(&[1, 2], false).unwrap();
    assert!(
        s.tasks()
            .iter()
            .all(|t| !t.archived && t.paused == (t.id == 2))
    );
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
    std::fs::write(dir.path().join("tasks.json"), r#"{"version":"3"}"#).unwrap();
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

#[test]
fn changing_zone_preserves_clock_pause_and_run_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Schedule::load(dir.path().into()).unwrap();
    let mut s = open();
    let now = at("2026-12-25 08:30");
    let mut p = plan(dir.path());
    p.model = Some("test-model".into());
    p.effort = Some("high".into());
    s.save(None, p.clone(), now).unwrap();
    s.save(None, p.clone(), now).unwrap();
    s.pause(2, true, now).unwrap();
    s.run_now(2).unwrap();
    assert_eq!(s.reserve(now).unwrap(), vec![(2, p.clone())]);
    s.tasks[1].runs[0].outcome = Outcome::Done;
    let stamp = "2026-12-25T00:30:00Z".parse().unwrap();
    s.switch_zone("Asia/Tokyo", stamp).unwrap();
    assert_eq!(s.tasks[0].next, Some(at("2026-12-26 09:00")));
    assert_eq!(
        s.reserve(at("2026-12-26 09:00")).unwrap(),
        vec![(1, p.clone())]
    );
    drop(s);
    let mut s = open();
    assert_eq!(s.zone.name(), Some("Asia/Tokyo"));
    assert_eq!(s.tasks[0].plan, p);
    assert!(s.tasks[1].paused && s.tasks[1].next.is_none());
    let manual = &s.tasks[1].runs[0];
    assert_eq!(manual.manual, Some(true));
    assert_eq!(manual.zone.as_deref(), Some("Asia/Shanghai · UTC+08:00"));
    let auto = &s.tasks[0].runs[0];
    assert_eq!(auto.manual, Some(false));
    assert_eq!(auto.zone.as_deref(), Some("Asia/Tokyo · UTC+09:00"));
    assert_eq!(s.set_zone("Invalid/Nowhere"), Err(Error::Invalid));
    s.store = None;
    assert_eq!(s.switch_zone("UTC", stamp), Err(Error::Storage));
    assert_eq!(s.zone.name(), Some("Asia/Tokyo"));
}

#[test]
fn repeated_fall_hour_only_fires_once_and_keeps_both_offsets() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Schedule::load(dir.path().into()).unwrap();
    let first = "2026-11-01T05:30Z".parse().unwrap();
    let second = "2026-11-01T06:30Z".parse().unwrap();
    s.switch_zone("America/New_York", first).unwrap();
    let mut p = plan(dir.path());
    p.time = 90;
    s.save(None, p, at("2026-11-01 00:30")).unwrap();
    let minute = s.zone.minute(first).unwrap();
    assert_eq!(minute, s.zone.minute(second).unwrap());
    assert_eq!(s.reserve_at(minute, first).unwrap().len(), 1);
    s.tasks[0].runs[0].outcome = Outcome::Done;
    assert!(s.reserve_at(minute, second).unwrap().is_empty());
    s.run_now(1).unwrap();
    assert_eq!(s.reserve_at(minute, second).unwrap().len(), 1);
    assert_eq!(
        s.tasks[0].runs[1].zone.as_deref(),
        Some("America/New_York · UTC-04:00")
    );
    assert_eq!(
        s.tasks[0].runs[0].zone.as_deref(),
        Some("America/New_York · UTC-05:00")
    );
    assert!(
        zones()
            .iter()
            .any(|(id, title)| id == "Asia/Kathmandu" && title.ends_with("UTC+05:45"))
    );
}

#[test]
fn retry_uses_original_prompt_after_edit_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Schedule::load(dir.path().into()).unwrap();
    let mut s = open();
    let now = at("2026-12-25 08:00");
    let mut p = plan(dir.path());
    s.save(None, p.clone(), now).unwrap();
    s.run_now(1).unwrap();
    s.reserve(now).unwrap();
    s.tasks[0].runs[0].outcome = Outcome::Failed;
    p.prompt = "changed".into();
    s.save(Some(1), p.clone(), now).unwrap();
    drop(s);
    let mut s = open();
    s.retry_run(1, 1).unwrap();
    assert_eq!(s.reserve(now).unwrap()[0].1.prompt, plan(dir.path()).prompt);
    assert_eq!(s.tasks[0].plan, p);
    assert_eq!(s.tasks[0].run(2).unwrap().manual, Some(true));
}
