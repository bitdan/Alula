//! Claude 的 `system` 消息和额度通知：会话建立、权限模式、压缩、重试、警告、hook 出错。
//!
//! 同样的提示一个进程里只说一次：`init` 每一轮都来，额度通知每次请求都来。

use winc_config::Json;

use super::{Session, field};
use crate::chat::{Event, Handled, RateLimit};

/// 提示最多这么多字符。
const HINT_LIMIT: usize = 300;

impl Session {
    pub(super) fn system(&mut self, message: &Json, out: &mut Handled) {
        if self.background(message, out) {
            return;
        }
        let text = |key: &str| field(message, key);
        match text("subtype") {
            "init" => {
                self.started = true;
                out.events.push(Event::Ready {
                    model: text("model").to_owned(),
                });
                if !text("session_id").is_empty() {
                    out.events
                        .push(Event::Session(text("session_id").to_owned()));
                }
                let servers = message.get("mcp_servers").and_then(Json::as_array);
                for server in servers.unwrap_or(&[]) {
                    if field(server, "status") == "failed" {
                        self.hint("mcp", field(server, "name"), Event::McpStartupFailed, out);
                    }
                }
            }
            "status" => self.status(message, out),
            // 新版本在它之前已经用 `status` 说过压缩完了。
            "compact_boundary" if !std::mem::take(&mut self.compacted) => {
                out.events.push(Event::Compaction(true));
            }
            "api_retry" => {
                let number = |key: &str| message.get(key).and_then(Json::as_number);
                let mut why = text("error").to_owned();
                // 没连上时没有状态码。
                if let Some(status) = number("error_status") {
                    why.push_str(&format!(" ({status})"));
                }
                if let (Some(attempt), Some(max)) = (number("attempt"), number("max_retries")) {
                    why.push_str(&format!(" {attempt}/{max}"));
                }
                let cause = crate::failure::claude(message);
                out.events.extend(cause.map(Event::Cause));
                out.events.push(Event::Retrying(why));
            }
            // 启动时的警告多半和这次对话无关（例如 hook 用了哪个 shell），会话建立以后的才说。
            "informational" if self.started && matches!(text("level"), "warning" | "error") => {
                self.hint("info", text("content"), Event::Hint, out);
            }
            "hook_response" if self.started && text("outcome") == "error" => {
                let why = match text("stderr").trim() {
                    "" => text("output"),
                    why => why,
                };
                let line = format!("{}: {why}", text("hook_name"));
                self.hint("hook", &line, Event::Hint, out);
            }
            _ => {}
        }
    }

    fn status(&mut self, message: &Json, out: &mut Handled) {
        let mode = field(message, "permissionMode");
        if !mode.is_empty() {
            out.events.push(Event::ModeChanged(mode.to_owned()));
        }
        if field(message, "status") == "compacting" {
            self.compacted = false;
            out.events.push(Event::Compaction(false));
        }
        match field(message, "compact_result") {
            "success" => {
                self.compacted = true;
                out.events.push(Event::Compaction(true));
            }
            "failed" => out
                .events
                .push(Event::Error(field(message, "compact_error").to_owned())),
            _ => {}
        }
    }

    /// 额度快用完（`allowed_warning`）或用完了（`rejected`）。
    pub(super) fn rate_limit(&mut self, info: &Json, out: &mut Handled) {
        // 各种额度的用量：每次请求都报，`unifiedWindows` 里每种一项。
        let parse = |window: &str, w: &Json| RateLimit {
            window: window.to_owned(),
            used: w.get("utilization").and_then(Json::as_number),
            resets: w
                .get("resetsAt")
                .and_then(Json::as_number)
                .map(|at| at as u64),
            rejected: field(w, "status") == "rejected",
        };
        let mut quota = Vec::new();
        if let Some(windows) = info.get("unifiedWindows").and_then(Json::as_object) {
            quota.extend(
                windows
                    .iter()
                    .map(|(key, w)| parse(key, w))
                    .filter(|w| w.used.is_some() || w.rejected),
            );
        }
        let window = field(info, "rateLimitType");
        let current = parse(window, info);
        if !window.is_empty()
            && (current.used.is_some() || current.rejected)
            && !quota.iter().any(|w| w.window == window)
        {
            quota.push(current.clone());
        }
        if !quota.is_empty() {
            out.events.push(Event::Quota(quota));
        }
        let status = field(info, "status");
        if !matches!(status, "allowed_warning" | "rejected") {
            return;
        }
        let step = info
            .get("surpassedThreshold")
            .and_then(Json::as_number)
            .unwrap_or(0.0);
        let key = format!("{window} {status} {step}");
        if self.said.insert(("limit", key)) {
            out.events.push(Event::RateLimit(current));
        }
    }

    fn hint(
        &mut self,
        kind: &'static str,
        text: &str,
        event: fn(String) -> Event,
        out: &mut Handled,
    ) {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let line: String = line.chars().take(HINT_LIMIT).collect();
        if !line.is_empty() && self.said.insert((kind, line.clone())) {
            out.events.push(event(line));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::chat::{Event, Protocol};

    #[test]
    fn every_rate_limit_event_reports_both_windows() {
        let mut session = super::Session::default();
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1797573600,"rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":0.27,"resetsAt":1797573600,"status":"allowed"},"seven_day":{"utilization":0.16,"resetsAt":1798117200,"status":"allowed"}}}}"#;
        let events = Protocol::handle(&mut session, line).events;
        let [Event::Quota(quota)] = &events[..] else {
            panic!("{events:?}");
        };
        let windows: Vec<_> = quota.iter().map(|q| (q.window.as_str(), q.used)).collect();
        assert_eq!(
            windows,
            [("five_hour", Some(0.27)), ("seven_day", Some(0.16))]
        );
        assert_eq!(quota[1].resets, Some(1_798_117_200));
    }
}
