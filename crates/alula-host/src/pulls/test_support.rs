//! 界面的测试用的：准备好的表单和查到的结果，不用真的有仓库和 `gh`。

use super::open::Ready;
use super::status::{Check, CheckState, Detail, Opinion, Verdict};
use super::{Pull, PullInfo, PullLink, PullState};

/// 分支 `fix/login` 上有两个提交，另有一个文件没提交。
pub fn ready() -> Ready {
    Ready::for_test(
        "fix/login",
        &[
            "fix: 登录过期后不再反复跳转",
            "test: cover expired sessions",
        ],
    )
}

/// 有失败、进行中、取消和通过的检查，和三条评审意见。
pub fn detail(link: &PullLink, state: PullState) -> Detail {
    let check = |name: &str, state| Check {
        name: name.to_owned(),
        workflow: "CI".to_owned(),
        state,
        url: Some(format!("https://github.com/{}/actions/runs/1", link.repo())),
        job: None,
    };
    let opinion = |author: &str, verdict, place, body: &str| Opinion {
        author: author.to_owned(),
        role: "NONE".to_owned(),
        verdict,
        place,
        outdated: false,
        body: body.to_owned(),
        url: None,
    };
    let line = Some(("src/session/refresh.rs".to_owned(), Some(42)));
    Detail {
        pull: Pull {
            link: link.clone(),
            info: Some(PullInfo {
                title: "fix: 登录过期后不再反复跳转".to_owned(),
                state,
                added: 12,
                removed: 3,
            }),
        },
        checks: vec![
            check("windows-2022", CheckState::Failed),
            check("ubuntu-24.04", CheckState::Running),
            check("mobile-ios app", CheckState::Cancelled),
            check("changes", CheckState::Passed),
            check("matrix.os", CheckState::Skipped),
        ],
        opinions: vec![
            opinion(
                "reviewer",
                Some(Verdict::Changes),
                None,
                "先处理下面这一条。",
            ),
            opinion("helper", Some(Verdict::Approved), None, ""),
            opinion("reviewer", None, line, &"这里会重复刷新。\n".repeat(9)),
        ],
        more: 0,
    }
}
