//! 输入框里 `/` 补全用的命令列表。
//!
//! - Claude：`initialize` 控制请求的答复里的 `commands`（内置命令、自定义命令和 Skills，
//!   各带说明和参数提示）。发送时照原样写成 `/名字 参数`，Claude Code 自己展开。
//! - Codex：`skills/list` 的答复（按工作目录分组的 Skills）。App Server 没有斜杠命令；选了
//!   Skill 时，消息里多带一项 `{"type":"skill","name","path"}`（[`crate::chat::Input::Skill`]）。

use winc_config::Json;

/// 一个可以用 `/` 补全的命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    /// 名字，不带 `/`。
    pub name: String,
    /// 一句说明。
    pub description: String,
    /// 参数提示，没有时为空。
    pub hint: String,
    /// Codex 的 Skill 文件路径；Claude 的命令为 `None`。
    pub skill: Option<String>,
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

/// Claude `initialize` 答复里的 `commands`。
pub(crate) fn claude(body: &Json) -> Vec<SlashCommand> {
    let commands = body.get("commands").and_then(Json::as_array).unwrap_or(&[]);
    commands
        .iter()
        .filter_map(|command| {
            let name = text(command, "name").trim();
            // 以 `__` 开头的是 Claude Code 内部用的。
            if name.is_empty() || name.starts_with("__") {
                return None;
            }
            let description = text(command, "description");
            let ending = text(command, "descriptionEnding");
            let description = description.strip_suffix(ending).unwrap_or(description);
            Some(SlashCommand {
                name: name.to_owned(),
                description: description.trim().to_owned(),
                hint: text(command, "argumentHint").trim().to_owned(),
                skill: None,
            })
        })
        .collect()
}

/// Codex `skills/list` 的答复：启用了的 Skills，同名的只留第一个。
pub(crate) fn codex(result: &Json) -> Vec<SlashCommand> {
    let mut out: Vec<SlashCommand> = Vec::new();
    let entries = result.get("data").and_then(Json::as_array).unwrap_or(&[]);
    for entry in entries {
        let skills = entry.get("skills").and_then(Json::as_array).unwrap_or(&[]);
        for skill in skills {
            let name = text(skill, "name").trim();
            let path = text(skill, "path");
            if name.is_empty()
                || path.is_empty()
                || skill.get("enabled") == Some(&Json::Bool(false))
                || out.iter().any(|c| c.name == name)
            {
                continue;
            }
            let face = skill.get("interface").unwrap_or(&Json::Null);
            let description = [
                text(face, "shortDescription"),
                text(skill, "shortDescription"),
                text(skill, "description"),
            ]
            .into_iter()
            .find(|d| !d.trim().is_empty())
            .unwrap_or("");
            out.push(SlashCommand {
                name: name.to_owned(),
                description: description.trim().to_owned(),
                hint: String::new(),
                skill: Some(path.to_owned()),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_commands_drop_internal_ones_and_the_source_suffix() {
        let body = Json::parse(
            r#"{"commands":[{"name":"compact","description":"Clear history but keep a summary","argumentHint":"<instructions>","descriptionEnding":""},{"name":"pdf","description":"Work with PDFs (user)","argumentHint":"","descriptionEnding":" (user)"},{"name":"__remote-workflow","description":"x"}]}"#,
        )
        .unwrap();
        let commands = claude(&body);
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].name, "compact");
        assert_eq!(commands[0].hint, "<instructions>");
        assert_eq!(commands[1].description, "Work with PDFs");
        assert!(commands.iter().all(|c| c.skill.is_none()));
    }

    #[test]
    fn codex_skills_skip_disabled_and_duplicate_names() {
        let result = Json::parse(
            r#"{"data":[{"cwd":"F:/w","errors":[],"skills":[{"name":"pdf","description":"long","interface":{"shortDescription":"PDF tools"},"path":"C:/s/pdf/SKILL.md","enabled":true,"scope":"user","pluginId":null},{"name":"off","description":"d","path":"C:/s/off/SKILL.md","enabled":false},{"name":"pdf","description":"again","path":"C:/t/SKILL.md","enabled":true}]}]}"#,
        )
        .unwrap();
        let skills = codex(&result);
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].description, "PDF tools");
        assert_eq!(skills[0].skill.as_deref(), Some("C:/s/pdf/SKILL.md"));
    }
}
