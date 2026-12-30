use super::*;
use std::fs;
use winc_config::Json;

fn legacy(dir: &std::path::Path, n: usize) -> String {
    let runs = (1..=n).rev().map(|i| {
        let state = if i == 1 { "failed" } else { "done" };
        format!(r#"{{"at":"2026-12-25 08:00","agent":"claude","record":"session-{i}","state":"{state}"}}"#)
    }).collect::<Vec<_>>().join(",");
    let project = Json::String(dir.display().to_string()).compact();
    format!(
        r#"{{"version":"1","serial":"7","tasks":[{{
        "id":"7","name":"task","prompt":"old","project":{project},"agent":"claude",
        "mode":"default","repeat":"daily","time":"540","paused":true,
        "next":null,"last":null,"runs":[{runs}]
    }}]}}"#
    )
}

#[test]
fn migration_retries_after_a_partial_write_and_preserves_ordinals() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Schedule::load(dir.path().into());
    let index = dir.path().join("tasks.json");
    let first = dir.path().join("runs-7-1.json");
    let second = dir.path().join("runs-7-11.json");
    let old = legacy(dir.path(), 23);
    fs::write(&index, &old).unwrap();
    fs::create_dir(&second).unwrap();
    assert!(open().is_none());
    assert_eq!(fs::read_to_string(&index).unwrap(), old);
    assert!(first.is_file());
    fs::remove_dir(&second).unwrap();
    drop(open().unwrap());
    let data = Json::parse(&fs::read_to_string(&index).unwrap()).unwrap();
    assert_eq!(data.get("version").unwrap().as_str(), Some("2"));
    let item = &data.get("tasks").unwrap().as_array().unwrap()[0];
    assert_eq!(item.get("sealed").unwrap().as_str(), Some("20"));
    assert_eq!(item.get("runs").unwrap().as_array().unwrap().len(), 3);
    let mut s = open().unwrap();
    let task = &s.tasks()[0];
    assert!(task.paused && !task.archived);
    for n in 1..=23 {
        let run = task.run(n).unwrap();
        assert_eq!(run.record.as_ref().unwrap(), &format!("session-{n}"));
        assert!(run.zone.is_none() && run.manual.is_none());
    }
    // 在磁盘上给第一段加空白，验证常规保存没有重写它。
    let original = format!("{}\n", fs::read_to_string(&first).unwrap());
    fs::write(&first, &original).unwrap();
    s.retry_run(7, 1).unwrap();
    let now = at("2026-12-25 08:01");
    assert_eq!(s.reserve(now).unwrap()[0].1.prompt, "old");
    s.archive(7, true).unwrap();
    assert_eq!(fs::read_to_string(&first).unwrap(), original);
    drop(s);
    let mut s = open().unwrap();
    assert_eq!(s.tasks()[0].run(24).unwrap().outcome, Outcome::Interrupted);
    assert!(s.tasks()[0].archived);
    s.delete(7).unwrap();
    assert!(!first.exists() && !second.exists());
}

#[test]
fn missing_or_misplaced_segment_never_truncates_history() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("tasks.json");
    let first = dir.path().join("runs-7-1.json");
    let open = || Schedule::load(dir.path().into());
    fs::write(&index, legacy(dir.path(), 20)).unwrap();
    drop(open().unwrap());
    let committed = fs::read(&index).unwrap();
    fs::copy(dir.path().join("runs-7-11.json"), &first).unwrap();
    assert!(open().is_none());
    fs::remove_file(first).unwrap();
    assert!(open().is_none());
    assert_eq!(fs::read(index).unwrap(), committed);
}

#[test]
fn approval_at_the_boundary_stays_writable_until_completion() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("tasks.json");
    let first = dir.path().join("runs-7-1.json");
    fs::write(index, legacy(dir.path(), 9)).unwrap();
    let mut s = Schedule::load(dir.path().into()).unwrap();
    s.run_now(7).unwrap();
    s.reserve(at("2026-12-25 08:01")).unwrap();
    s.tasks[0].runs[0].outcome = Outcome::Asking;
    s.persist().unwrap();
    assert!(!first.exists());
    let run = &mut s.tasks[0].runs[0];
    run.record = Some("after-approval".into());
    run.outcome = Outcome::Done;
    s.persist().unwrap();
    assert!(first.exists());
    drop(s);
    let s = Schedule::load(dir.path().into()).unwrap();
    let run = s.tasks()[0].run(10).unwrap();
    assert_eq!(run.record.as_deref(), Some("after-approval"));
    assert_eq!(run.outcome, Outcome::Done);
}
