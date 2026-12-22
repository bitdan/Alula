//! 用 Agent 面板里选的 Agent 生成提交信息，代替上游直接调用模型服务的做法。
//!
//! 改动和提示词的准备沿用上一级模块。上游的 AI 设置页不列出
//! （`SettingsPage::listed`），代码原样保留，便于合并上游。

use std::time::Duration;

use super::*;

/// 等待 Agent 回答的最长时间。
///
/// 取自调参：包括启动 Agent 和思考的时间，通常在半分钟以内。
const TIMEOUT: Duration = Duration::from_secs(180);

/// 写在提示词之前，自定义的提示词也带上：改动都在内容里，不需要 Agent 去查看或动手。
const PREFACE: &str = "\
Answer directly from the text below. Do not use tools, run commands, read files or ask questions.";

/// 是否用 Agent 生成；为否时走上游的做法。
pub(super) const ENABLED: bool = true;

impl App {
    /// 用 Agent 生成提交信息。没有开启、Agent 模块关着或未选择更改时提示原因，前两种提示附带
    /// 「打开设置」，定位到对应的设置项。
    pub(super) fn generate_commit_by_agent(&mut self) {
        if self.config.agent_enabled == Some(true) && !self.commit_generation_on() {
            let action = NoticeAction::ShowSetting(Setting::GitGenerateCommitMessage);
            self.notify_with(NoticeKind::Warning, t!("git-generate-off"), action);
            return;
        }
        let Some(agent) = self.agent_one_shot() else {
            let action =
                NoticeAction::ShowSetting(Setting::Agent(winc_layout::AgentSetting::Module));
            self.notify_with(NoticeKind::Warning, t!("git-generate-agent-off"), action);
            return;
        };
        let Some(scopes) = self.commit_scopes() else {
            self.notify(NoticeKind::Info, t!("git-generate-nothing"));
            return;
        };
        let branch = match self.git.status.as_ref().and_then(|s| s.head.as_ref()) {
            Some(Head::Branch(name)) => Some(name.clone()),
            _ => None,
        };
        let template = match self.read_commit_prompt() {
            Ok(template) => template,
            Err(e) => {
                let message = t!("git-generate-prompt-failed", error = e.to_string());
                self.notify(NoticeKind::Error, message);
                return;
            }
        };
        let language = winc_i18n::external_native_name().unwrap_or_else(|| {
            match winc_i18n::locale() {
                winc_i18n::Locale::ZhCn => "Simplified Chinese",
                winc_i18n::Locale::EnUs => "English",
            }
            .to_owned()
        });
        let generating = &mut self.git.commit.generating;
        let id = generating.next;
        generating.next += 1;
        let cancel = Cancel::default();
        generating.running = Some((id, cancel.clone()));
        let sender = self.git.commit.results.0.clone();
        self.run_git_job(move |git, root| {
            let result = git.and_then(|git| {
                let changes = changes(git, root, &scopes, &cancel)?;
                let subjects = git.recent_subjects(root, RECENT_SUBJECTS, &cancel)?;
                let branch = branch.as_deref();
                let (system, input) =
                    request(template.as_deref(), &language, branch, &subjects, &changes);
                agent.ask(whole(&system, &input), TIMEOUT, || cancel.is_cancelled())
            });
            // 失败的原因与证书无关，提示中不给证书设置的入口。
            let result = result.map(|r| message_from(&r)).map_err(|e| (e, false));
            let _ = sender.send(Outcome::Generated(id, result));
        });
        self.request_redraw();
    }
}

/// 返回发给 Agent 的全文，系统指示 `system` 在使用自定义提示词时为空。
fn whole(system: &str, input: &str) -> String {
    if system.is_empty() {
        return format!("{PREFACE}\n\n{input}");
    }
    format!("{PREFACE}\n\n{system}\n\n{input}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_carries_the_rules_and_the_changes() {
        let text = |template, subjects: &[String], changes| {
            let (system, input) = request(template, "English", Some("main"), subjects, changes);
            whole(&system, &input)
        };
        let own = ["feat: one".to_owned()];
        let builtin = text(None, &own, "+new {branch}\n");
        assert!(builtin.starts_with(PREFACE));
        assert!(builtin.contains("write in English"));
        assert!(builtin.contains("Branch: main"));
        assert!(builtin.contains("- feat: one"));
        assert!(builtin.ends_with("+new {branch}\n"));

        // 自定义的提示词整份代替内置的；没写 `{diff}` 时改动附在末尾。
        let own = text(Some("用中文写，分支 {branch}"), &[], "+x");
        assert!(own.starts_with(PREFACE));
        assert!(!own.contains("You write the Git commit message"));
        assert!(own.ends_with("用中文写，分支 main\n\nChanges to commit:\n+x"));
    }

    #[test]
    fn code_fences_around_the_answer_are_dropped() {
        assert_eq!(
            message_from("```text\nfix: a  \n\nbody\n```"),
            "fix: a\n\nbody"
        );
        assert_eq!(message_from(" fix: b \n"), "fix: b");
    }
}
