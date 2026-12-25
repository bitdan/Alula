//! 手机上要的新工作树，准备命令还没人同意过：先建好会话，停在一张卡片上问。
//!
//! 等的时候会话在「准备」中（[`Prep`]），所以不会启动 Agent，发来的消息都排着。答复来自手机、会话列表
//! 或者窗口里的卡片，都经过 [`Session::approve`]，它只记下答复；真正动手在每个事件后的收尾里
//! （`Host::settle`）：重新读一遍准备命令，和卡片上的一模一样才记下同意、建工作树，变了就换一张卡片重问。
//! 拒绝时会话整个丢掉。
//!
//! 等着的会话还没有记录，程序重启以后就没有了，什么也没运行过。

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use alula_agent::chat::{Approval, ApprovalKind, Decision, Remember};
use winc_config::{Json, RunConfig};

use super::new::Prep;
use super::new_by_phone::PhoneTree;
use super::setup::{Setup, SetupApprovals, Stop};
use crate::chat::Session;
use crate::chat::remote::Message;
use crate::{AgentSettings, Waker};

/// 卡片在 [`Session::approvals`] 里的编号；Agent 没在运行，不会和它的重复。
const ID: &str = "agent-setup";

/// 正在问的准备命令。
#[derive(Debug)]
pub(super) struct Consent {
    /// 同意以后建的工作树。
    tree: PhoneTree,
    /// 第一条消息，分支名取自它。
    text: String,
    /// 卡片上写的那份内容。
    shown: RunConfig,
    /// 用户的答复；还没动手。
    answer: Option<bool>,
}

/// 重新读一遍准备命令，和卡片上的比。
#[derive(Debug)]
pub(crate) enum Reread {
    /// 可以做：一模一样，或者这期间别处同意过了；现在没有准备命令时是 `None`。
    Go(Option<Setup>),
    /// 内容变了。
    Changed(Setup),
}

/// 仓库 `repo` 现在的准备命令和用户看到的 `shown` 是不是同一份。
pub(crate) fn reread(approvals: &impl SetupApprovals, repo: &Path, shown: &RunConfig) -> Reread {
    match approvals.unapproved(repo) {
        Some((setup, _)) if setup.config() == shown => Reread::Go(Some(setup)),
        Some((setup, _)) => Reread::Changed(setup),
        None => Reread::Go(approvals.approved(repo)),
    }
}

fn approval(repo: &Path, setup: &Setup) -> Approval {
    let config = setup.config();
    Approval {
        id: Json::String(ID.to_owned()),
        what: ApprovalKind::Setup {
            command: setup.line(),
            folder: config.cwd.clone().unwrap_or_else(|| ".".to_owned()),
            repo: repo.display().to_string(),
            env: config.env.clone(),
        },
        // 同意的就是这份内容，没有「以后都允许」。
        remember: Remember::No,
        decisions: vec![Decision::Allow, Decision::Deny],
    }
}

impl Session {
    /// 停下来问要不要运行 `setup`，同意以后按 `tree` 建工作树；排上设备发来的 `first`。
    pub(crate) fn ask_setup(
        &mut self,
        tree: PhoneTree,
        setup: &Setup,
        first: Message,
        settings: &AgentSettings,
    ) {
        self.approvals.push_back(approval(tree.repo(), setup));
        self.cards_changed();
        self.prep = Some(Prep {
            // 还没有后台的事，不会有进展。
            steps: mpsc::channel().1,
            wake: Box::new(|| {}),
            program: settings.program(self.backend),
            prompt: first.text.clone(),
            made: false,
            command: None,
            stuck: false,
            skip: false,
            stopping: false,
            stop: Stop::default(),
            consent: Some(Consent {
                shown: setup.config().clone(),
                tree,
                text: first.text.clone(),
                answer: None,
            }),
        });
        self.queue_first(first);
        self.touched = Some(std::time::Instant::now());
    }

    fn consent(&self) -> Option<&Consent> {
        self.prep.as_ref()?.consent.as_ref()
    }

    fn consent_mut(&mut self) -> Option<&mut Consent> {
        self.prep.as_mut()?.consent.as_mut()
    }

    /// 问着的准备命令：在哪个仓库、卡片上写的内容。
    pub(crate) fn asked_setup(&self) -> Option<(PathBuf, RunConfig)> {
        let consent = self.consent()?;
        Some((consent.tree.repo().to_owned(), consent.shown.clone()))
    }

    /// 用户答复了、还没动手。
    pub(crate) fn setup_answer(&self) -> Option<bool> {
        self.consent()?.answer
    }

    /// 记下答复，由收尾接着做。
    pub(crate) fn answer_setup(&mut self, yes: bool) {
        if let Some(consent) = self.consent_mut() {
            consent.answer = Some(yes);
        }
    }

    /// 内容变成了 `setup`：换一张卡片重问，已经给过的答复不算。
    pub(crate) fn ask_setup_again(&mut self, setup: &Setup) {
        let Some(consent) = self.consent_mut() else {
            return;
        };
        consent.shown = setup.config().clone();
        consent.answer = None;
        let card = approval(consent.tree.repo(), setup);
        self.approvals.retain(|old| old.id != card.id);
        self.approvals.push_back(card);
        self.cards_changed();
    }

    /// 同意了：建工作树，在里面运行 `setup`，再启动 Agent。
    pub(crate) fn begin_asked_tree(
        &mut self,
        setup: Option<Setup>,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) {
        let Some(consent) = self.prep.take().and_then(|prep| prep.consent) else {
            return;
        };
        let mut tree = consent.tree;
        tree.setup = setup;
        tree.resume(self, &consent.text, settings, waker);
    }

    /// 不问了（会话停掉）：排着的消息不能改在项目里发出去。
    pub(crate) fn withdraw_setup(&mut self) {
        if self.consent().is_some() {
            self.prep = None;
            self.flow.drop_waiting();
        }
    }

    /// 用户在问着的时候点了停止，当作拒绝。没在问时返回假。
    pub(super) fn stop_asking_setup(&mut self) -> bool {
        if self.consent().is_none() {
            return false;
        }
        self.approvals.clear();
        self.cards_changed();
        self.answer_setup(false);
        true
    }
}
