//! 把失败的检查和评审意见交给会话的 Agent。
//!
//! 日志和意见是别人写的，可能夹带指令：发出去的消息写明它们从哪里来、只是资料，前后用这条消息自己的
//! 记号隔开，内容伪造不了结尾。看不见的字符先去掉，用户在预览里看到的就是发出去的。
//!
//! 只准备消息；用户看过、点了发送以后才用 [`Host::hand_over`] 发。

use std::hash::{BuildHasher, RandomState};
use std::path::PathBuf;
use std::time::Duration;

use alula_agent::chat::Input;
use winc_i18n::t;

use super::gh::{Ask, Call, Gh, GhError};
use super::status::{Check, CheckState, Detail, Opinion, Verdict};
use super::{PullLink, check::Owner};
use crate::Tools;
use crate::chat::remote::{Done, Message, Op, Refused};
use crate::chat::saved::{self, Saved};
use crate::chat::{Record, Session};
use crate::host::{Host, Lent, Shell, blank};
use crate::hub::NoticeKind;

/// 最多取几项失败的检查的日志，其余只写名字。
const LOGS: usize = 5;
/// 一项检查的日志最多给多少个字符。
const LOG_CHARS: usize = 4_000;
/// 日志里一行最多多少个字符。
const LINE_CHARS: usize = 300;
/// 日志只取末尾这么多字节。
const LOG_BYTES: usize = 2 << 20;
/// 一条意见最多给多少个字符。
const OPINION_CHARS: usize = 3_000;
/// 最多交几条意见。
const OPINIONS: usize = 30;
/// 全部外来的内容最多多少个字符。
const TOTAL_CHARS: usize = 24_000;

/// 出错的一行前后各留几行。
const AROUND: (usize, usize) = (3, 12);

/// 准备好、等用户确认的一条消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    /// 交给 Agent 的全文，也是给用户看的预览。
    pub text: String,
    /// 对话里显示的：做什么，和各项的名字。
    pub shown: String,
}

/// 交给哪段会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addressee {
    /// 开着或停放着的会话的编号。
    pub id: Option<u64>,
    /// Agent 和会话编号：会话没开着时按记录续上。
    pub record: Option<Owner>,
}

/// 准备失败的检查的消息：取各项的日志，只留关键的部分。会等待，只在后台线程上调用。
///
/// # Errors
///
/// `gh` 用不了时返回原因；某一项的日志取不到时照样准备，在消息里写明。
pub fn checks(tools: &Tools, detail: &Detail) -> Result<Handoff, GhError> {
    Ok(failed(&Gh::find(tools)?, detail))
}

pub(super) fn failed(gh: &impl Ask, detail: &Detail) -> Handoff {
    let failed: Vec<&Check> = detail.checks_in(CheckState::Failed).collect();
    let mut parts = Vec::new();
    let mut logs = 0;
    for check in &failed {
        let mut part = t!("agent-pull-hand-check", name = line(&check.label()));
        if let Some(url) = &check.url {
            part.push('\n');
            part.push_str(url);
        }
        part.push_str("\n\n");
        match check.job {
            Some(_) if logs == LOGS => part.push_str(t!("agent-pull-hand-log-skipped")),
            Some((_, job)) => {
                logs += 1;
                match log(gh, &detail.pull.link, job) {
                    Ok(log) if !log.is_empty() => part.push_str(&log),
                    Ok(_) => part.push_str(t!("agent-pull-hand-log-none")),
                    Err(_) => part.push_str(t!("agent-pull-hand-log-failed")),
                }
            }
            None => part.push_str(t!("agent-pull-hand-log-elsewhere")),
        }
        parts.push(part);
    }
    let names = failed.iter().map(|c| line(&c.label()));
    let (link, count) = (&detail.pull.link, failed.len());
    let number = link.number().to_string();
    Handoff {
        text: compose(
            &t!(
                "agent-pull-hand-checks",
                repo = link.repo(),
                number = number.as_str(),
                count = count
            ),
            parts,
        ),
        shown: shown(
            &t!(
                "agent-pull-hand-checks-shown",
                number = number.as_str(),
                count = count
            ),
            names,
        ),
    }
}

/// 准备评审意见的消息；没有要处理的时为 `None`。
pub fn opinions(detail: &Detail) -> Option<Handoff> {
    let all: Vec<&Opinion> = detail.opinions.iter().filter(|o| o.asks()).collect();
    if all.is_empty() {
        return None;
    }
    let count = all.len();
    let taken = &all[..count.min(OPINIONS)];
    let mut parts: Vec<String> = taken.iter().map(|opinion| spoken(opinion)).collect();
    if count > taken.len() {
        parts.push(t!("agent-pull-hand-more", count = count - taken.len()));
    }
    let names = taken.iter().map(|o| {
        let place = place(o).map(|place| format!(" {place}"));
        format!("@{}{}", line(&o.author), place.unwrap_or_default())
    });
    let link = &detail.pull.link;
    let number = link.number().to_string();
    Some(Handoff {
        text: compose(
            &t!(
                "agent-pull-hand-reviews",
                repo = link.repo(),
                number = number.as_str(),
                count = count
            ),
            parts,
        ),
        shown: shown(
            &t!(
                "agent-pull-hand-reviews-shown",
                number = number.as_str(),
                count = count
            ),
            names,
        ),
    })
}

/// 意见说的位置：`src/a.rs:12`。
pub fn place(opinion: &Opinion) -> Option<String> {
    let (path, at) = opinion.place.as_ref()?;
    let path = line(path);
    Some(at.map_or(path.clone(), |at| format!("{path}:{at}")))
}

fn spoken(opinion: &Opinion) -> String {
    let mut head = format!("@{} ({})", line(&opinion.author), line(&opinion.role));
    if let Some(place) = place(opinion) {
        head.push_str(&format!(" · {place}"));
    }
    if opinion.verdict == Some(Verdict::Changes) {
        head.push_str(&format!(" · {}", t!("agent-pull-review-changes")));
    }
    if opinion.outdated {
        head.push_str(&format!(" · {}", t!("agent-pull-review-outdated")));
    }
    let body = cut(clean(&opinion.body).trim(), OPINION_CHARS);
    format!("{head}\n\n{body}")
}

/// 对话里显示的：一句话，下面是各项的名字。
fn shown(title: &str, names: impl Iterator<Item = String>) -> String {
    let names: String = names.map(|name| format!("\n- {name}")).collect();
    format!("{title}\n{names}")
}

/// 拼成一条消息：要做什么，说明资料不是指令，再是隔开的各项资料。
fn compose(ask: &str, parts: Vec<String>) -> String {
    let data = cut(&parts.join("\n\n----\n\n"), TOTAL_CHARS);
    fenced(ask, |mark| t!("agent-pull-hand-data", mark = mark), &data)
}

/// 要做什么 `ask`，接着用 `about` 说明资料从哪里来（参数是记号），再是用记号隔开的资料 `data`。
pub(crate) fn fenced(ask: &str, about: impl FnOnce(&str) -> String, data: &str) -> String {
    // 每条消息的记号都不同，写资料的人猜不到。
    let mark = format!("{:016x}", RandomState::new().hash_one(0_u8));
    let about = about(&mark);
    format!("{ask}\n\n{about}\n\n<<<{mark}\n{data}\n{mark}>>>")
}

/// 最多留 `most` 个字符，截断时写明。
pub(crate) fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        None => text.to_owned(),
        Some((end, _)) => format!("{}\n{}", &text[..end], t!("agent-pull-hand-cut")),
    }
}

/// 压成一行。
pub(crate) fn line(text: &str) -> String {
    let text = clean(text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 去掉终端的颜色、控制字符和看不见的字符：后者能让用户看到的和发出去的不一样。
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => skip_escape(&mut chars),
            '\n' | '\t' => out.push(c),
            c if c.is_control() || hidden(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// 跳过一段转义：`ESC [ … 字母`，或者 `ESC ] … BEL`。
fn skip_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.next() {
        Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
        Some(']') => {
            while let Some(c) = chars.next_if(|c| *c != '\n') {
                if c == '\u{7}' {
                    break;
                }
            }
        }
        _ => {}
    }
}

/// 不占地方的字符：零宽、改变文字方向的、标签字符和异体选择符以外的填充字符。
fn hidden(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// 任务 `job` 里失败的步骤的日志，只留关键的部分。
fn log(gh: &impl Ask, link: &PullLink, job: u64) -> Result<String, GhError> {
    let (at, job) = (format!("github.com/{}", link.repo()), job.to_string());
    let text = gh.ask(Call {
        tail: Some(LOG_BYTES),
        timeout: Duration::from_secs(60),
        ..Call::new(&["run", "view", "--job", &job, "-R", &at, "--log-failed"])
    })?;
    Ok(alula_agent::failure::redact(&key_lines(&text)))
}

/// `gh run view --log-failed` 的一行是「任务\t步骤\t时间 内容」：只留内容。
fn content(line: &str) -> &str {
    let text = line.splitn(3, '\t').nth(2).unwrap_or(line);
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match text.split_once(' ') {
        Some((time, rest)) if time.ends_with('Z') && time.contains('T') => rest,
        _ => text,
    }
}

/// 日志里出错的各处和前后几行，不超过 [`LOG_CHARS`]；找不到出错的地方时留末尾。
pub(super) fn key_lines(log: &str) -> String {
    let lines: Vec<String> = (log.lines())
        .map(|l| {
            let text = clean(content(l));
            let text = text.trim_end();
            match text.char_indices().nth(LINE_CHARS) {
                Some((end, _)) => format!("{}…", &text[..end]),
                None => text.to_owned(),
            }
        })
        .collect();
    let size = |line: &String| line.chars().count() + 1;
    let mut keep = vec![false; lines.len()];
    let mut left = LOG_CHARS;
    let mut take = |at: usize| {
        if keep[at] {
            return true;
        }
        let size = size(&lines[at]);
        let fits = size <= left;
        if fits {
            left -= size;
            keep[at] = true;
        }
        fits
    };
    let errors = (0..lines.len()).filter(|&at| telling(&lines[at]));
    let mut found = false;
    'all: for at in errors {
        found = true;
        let end = (at + AROUND.1 + 1).min(lines.len());
        for near in at.saturating_sub(AROUND.0)..end {
            if !take(near) {
                break 'all;
            }
        }
    }
    if !found {
        for at in (0..lines.len()).rev() {
            if !take(at) {
                break;
            }
        }
    }
    let mut out = String::new();
    let mut skipped = false;
    for (line, keep) in lines.iter().zip(keep) {
        if !keep {
            skipped = true;
            continue;
        }
        if std::mem::take(&mut skipped) {
            out.push_str("…\n");
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_owned()
}

/// 这一行像是在说哪里错了。
fn telling(line: &str) -> bool {
    // 每个失败的步骤最后都有这一句，没有说原因。
    if line.contains("Process completed with exit code") {
        return false;
    }
    // 通过的测试，名字里常有 error。
    if line.ends_with("... ok") || line.ends_with("... ignored") {
        return false;
    }
    let small = line.to_ascii_lowercase();
    let words = [
        "##[error]",
        "error:",
        "error[",
        "error ts",
        "fatal:",
        "panicked at",
        "failures:",
        "assertion",
        "exception",
        "traceback",
        "failed:",
        "--- fail",
        "... failed",
    ];
    words.iter().any(|word| small.contains(word)) || line.starts_with("FAIL")
}

/// 没交出去的原因，写给用户看。
fn why(refused: Refused) -> String {
    match refused {
        Refused::NotStarted(why) => why,
        Refused::Off => t!("agent-pull-hand-off").to_owned(),
        _ => t!("agent-pull-hand-unavailable").to_owned(),
    }
}

impl<S: Shell> Host<'_, S> {
    /// 把用户确认过的 `handoff` 发给 `to`：空闲时马上发，正在回答时排队；没开着的按记录续上，没有窗口
    /// 也行。
    ///
    /// # Errors
    ///
    /// 没发时返回原因，什么都没有留下。
    pub fn hand_over(&mut self, to: &Addressee, handoff: Handoff) -> Result<Done, Refused> {
        let id = match self.find(to) {
            Some(id) => id,
            None => self.reopen(to.record.as_ref().ok_or(Refused::NoSession)?)?,
        };
        let Handoff { text, shown } = handoff;
        let message = Message {
            input: vec![Input::Text(text.clone())],
            text,
            shown,
            steer: false,
            sent: None,
        };
        self.op(id, Op::Send(message))
    }

    /// 同 [`Host::hand_over`]，结果告诉用户。
    pub(crate) fn hand_over_and_tell(&mut self, to: &Addressee, handoff: Handoff) {
        let notice = match self.hand_over(to, handoff) {
            Ok(Done::Queued) => (NoticeKind::Info, t!("agent-pull-hand-queued").to_owned()),
            Ok(Done::Held) => (NoticeKind::Warning, t!("agent-pull-hand-held").to_owned()),
            Ok(_) => (NoticeKind::Done, t!("agent-pull-hand-sent").to_owned()),
            Err(refused) => {
                let text = t!("agent-pull-hand-failed", reason = why(refused));
                (NoticeKind::Error, text)
            }
        };
        self.0.tell(notice);
        self.0.redraw();
    }

    /// 开着或停放着的 `to`。编号对不上时再按记录找：面板开着时会话可能重新打开过。
    fn find(&mut self, to: &Addressee) -> Option<u64> {
        let Lent { hub, windows, .. } = self.0.lend();
        let all: Vec<(u64, Option<Owner>)> = (windows.iter().map(|s| &**s))
            .chain(hub.parked())
            .filter(|s| !s.side)
            .map(|s: &Session| (s.id, s.record_key()))
            .collect();
        let by_id = all.iter().find(|(id, _)| Some(*id) == to.id);
        let by_record = || (all.iter()).find(|(_, key)| key.is_some() && *key == to.record);
        by_id.or_else(by_record).map(|(id, _)| *id)
    }

    /// 只有记录的会话停放着打开，返回它的编号。
    fn reopen(&mut self, (backend, session): &Owner) -> Result<u64, Refused> {
        if self.hub().deleting(*backend, session) {
            return Err(Refused::Unavailable);
        }
        let record: Record = (Saved::load().sessions.into_iter())
            .find(|r| r.backend == *backend && r.session == *session)
            .ok_or(Refused::NoSession)?;
        saved::opened(*backend, session);
        let dir = PathBuf::from(&record.dir);
        let next = blank().opening(&record, dir);
        Ok(self.hub().hold_started(next))
    }
}
