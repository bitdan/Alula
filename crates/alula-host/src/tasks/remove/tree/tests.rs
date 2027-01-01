//! 没有窗口时移除工作树：该拒绝的一条都不放过，成了以后记录、目录和分支都干净。

use alula_agent::chat::Event;

use super::*;
use crate::chat::{EntryKind, Session, saved};
use crate::tasks::TaskInfo;
use crate::testing::{git, repo};

const BRANCH: &str = "agent/fix-login";

struct Case {
    tmp: tempfile::TempDir,
    repo: PathBuf,
    dir: PathBuf,
    hub: AgentHub,
    id: u64,
}

impl Case {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        saved::use_file_for_test(Some(tmp.path().join("chat.json")));
        let repo = repo(tmp.path());
        let dir = repo.with_file_name("task");
        let path = dir.display().to_string();
        git(&repo, &["worktree", "add", "-q", "-b", BRANCH, &path]);
        let mut hub = AgentHub::default();
        let session = session(&repo, &dir);
        let id = session.id;
        hub.park(session);
        std::fs::create_dir(tmp.path().join("trash")).unwrap();
        Self {
            tmp,
            repo,
            dir,
            hub,
            id,
        }
    }

    fn plan(&self) -> Result<RemovePlan, RemoveError> {
        let check = self.hub.ask_remove(self.id, &[]).map_err(RemoveError::No)?;
        check.run(&Tools::default())
    }

    fn begin(&mut self, consent: RemoveConsent) -> Result<RemoveJob, RemoveError> {
        let plan = self.plan()?;
        self.hub.begin_remove(plan, consent, &[])
    }

    /// 移到测试自己的「废纸篓」。
    fn remove(&self, job: &RemoveJob) -> Result<String, RemoveError> {
        let to = self.trashed();
        job.run(&Tools::default(), Some(&|dir| std::fs::rename(dir, &to)))
    }

    fn trashed(&self) -> PathBuf {
        self.tmp.path().join("trash").join("task")
    }

    /// 什么都没动。
    fn untouched(&self) {
        assert!(self.dir.join("a").exists() && !self.trashed().exists());
        assert_eq!(git(&self.repo, &["worktree", "list"]).lines().count(), 2);
        assert!(self.has_branch());
    }

    fn has_branch(&self) -> bool {
        !git(&self.repo, &["branch", "--list", BRANCH]).is_empty()
    }

    fn session(&mut self) -> &mut Session {
        let id = self.id;
        self.hub.parked_mut().find(|s| s.id == id).unwrap()
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        saved::use_file_for_test(None);
    }
}

fn session(repo: &Path, dir: &Path) -> Session {
    let mut session = Session::default();
    session.dir = dir.to_path_buf();
    session.task = Some(TaskInfo {
        repo: repo.to_path_buf(),
        branch: BRANCH.into(),
        base: "main".into(),
    });
    session.push_for_test(EntryKind::User, "修复登录");
    session
}

#[test]
fn a_clean_worktree_goes_to_the_trash_and_its_branch_only_when_asked() {
    for delete_branch in [false, true] {
        let mut case = Case::new();
        let plan = case.plan().unwrap();
        assert!(!plan.loses() && plan.dir() == case.dir);
        assert!(matches!(&plan.branch, TreeBranch::Merged(b) if b == BRANCH));
        let consent = RemoveConsent {
            delete_branch,
            ..Default::default()
        };
        let job = case.hub.begin_remove(plan, consent, &[]).unwrap();
        assert!(case.hub.is_removing(case.id), "移除时不再接着做");
        case.untouched();
        let said = case.remove(&job).unwrap();
        assert_eq!(said.contains(BRANCH), delete_branch);
        assert!(!case.dir.exists() && case.trashed().join("a").exists());
        assert_eq!(git(&case.repo, &["worktree", "list"]).lines().count(), 1);
        assert_eq!(case.has_branch(), !delete_branch);
        case.hub.remove_finished(&job);
        assert_eq!(case.hub.take_removed(), [case.id]);
    }
}

#[test]
fn hidden_files_need_confirmation_and_branch_switch_blocks_removal() {
    let mut case = Case::new();
    std::fs::write(case.repo.join(".git/info/exclude"), ".env\n").unwrap();
    std::fs::write(case.dir.join(".env"), "private").unwrap();
    git(&case.dir, &["update-index", "--skip-worktree", "a"]);
    let plan = case.plan().unwrap();
    assert_eq!((plan.check.ignored, plan.check.hidden), (1, 1));
    assert!(matches!(
        case.begin(RemoveConsent::default()),
        Err(RemoveError::Unconfirmed(_))
    ));
    git(&case.dir, &["checkout", "-qb", "other"]);
    assert!(matches!(case.plan(), Err(RemoveError::Failed(_))));
    case.untouched();
}

#[test]
fn an_unmerged_branch_is_kept_even_when_asked_to_delete_it() {
    let mut case = Case::new();
    std::fs::write(case.dir.join("b"), "new").unwrap();
    git(&case.dir, &["add", "."]);
    git(&case.dir, &["commit", "-qm", "work"]);
    let job = case.begin(RemoveConsent {
        delete_branch: true,
        ..Default::default()
    });
    let said = case.remove(&job.unwrap()).unwrap();
    assert_eq!(said, t!("agent-task-remove-unmerged-kept", branch = BRANCH));
    assert!(case.has_branch() && !case.dir.exists());
}

#[test]
fn a_locked_main_foreign_or_open_worktree_is_refused() {
    let mut case = Case::new();
    let path = case.dir.display().to_string();
    git(&case.repo, &["worktree", "lock", &path]);
    assert_eq!(case.plan().unwrap_err(), RemoveError::No(NoRemove::Locked));
    git(&case.repo, &["worktree", "unlock", &path]);
    // 确认以后才锁上的也不动。
    let job = case.begin(RemoveConsent::default()).unwrap();
    git(&case.repo, &["worktree", "lock", &path]);
    assert_eq!(case.remove(&job), Err(RemoveError::No(NoRemove::Locked)));
    case.hub.remove_finished(&job);
    assert!(!case.hub.is_removing(case.id), "没成，会话接着能用");
    git(&case.repo, &["worktree", "unlock", &path]);

    // 外壳正开着它，或者它里面的目录。
    let plan = case.plan().unwrap();
    let open = [case.dir.join("sub")];
    let refused = (case.hub).begin_remove(plan, RemoveConsent::default(), &open);
    assert_eq!(refused.unwrap_err(), RemoveError::No(NoRemove::Open));
    let asked = case.hub.ask_remove(case.id, &open);
    assert_eq!(asked.unwrap_err(), NoRemove::Open);

    let (repo, other) = (case.repo.clone(), case.tmp.path().join("other"));
    case.session().dir = repo;
    assert_eq!(case.plan().unwrap_err(), RemoveError::No(NoRemove::Main));
    case.session().dir = other;
    assert_eq!(
        case.plan().unwrap_err(),
        RemoveError::No(NoRemove::Elsewhere)
    );
    case.session().dir = case.dir.clone();
    case.session().task = None;
    assert_eq!(
        case.plan().unwrap_err(),
        RemoveError::No(NoRemove::Elsewhere),
        "不是工作树任务"
    );
    case.untouched();
}

#[test]
fn sharing_a_tree_does_not_allow_overlapping_turns() {
    let mut case = Case::new();
    let mut other = session(&case.repo, &case.dir);
    let id = other.id;
    assert!(case.hub.tree_available(&case.dir));
    other.apply(Event::TurnStarted);
    case.hub.park(other);
    assert!(!case.hub.tree_available(&case.dir));
    assert!(case.hub.shared_tree_busy(case.id));
    assert!(!case.hub.shared_tree_busy(id));
    case.hub.take_id(id).unwrap();
    assert!(case.hub.tree_available(&case.dir));
    case.hub.removing.push(Removing {
        dir: case.dir.clone(),
        id: case.id,
        since: Instant::now(),
    });
    assert!(!case.hub.tree_available(&case.dir));
}

#[test]
fn a_session_still_at_work_anywhere_inside_stops_it() {
    let mut case = Case::new();
    let plan = case.plan().unwrap();
    // 确认框弹着的时候又开始回答了。
    case.session().apply(Event::TurnStarted);
    let busy = RemoveError::No(NoRemove::Busy);
    assert_eq!(case.plan().unwrap_err(), busy);
    let refused = (case.hub).begin_remove(plan, RemoveConsent::default(), &[]);
    assert_eq!(refused.unwrap_err(), busy);
    assert!(!case.hub.is_removing(case.id));

    let mut case = Case::new();
    let sub = case.dir.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let mut other = session(&case.repo, &sub);
    let id = other.id;
    other.apply(Event::TurnStarted);
    case.hub.park(other);
    assert_eq!(case.plan().unwrap_err(), busy);
    let mut other = case.hub.take_id(id).unwrap();
    other.apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    case.hub.park(other);
    case.begin(RemoveConsent::default()).unwrap();
    assert!(case.hub.is_removing(id), "停下的一起结束");
    case.untouched();
}

#[test]
fn uncommitted_work_needs_consent_to_exactly_what_is_there() {
    let mut case = Case::new();
    std::fs::write(case.dir.join("a"), "two\n").unwrap();
    let plan = case.plan().unwrap();
    let seen = plan.check;
    assert!(plan.loses() && seen.changed == 1 && seen.untracked == 0);
    let refused = (case.hub).begin_remove(plan, RemoveConsent::default(), &[]);
    assert_eq!(refused.unwrap_err(), RemoveError::Unconfirmed(seen));
    let consent = RemoveConsent {
        seen: Some(seen),
        ..Default::default()
    };
    // 看过以后又多了一个文件：要重新确认。
    let job = case.begin(consent).unwrap();
    std::fs::write(case.dir.join("b"), "new").unwrap();
    let Err(RemoveError::Unconfirmed(now)) = case.remove(&job) else {
        panic!("要重新确认");
    };
    assert_eq!((now.changed, now.untracked), (1, 1));
    case.untouched();
    let job = case.begin(RemoveConsent {
        seen: Some(now),
        ..Default::default()
    });
    case.remove(&job.unwrap()).unwrap();
    let kept = std::fs::read_to_string(case.trashed().join("a")).unwrap();
    assert_eq!(kept, "two\n", "从废纸篓还能找回");
}

#[test]
fn without_a_trash_it_asks_first_and_a_failing_trash_changes_nothing() {
    let mut case = Case::new();
    let tools = Tools::default();
    let job = case.begin(RemoveConsent::default()).unwrap();
    assert_eq!(job.run(&tools, None), Err(RemoveError::Forever));
    let full = |_: &Path| Err(io::Error::other("full"));
    let failed = job.run(&tools, Some(&full)).unwrap_err();
    assert!(matches!(&failed, RemoveError::Trash(why) if why.contains("full")));
    case.untouched();
    let job = case.begin(RemoveConsent {
        forever: true,
        ..Default::default()
    });
    job.unwrap().run(&tools, None).unwrap();
    assert!(!case.dir.exists() && !case.trashed().exists());
}

#[test]
fn whatever_changed_after_looking_stops_it() {
    // 同一个文件又改过：个数没变，也不是用户看过的那一份。
    let mut case = Case::new();
    std::fs::write(case.dir.join("a"), "two\n").unwrap();
    let plan = case.plan().unwrap();
    let consent = RemoveConsent {
        seen: Some(plan.check),
        ..Default::default()
    };
    std::fs::write(case.dir.join("a"), "three!\n").unwrap();
    let tools = Tools::default();
    let changed = RemoveError::Unconfirmed(plan.check);
    assert_eq!(plan.unchanged(&tools), Err(changed.clone()));
    let job = case.hub.begin_remove(plan, consent, &[]).unwrap();
    assert_eq!(case.remove(&job), Err(changed));
    case.untouched();

    // 多了一段会话。
    let mut case = Case::new();
    let plan = case.plan().unwrap();
    assert_eq!((plan.around.sessions, plan.around.background), (1, false));
    let other = session(&case.repo, &case.dir);
    let id = other.id;
    case.hub.park(other);
    let refused = (case.hub).begin_remove(plan, RemoveConsent::default(), &[]);
    assert!(matches!(refused.unwrap_err(), RemoveError::Unconfirmed(_)));
    assert!(!case.hub.is_removing(case.id) && !case.hub.is_removing(id));
}

#[test]
fn it_says_how_far_it_got() {
    // 目录移走了，Git 的记录去不掉。
    let mut case = Case::new();
    let job = case.begin(RemoveConsent::default()).unwrap();
    let (repo, to) = (case.repo.clone(), case.trashed());
    let broken = |dir: &Path| {
        std::fs::rename(dir, &to)?;
        std::fs::remove_dir_all(repo.join(".git"))
    };
    let failed = job.run(&Tools::default(), Some(&broken)).unwrap_err();
    assert!(matches!(failed, RemoveError::LeftRecord(_)), "{failed:?}");

    // 工作树移除了，分支删不掉：它在别处签出了。
    let mut case = Case::new();
    let job = case.begin(RemoveConsent {
        delete_branch: true,
        ..Default::default()
    });
    let (repo, to) = (case.repo.clone(), case.trashed());
    let taken = |dir: &Path| {
        std::fs::rename(dir, &to)?;
        let other = repo.with_file_name("other").display().to_string();
        git(&repo, &["worktree", "add", "-q", "--force", &other, BRANCH]);
        Ok(())
    };
    let failed = job.unwrap().run(&Tools::default(), Some(&taken));
    assert!(
        matches!(failed, Err(RemoveError::LeftBranch(_))),
        "{failed:?}"
    );
    assert!(!case.dir.exists() && case.has_branch());
}
