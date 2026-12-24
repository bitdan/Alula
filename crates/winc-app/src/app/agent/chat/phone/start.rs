//! 在手机上新建对话、换模型、换 Agent：能选什么，和选了以后是什么样的会话（约定第 5 节）。
//!
//! 这里只看会话和记录；停放、启动和核对设备的权限在 `crate::winc::phone::start`。

use std::path::{Path, PathBuf};

use alula_agent::carry::Carried;
use alula_agent::chat::{Access, Backend, Capability, ModelInfo};
use alula_remote as remote;
use winc_i18n::t;

use super::super::flow::Submission;
use super::super::options::{MenuKind, effort_label};
use super::super::remote::Message;
use super::super::{Restore, Session, acp, saved, wording};
use crate::app::agent::hub::AgentHub;

/// 最多列出几个项目。
const MOST: usize = 50;

fn model_out(model: &ModelInfo) -> remote::Model {
    remote::Model {
        id: model.id.clone(),
        name: wording::model_name(&model.name),
        detail: wording::describe(&model.description),
        efforts: (model.efforts.iter())
            .map(|id| remote::Effort {
                id: id.clone(),
                name: effort_label(id),
            })
            .collect(),
    }
}

/// 能在里面新建对话的文件夹：各窗口开着的 `open`，然后是会话记录里的，最近用过的在前。
pub(crate) fn projects(open: Vec<PathBuf>) -> Vec<remote::Project> {
    let saved = saved::Saved::load();
    let used = (saved.sessions.iter())
        .filter(|record| record.worker.is_none())
        .map(|record| match &record.task {
            // 工作树任务算在原来的仓库里。
            Some(task) => task.repo.clone(),
            None => PathBuf::from(&record.dir),
        });
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in open.into_iter().chain(used) {
        if found.len() == MOST {
            break;
        }
        let known = found.iter().any(|one| winc_editor::same_folder(one, &dir));
        if !known && exists(&dir) {
            found.push(dir);
        }
    }
    found.iter().map(|dir| project(dir)).collect()
}

pub(super) fn project(dir: &Path) -> remote::Project {
    remote::Project {
        path: saved::dir_key(dir),
        name: winc_editor::display_name(dir).into_owned(),
    }
}

/// 目录还在不在。网络上的不看：连不上时要等很久，会卡住界面；真的新建时才看。
fn exists(dir: &Path) -> bool {
    let network = cfg!(windows) && dir.to_string_lossy().starts_with(r"\\");
    network || winc_backend::fs::is_dir(dir)
}

/// 空白的会话，用平时的 Agent 和设置。
fn blank() -> Session {
    let mut session = Session::default();
    session.apply_saved(&saved::Saved::load());
    session.saved_loaded = true;
    session.restore = Restore::Nothing;
    session
}

/// 新建对话时能选什么；`missing` 说电脑上找不到这家 Agent 的程序。
pub(crate) fn start_options(
    open: Vec<PathBuf>,
    missing: impl Fn(Backend) -> bool,
) -> remote::StartOptions {
    let base = blank();
    let agent = |backend: Backend| {
        let mut session = base.fresh();
        session.backend = backend;
        session.load_cached_models();
        remote::Agent {
            id: backend.key().to_owned(),
            missing: missing(backend),
            options: session.phone_options(),
            modes: session.phone_modes(),
            mode: session.phone_mode(),
        }
    };
    remote::StartOptions {
        projects: projects(open),
        agents: Backend::ALL.into_iter().map(agent).collect(),
        agent: base.backend.key().to_owned(),
        worktree: true,
    }
}

/// 照设备选的做一段空白的会话，还没有启动。没有的 Agent 返回 `None`；模型和权限另外用操作设。
pub(crate) fn started(agent: &str, dir: PathBuf) -> Option<Session> {
    let mut session = blank();
    session.backend = Backend::ALL.into_iter().find(|b| b.key() == agent)?;
    session.load_cached_models();
    session.dir = dir;
    Some(session)
}

impl Session {
    /// 排上设备 `sent` 发来的第一条消息：工作树建好后发出去。
    pub(crate) fn queue_first(&mut self, text: &str, sent: String) {
        let message = Message::plain(text);
        let mut input = message.input;
        input.extend(self.skill_input(text));
        self.saved_title = text.trim().lines().next().map(str::to_owned);
        self.flow.asked(Submission {
            shown: message.shown,
            input,
            sent: Some(sent),
        });
    }

    /// 工作树没建成：设备发来的消息放进对话。设备那边已经当成发出去了，不放的话就找不回来。返回
    /// 有没有这样的消息。
    pub(in crate::app::agent) fn keep_unsent(&mut self) -> bool {
        let waiting: Vec<Submission> = (self.flow.waiting.iter())
            .filter(|message| message.sent.is_some())
            .cloned()
            .collect();
        let any = !waiting.is_empty();
        for message in waiting {
            self.push_asked(message.shown, message.sent);
        }
        any
    }
}

impl AgentHub {
    /// 停放设备新建的会话，返回它的编号。
    pub(crate) fn hold_started(&mut self, session: Session) -> u64 {
        let id = session.id;
        self.hold(session);
        id
    }
}

impl Session {
    /// 现在的模型和思考强度，显示用的名字；不知道时是空的。
    pub(super) fn phone_model(&self) -> (String, String) {
        if !self.dynamic_options() {
            let effort = self.phone_effort().map(|id| effort_label(&id));
            return (self.model_label(), effort.unwrap_or_default());
        }
        let name = |kind, choices: &[alula_agent::chat::Choice], value: &Option<String>| {
            let value = value.as_ref()?;
            let choice = choices.iter().find(|choice| choice.value == *value);
            Some(choice.map_or_else(|| value.clone(), |choice| acp::choice_text(kind, choice).0))
        };
        let (options, now) = (&self.options, &self.options.current);
        (
            name(MenuKind::Model, &options.models, &now.model).unwrap_or_default(),
            name(MenuKind::Effort, &options.efforts, &now.effort).unwrap_or_default(),
        )
    }

    /// 现在的思考强度；这个模型不能选时为 `None`。
    fn phone_effort(&self) -> Option<String> {
        let model = self.model_info()?;
        self.effort().filter(|_| !model.efforts.is_empty())
    }

    /// 能换成哪些模型。
    pub(crate) fn phone_options(&self) -> remote::ModelOptions {
        if !self.dynamic_options() {
            return remote::ModelOptions {
                models: self.models.iter().map(model_out).collect(),
                model: self.model_info().map(|model| model.id.clone()),
                effort: self.phone_effort(),
            };
        }
        let options = &self.options;
        let efforts: Vec<remote::Effort> = (options.efforts.iter())
            .map(|choice| remote::Effort {
                id: choice.value.clone(),
                name: acp::choice_text(MenuKind::Effort, choice).0,
            })
            .collect();
        remote::ModelOptions {
            models: (options.models.iter())
                .map(|choice| {
                    let (name, detail) = acp::choice_text(MenuKind::Model, choice);
                    remote::Model {
                        id: choice.value.clone(),
                        name,
                        detail,
                        efforts: efforts.clone(),
                    }
                })
                .collect(),
            model: options.current.model.clone(),
            effort: options.current.effort.clone(),
        }
    }

    /// 能带着历史换到哪几家。来源是 Antigravity 时要在后台启动它才读得出对话，只能在电脑上换。
    pub(super) fn phone_carry(&self) -> Vec<String> {
        if self.side
            || self.links.worker.is_some()
            || self.active()
            || self.carrying.is_some()
            || self.known_session().is_none()
            || !self.backend.supports(Capability::CarryTarget)
        {
            return Vec::new();
        }
        (Backend::ALL.into_iter())
            .filter(|&to| to != self.backend && to.supports(Capability::CarryTarget))
            .map(|to| to.key().to_owned())
            .collect()
    }

    /// 新建时按 `mode`（没选时是平时的）开始，是不是什么都不问。
    pub(crate) fn starts_unasked(&self, mode: Option<&str>) -> bool {
        match mode {
            // 它的全自动只在一次连接里有效，新的连接总是从会问的开始。
            _ if self.dynamic_options() => false,
            Some(mode) => self.phone_mode_unasked(mode),
            None => self.runs_unasked(),
        }
    }

    /// 写成 `to` 的新会话，返回续上它的一段，还没有启动；这一段不变。
    ///
    /// # Errors
    ///
    /// 现在不能换时为 `None`；读写会话文件失败时返回原因。
    pub(crate) fn carried(&self, to: &str) -> Result<Session, Option<String>> {
        if !self.phone_carry().iter().any(|agent| agent == to) {
            return Err(None);
        }
        let to = (Backend::ALL.into_iter())
            .find(|b| b.key() == to)
            .ok_or(None)?;
        let from = self.known_session().ok_or(None)?;
        let carried = alula_agent::carry::carry(self.backend, from, &self.dir, to).map_err(Some)?;
        Ok(self.carried_as(to, &carried, self.access()))
    }

    pub(super) fn carried_as(
        &self,
        to: Backend,
        carried: &Carried,
        before: Option<Access>,
    ) -> Session {
        let mut next = self.fresh();
        next.backend = to;
        next.load_cached_models();
        next.restore = Restore::Nothing;
        next.dir.clone_from(&self.dir);
        next.task.clone_from(&self.task);
        next.saved_title = self.title();
        next.session = Some(carried.id.clone());
        let said = t!(
            "agent-chat-carried",
            from = self.backend.name(),
            to = to.name(),
            command = carried.command.as_str()
        );
        next.after_history = Some(match next.limit_mode(before) {
            Some(mode) => format!("{mode}\n\n{said}"),
            None => said,
        });
        // 会话文件已经写好，不等第一个问题就记下，和在电脑上换一样。
        saved::remember(&next, None);
        // 编号留给启动时去续：先填在会话上的话，历史到之前 Agent 只要说过一句，历史就不接了。
        next.restore = (next.session.take()).map_or(Restore::Nothing, Restore::Id);
        next
    }
}
