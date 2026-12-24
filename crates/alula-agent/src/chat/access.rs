//! 各家权限模式从严到宽的对应关系。换 Agent 继续时用它保证权限不变宽。

use super::{Backend, FULL_AUTO};

/// 不经用户同意最多能做到哪一步，从严到宽。
///
/// 按 Agent 实际的行为排，不按模式的名字：同名的模式在各家可以相差很远。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    /// 只规划、只读。
    Plan,
    /// 改文件、运行命令逐项审批。
    Ask,
    /// 改文件不问，运行命令要审批。
    Edits,
    /// 改工作区和在沙箱里运行命令都不问，越界时审批。
    Workspace,
    /// 什么都不问。
    Full,
}

/// 各家能选的模式，同一档里先列的优先。
fn modes(backend: Backend) -> &'static [(&'static str, Access)] {
    match backend {
        Backend::Claude => &[
            ("plan", Access::Plan),
            ("default", Access::Ask),
            ("acceptEdits", Access::Edits),
            (FULL_AUTO, Access::Full),
        ],
        // `auto` 在沙箱里运行命令也不问，比 Claude 的 `acceptEdits` 宽。
        Backend::Codex => &[
            ("plan", Access::Plan),
            ("read-only", Access::Ask),
            ("auto", Access::Workspace),
            ("full-access", Access::Full),
        ],
        // agy 1.6.1 实测：`default` 改文件不发审批，只有命令才问。`plan` 其实也拦不住写文件，
        // 但用户选它就是不想改，按只规划算。
        Backend::Antigravity => &[
            ("plan", Access::Plan),
            ("default", Access::Edits),
            ("accept-edits", Access::Edits),
            (FULL_AUTO, Access::Full),
        ],
    }
}

impl Backend {
    /// 模式 `mode` 有多宽；不认识时为 `None`。
    pub fn access(self, mode: &str) -> Option<Access> {
        if let Some((_, access)) = modes(self).iter().find(|(name, _)| *name == mode) {
            return Some(*access);
        }
        match (self, mode) {
            // 菜单上没有，但用户可以在 Claude 自己的设置里选：没有允许规则的直接拒绝；
            // 由分类器代替用户审批。
            (Backend::Claude, "dontAsk") => Some(Access::Ask),
            (Backend::Claude, "auto") => Some(Access::Workspace),
            _ => None,
        }
    }

    /// 不宽于 `limit` 的模式里最宽的一个。
    fn widest(self, limit: Access) -> &'static str {
        let mut best = modes(self)[0];
        for &(mode, access) in modes(self) {
            if access <= limit && access > best.1 {
                best = (mode, access);
            }
        }
        best.0
    }
}

/// 换到 `to` 以后用的权限模式：不宽于换之前实际生效的 `before`（不知道时为 `None`，按最严的算）。
/// `last` 是上次给 `to` 选的，它不更宽时就用它。返回 `None` 表示照 `to` 自己的配置。
pub fn carried_mode(to: Backend, last: Option<&str>, before: Option<Access>) -> Option<String> {
    let limit = before.unwrap_or(Access::Plan);
    match last {
        Some(mode) if to.access(mode).is_some_and(|access| access <= limit) => Some(mode.into()),
        // 没选过时不知道 `to` 的配置有多宽，只有换之前就什么都不问才照它的来。
        None if limit == Access::Full => None,
        _ => Some(to.widest(limit).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::Access::{Ask, Edits, Full, Plan, Workspace};
    use super::*;

    /// 整张对应表：换之前的模式 → 没有更严的选择时，换到 Claude、Codex、Antigravity 用什么。
    const TABLE: &[(Backend, &str, Access, [&str; 3])] = &[
        (Backend::Claude, "plan", Plan, ["plan", "plan", "plan"]),
        (
            Backend::Claude,
            "default",
            Ask,
            ["default", "read-only", "plan"],
        ),
        (
            Backend::Claude,
            "acceptEdits",
            Edits,
            ["acceptEdits", "read-only", "default"],
        ),
        (
            Backend::Claude,
            FULL_AUTO,
            Full,
            [FULL_AUTO, "full-access", FULL_AUTO],
        ),
        (Backend::Codex, "plan", Plan, ["plan", "plan", "plan"]),
        (
            Backend::Codex,
            "read-only",
            Ask,
            ["default", "read-only", "plan"],
        ),
        (
            Backend::Codex,
            "auto",
            Workspace,
            ["acceptEdits", "auto", "default"],
        ),
        (
            Backend::Codex,
            "full-access",
            Full,
            [FULL_AUTO, "full-access", FULL_AUTO],
        ),
        (Backend::Antigravity, "plan", Plan, ["plan", "plan", "plan"]),
        (
            Backend::Antigravity,
            "default",
            Edits,
            ["acceptEdits", "read-only", "default"],
        ),
        (
            Backend::Antigravity,
            "accept-edits",
            Edits,
            ["acceptEdits", "read-only", "default"],
        ),
        (
            Backend::Antigravity,
            FULL_AUTO,
            Full,
            [FULL_AUTO, "full-access", FULL_AUTO],
        ),
    ];

    #[test]
    fn every_mode_maps_to_the_widest_one_that_is_not_wider() {
        for &(from, mode, access, expected) in TABLE {
            assert_eq!(from.access(mode), Some(access), "{from:?} {mode}");
            for (to, expected) in Backend::ALL.into_iter().zip(expected) {
                assert_eq!(to.widest(access), expected, "{from:?} {mode} → {to:?}");
            }
        }
        // 表里包含了全部能选的模式。
        for backend in Backend::ALL {
            let listed = |mode: &str| TABLE.iter().any(|r| r.0 == backend && r.1 == mode);
            assert!(backend.modes().iter().all(|m| listed(m)), "{backend:?}");
            assert!(modes(backend).iter().all(|(m, _)| listed(m)));
        }
    }

    #[test]
    fn switching_never_widens_whatever_was_chosen_before() {
        let limits = [None, Some(Plan), Some(Ask), Some(Edits), Some(Workspace)];
        for to in Backend::ALL {
            let known = modes(to).iter().map(|(m, _)| Some(*m));
            for last in known.chain([None, Some("someday")]) {
                for before in limits {
                    let mode = carried_mode(to, last, before).expect("明确指定模式");
                    let access = to.access(&mode).unwrap();
                    assert!(access <= before.unwrap_or(Plan), "{to:?} {last:?}");
                    // 上次选的更严就用更严的。
                    if let Some(chosen) = last.and_then(|m| to.access(m))
                        && chosen <= before.unwrap_or(Plan)
                    {
                        assert_eq!(Some(mode.as_str()), last);
                    }
                }
            }
        }
    }

    #[test]
    fn full_access_keeps_the_choice_of_the_target() {
        let to = |last| carried_mode(Backend::Claude, last, Some(Full));
        assert_eq!(to(Some("default")).as_deref(), Some("default"));
        assert_eq!(to(Some(FULL_AUTO)).as_deref(), Some(FULL_AUTO));
        assert_eq!(to(None), None);
    }
}
