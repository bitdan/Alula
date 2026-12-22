//! 出错的原因：从三家的错误里认出常见的几种，界面据此说清怎么处理。
//!
//! 先看结构化的字段（错误码、HTTP 状态、错误类型），没有时才看文字，而且只认各家程序里固定的
//! 句子。认不出的返回 `None`，由界面照原文显示，不猜。

use winc_config::Json;

/// 认得出的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// 找不到程序。
    NotInstalled,
    /// 没登录、登录过期，或者接口密钥无效。
    SignIn,
    /// 额度用完或余额不足。
    Quota,
    /// 请求太频繁，或服务暂时出错。
    Busy,
    /// 连不上服务（网络、代理、接口地址）。
    Network,
    /// 模型不存在或没有权限用它。
    Model,
    /// 服务拒绝了请求（403）：账号、地区、代理都可能，具体看原文。
    Forbidden,
    /// 超出了模型的上下文。
    Context,
    /// 程序中途退出。
    Exited,
}

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn number(json: &Json, key: &str) -> Option<u16> {
    let n = json.get(key).and_then(Json::as_number)?;
    (0.0..1000.0).contains(&n).then_some(n as u16)
}

/// 按 HTTP 状态认。404 可能是模型不存在，也可能是接口地址写错，单看状态分不清。
fn http(status: u16) -> Option<Cause> {
    match status {
        401 => Some(Cause::SignIn),
        402 => Some(Cause::Quota),
        403 => Some(Cause::Forbidden),
        407 => Some(Cause::Network),
        429 | 500..=599 => Some(Cause::Busy),
        _ => None,
    }
}

/// 接口返回的错误码或类型（OpenAI、Anthropic、Gemini）。
fn code(code: &str) -> Option<Cause> {
    match code {
        "invalid_api_key" | "authentication_error" | "UNAUTHENTICATED" => Some(Cause::SignIn),
        "insufficient_quota" | "usage_limit_reached" | "billing_error" => Some(Cause::Quota),
        "model_not_found" => Some(Cause::Model),
        "context_length_exceeded" => Some(Cause::Context),
        "rate_limit_error" | "rate_limit_exceeded" | "overloaded_error" => Some(Cause::Busy),
        _ => None,
    }
}

/// Claude 的 `result`、出错时的 `assistant` 消息，以及 `api_retry` 通知。
pub(crate) fn claude(message: &Json) -> Option<Cause> {
    let status = number(message, "api_error_status").or_else(|| number(message, "error_status"));
    let params = message.get("api_error_params").unwrap_or(&Json::Null);
    if text(message, "terminal_reason") == "prompt_too_long" || params.get("context_full").is_some()
    {
        return Some(Cause::Context);
    }
    match text(message, "api_error") {
        "no_credential" => return Some(Cause::SignIn),
        "connection_failed" => return Some(Cause::Network),
        _ => {}
    }
    // 没连上时没有状态码。
    if text(message, "subtype") == "api_retry" && status.is_none() {
        return Some(Cause::Network);
    }
    let said = said(message);
    match text(message, "error") {
        // 403 也归在这一类，但重新登录不一定有用。
        "authentication_failed" if status == Some(403) => return Some(Cause::Forbidden),
        "authentication_failed" => return Some(Cause::SignIn),
        "oauth_org_not_allowed" => return Some(Cause::Forbidden),
        "billing_error" => return Some(Cause::Quota),
        "model_not_found" => return Some(Cause::Model),
        "overloaded" => return Some(Cause::Busy),
        _ => {}
    }
    // 订阅的额度用完也是 429，只有文字能和请求太频繁分开；这几句是 Claude Code 里固定的。
    if (said.starts_with("You've hit your") && said.contains("limit"))
        || said.starts_with("You're out of extra usage")
    {
        return Some(Cause::Quota);
    }
    // 旧版本没有 `terminal_reason`。
    if said.starts_with("Prompt is too long") {
        return Some(Cause::Context);
    }
    code(text(message, "api_error_type")).or_else(|| status.and_then(http))
}

/// Claude 说的那句话：`result` 里直接是文字，`assistant` 里在第一个内容块。
fn said(message: &Json) -> &str {
    let content = message.get("message").and_then(|m| m.get("content"));
    match content.and_then(Json::as_array).and_then(|c| c.first()) {
        Some(block) => text(block, "text"),
        None => text(message, "result"),
    }
}

/// Codex 的 `TurnError`（`error` 通知和 `turn/completed` 里都是它），或 JSON-RPC 的 `error`。
pub(crate) fn codex(error: &Json) -> Option<Cause> {
    let info = error.get("codexErrorInfo").unwrap_or(&Json::Null);
    if let Some(info) = info.as_str() {
        match info {
            "contextWindowExceeded" => return Some(Cause::Context),
            "usageLimitExceeded"
            | "apiKeySpendLimitExceeded"
            | "projectSpendLimitExceeded"
            | "organizationSpendLimitExceeded"
            | "gatewaySpendLimitExceeded" => return Some(Cause::Quota),
            "rateLimitExceeded" | "serverOverloaded" | "internalServerError" => {
                return Some(Cause::Busy);
            }
            "modelNotFound" => return Some(Cause::Model),
            "unauthorized" => return Some(Cause::SignIn),
            _ => {}
        }
    }
    const CONNECTION: [&str; 4] = [
        "httpConnectionFailed",
        "responseStreamConnectionFailed",
        "responseStreamDisconnected",
        "responseTooManyFailedAttempts",
    ];
    if let Some(detail) = CONNECTION.iter().find_map(|kind| info.get(kind)) {
        return match number(detail, "httpStatusCode") {
            Some(status) => http(status),
            None => Some(Cause::Network),
        };
    }
    // 下面两种只归在 `other` 里，句子是固定的。
    let said = text(error, "message");
    if said.contains("Please log out and sign in again") {
        Some(Cause::SignIn)
    } else if said.contains("model is not supported when using Codex") {
        Some(Cause::Model)
    } else {
        None
    }
}

/// Antigravity 把接口的错误写成一段回答，以这几种开头（1.6.1 实测）。后两句是程序里固定的整句。
pub(crate) const ANTIGRAVITY: [&str; 4] = [
    "⚠ agent executor error:",
    "⚠ request failed (code ",
    "⚠ There was a network issue connecting to the server",
    "⚠ Your account does not have access to this model",
];

/// Antigravity 的错误文字，形如 `request failed (code 401): {接口返回的内容}`。
pub(crate) fn antigravity(error: &str) -> Option<Cause> {
    let status = (error.split_once("(code ").or(error.split_once("(HTTP ")))
        .and_then(|(_, rest)| rest.split(')').next()?.trim().parse().ok());
    let body = error.find('{').and_then(|at| Json::parse(&error[at..]));
    let body = body.as_ref().and_then(|b| b.get("error"));
    let field = |key| body.map_or("", |b| text(b, key));
    let named = ["code", "type", "status"]
        .iter()
        .find_map(|key| code(field(key)));
    if named.is_some() {
        return named;
    }
    if error.starts_with("There was a network issue connecting to the server") {
        return Some(Cause::Network);
    }
    if error.starts_with("Your account does not have access to this model") {
        return Some(Cause::Model);
    }
    // Gemini 的密钥无效报 400，原因在 `details` 里；额度用完的几句话是程序里固定的。
    if error.contains("API_KEY_INVALID") {
        Some(Cause::SignIn)
    } else if ["individual quota reached", "third-party quota reached"]
        .iter()
        .any(|said| error.contains(said))
    {
        Some(Cause::Quota)
    } else if field("status") == "NOT_FOUND" && field("message").starts_with("models/") {
        Some(Cause::Model)
    } else {
        status.and_then(http)
    }
}

/// 隐去的内容换成它。
const HIDDEN: &str = "***";

/// 去掉错误文字里的密钥、令牌和网址里的账号密码，其余原样。
pub fn redact(error: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || "_-.+/=~%".contains(c);
    let mut out = String::with_capacity(error.len());
    let mut rest = error;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("://") {
            out.push_str("://");
            let host = after
                .find(|c: char| c.is_whitespace() || "/?#\"'".contains(c))
                .unwrap_or(after.len());
            rest = match after[..host].rfind('@') {
                Some(at) => {
                    out.push_str(HIDDEN);
                    &after[at..]
                }
                None => after,
            };
            continue;
        }
        if !word(c) {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        // 网址的 `://` 前面、`名字=值` 的等号处断开，分别处理。
        let end = rest
            .find(|c: char| !word(c) || c == '=')
            .unwrap_or(rest.len())
            .max(1);
        let (item, after) = rest.split_at(end);
        let named = secret_name(item);
        out.push_str(&if is_secret(item) {
            // 留下开头几个字母，看得出是哪一种。
            format!("{}{HIDDEN}", &item[..3])
        } else {
            item.to_owned()
        });
        rest = after;
        // `名字=值`、`"名字": "值"`、`Bearer 值`。
        let bearer = matches!(item, "Bearer" | "bearer" | "Basic");
        if named || bearer {
            let gap = rest
                .find(|c: char| !(c.is_whitespace() || "\"':=\\".contains(c)))
                .unwrap_or(rest.len());
            let value = &rest[gap..];
            let end = value.find(|c: char| !word(c)).unwrap_or(value.len());
            let (gap, value) = (&rest[..gap], &value[..end]);
            // 普通的句子（`Invalid token: expired`）不动。
            let given = bearer || gap.contains(['=', '"']);
            let random = value.len() >= 8 && value.contains(|c: char| c.is_ascii_digit());
            let joined = bearer || gap.contains([':', '=']);
            if joined && !matches!(value, "" | "Bearer" | "bearer" | "Basic") && (given || random) {
                out.push_str(gap);
                out.push_str(HIDDEN);
                rest = &rest[gap.len() + value.len()..];
            }
        }
    }
    out
}

/// 后面跟着的值是秘密的名字。
fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "key",
        "token",
        "secret",
        "password",
        "authorization",
        "cookie",
    ]
    .iter()
    .any(|end| name.ends_with(end))
}

/// 看样子就是密钥或令牌。
fn is_secret(word: &str) -> bool {
    const STARTS: [&str; 10] = [
        "sk-",
        "sk_",
        "rk-",
        "AIza",
        "eyJ",
        "ghp_",
        "gho_",
        "ya29.",
        "xox",
        "github_pat_",
    ];
    word.len() >= 12 && STARTS.iter().any(|start| word.starts_with(start))
}

#[cfg(test)]
#[path = "failure/tests.rs"]
mod tests;
