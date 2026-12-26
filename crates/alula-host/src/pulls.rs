//! 会话开过的 PR：从命令的输出里认出来（[`found`]），和会话一起记下（`chat::saved`），在后台用本机的
//! `gh` 查标题和状态（[`check`]）。从会话的分支开 PR 见 [`open`]，检查结果和评审意见见 [`status`]，把它们
//! 交给会话的 Agent 见 [`handoff`]。
//!
//! 数据在 [`Record::pulls`] 里，电脑和手机的会话列表都从那里取；开着的会话按
//! [`TaskRow::matches`](crate::tasks::TaskRow::matches) 找到自己的记录，见 [`Records::pulls`]。
//!
//! 只支持 GitHub。链接拆成仓库和编号存着，要打开时再拼回去，不直接打开别处来的文字。

use alula_agent::chat::Event;
use winc_config::Json;

use crate::chat::records::Records;
use crate::chat::{Effect, Record, Session};
use crate::tasks::TaskRow;

pub mod check;
pub mod found;
pub(crate) mod gh;
pub mod handoff;
pub mod open;
pub mod status;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use gh::GhError;

#[cfg(test)]
pub(crate) mod gh_tests;
#[cfg(test)]
mod tests;

/// PR 的网址的开头。
pub(crate) const SITE: &str = "https://github.com/";

/// 一个 PR 在哪里。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PullLink {
    owner: String,
    repo: String,
    number: u64,
}

impl PullLink {
    /// 只认 `https://github.com/<owner>/<repo>/pull/<数字>`，多一个字也不行。
    pub fn parse(url: &str) -> Option<Self> {
        let mut parts = url.strip_prefix(SITE)?.split('/');
        let (owner, repo) = (parts.next()?, parts.next()?);
        if parts.next()? != "pull" {
            return None;
        }
        let number = parts.next()?;
        let digits = !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit());
        if parts.next().is_some() || !valid_repo(owner, repo) || !digits {
            return None;
        }
        Some(Self {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            number: number.parse().ok()?,
        })
    }

    /// 网页的地址。
    pub fn url(&self) -> String {
        format!("{SITE}{}/pull/{}", self.repo(), self.number)
    }

    /// 仓库：`<owner>/<repo>`。
    pub fn repo(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    /// 编号。
    pub fn number(&self) -> u64 {
        self.number
    }
}

/// GitHub 上能有的用户名和仓库名。
pub(crate) fn valid_repo(owner: &str, repo: &str) -> bool {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    !owner.is_empty()
        && !owner.starts_with('-')
        && owner.bytes().all(word)
        && !matches!(repo, "" | "." | "..")
        && repo.bytes().all(|b| word(b) || b == b'.')
}

/// PR 的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
    /// 开着，等着合并。
    Open,
    /// 开着的草稿。
    Draft,
    /// 已合并。
    Merged,
    /// 没合并就关了。
    Closed,
}

impl PullState {
    const ALL: [Self; 4] = [Self::Open, Self::Draft, Self::Merged, Self::Closed];

    /// 记录里的写法。
    fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Draft => "draft",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }
}

/// 查到的情况。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullInfo {
    /// 标题。
    pub title: String,
    /// 状态。
    pub state: PullState,
    /// 增加了多少行。
    pub added: u64,
    /// 删掉了多少行。
    pub removed: u64,
}

/// 会话开过的一个 PR。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pull {
    /// 在哪里。
    pub link: PullLink,
    /// 最近一次查到的情况；还没查到，或者没装、没登录 `gh` 时为 `None`。
    pub info: Option<PullInfo>,
}

impl Pull {
    /// 还没查过的。
    pub fn new(link: PullLink) -> Self {
        Self { link, info: None }
    }

    /// 状态；还没查到时为 `None`。
    pub fn state(&self) -> Option<PullState> {
        self.info.as_ref().map(|i| i.state)
    }

    /// 写进记录的样子。
    pub(crate) fn json(&self) -> Json {
        let mut fields = vec![("url", Json::String(self.link.url()))];
        if let Some(info) = &self.info {
            fields.extend([
                ("title", Json::String(info.title.clone())),
                ("state", Json::String(info.state.key().to_owned())),
                ("added", Json::Number(info.added as f64)),
                ("removed", Json::Number(info.removed as f64)),
            ]);
        }
        Json::object(fields)
    }

    /// 从记录里读；链接不对的不要，状态不认得的当成还没查过。
    pub(crate) fn from_json(json: &Json) -> Option<Self> {
        let text = |k: &str| json.get(k).and_then(Json::as_str);
        let number = |k: &str| json.get(k).and_then(Json::as_number).unwrap_or_default() as u64;
        let state = (PullState::ALL.into_iter()).find(|s| Some(s.key()) == text("state"));
        Some(Self {
            link: PullLink::parse(text("url")?)?,
            info: state.map(|state| PullInfo {
                title: text("title").unwrap_or_default().to_owned(),
                state,
                added: number("added"),
                removed: number("removed"),
            }),
        })
    }

    /// 读出记录 `record` 里的各个 PR；旧记录没有这一项。
    pub(crate) fn list(record: &Json) -> Vec<Self> {
        let list = record.get("pulls").and_then(Json::as_array);
        (list.unwrap_or_default().iter())
            .filter_map(Self::from_json)
            .collect()
    }
}

/// `old` 后面接上 `new` 里没有过的；都有的留着 `old` 的，它可能已经查过。次序不变，菜单按序号认。
pub(crate) fn joined(mut old: Vec<Pull>, new: Vec<Pull>) -> Vec<Pull> {
    for pull in new {
        if !old.iter().any(|p| p.link == pull.link) {
            old.push(pull);
        }
    }
    old
}

/// 几个 PR 合起来算什么状态：要留意的在前，还开着的比做完的要紧。都没查到时为 `None`。
pub fn overall(pulls: &[Pull]) -> Option<PullState> {
    (PullState::ALL.into_iter()).find(|s| pulls.iter().any(|p| p.state() == Some(*s)))
}

impl Session {
    /// Agent 开了 PR 时记下来，马上写进会话的记录。追问是只读的，不会开。
    pub(crate) fn saw_pulls(&mut self, event: &Event, effects: &mut Vec<Effect>) {
        if self.side {
            return;
        }
        let before = self.pulls.len();
        for link in found::opened(event) {
            if !self.pulls.contains(&link) {
                self.pulls.push(link);
            }
        }
        // 还没有编号的，这一轮结束时一起记。
        if self.pulls.len() > before && self.session.is_some() {
            effects.push(Effect::Remember(None));
        }
    }

    /// 写进记录的。
    pub(crate) fn new_pulls(&self) -> Vec<Pull> {
        self.pulls.iter().cloned().map(Pull::new).collect()
    }
}

impl Records {
    /// 开着的会话 `row` 开过的 PR。
    pub fn pulls(&self, row: &TaskRow) -> &[Pull] {
        let record: Option<&Record> = self.list.iter().find(|r| row.matches(r));
        record.map_or(&[], |r| &r.pulls)
    }
}
