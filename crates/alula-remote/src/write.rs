//! 写 JSON 和截断文字。
//!
//! 对话内容直接写进输出，不先拼成 [`winc_config::Json`] 再复制一遍。

/// 字符串里的这个字节写成 JSON 以后占几个字节。
fn cost(byte: u8) -> usize {
    match byte {
        b'"' | b'\\' | b'\n' | b'\r' | b'\t' => 2,
        0..0x20 => 6,
        _ => 1,
    }
}

/// `text` 写成 JSON 字符串以后的字节数，不含引号。
pub(crate) fn quoted_len(text: &str) -> usize {
    text.bytes().map(cost).sum()
}

/// 把 `text` 写成带引号的 JSON 字符串。
pub(crate) fn quote_into(out: &mut String, text: &str) {
    use std::fmt::Write;

    out.push('"');
    let mut plain = 0;
    for (at, byte) in text.bytes().enumerate() {
        if cost(byte) == 1 {
            continue;
        }
        // 要转义的都是单字节字符，前后都是字符边界。
        out.push_str(&text[plain..at]);
        plain = at + 1;
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            _ => {
                let _ = write!(out, "\\u{byte:04x}");
            }
        }
    }
    out.push_str(&text[plain..]);
    out.push('"');
}

/// 逐项写出的 JSON 对象。
pub(crate) struct Object(String);

impl Object {
    pub(crate) fn new() -> Self {
        Self("{".to_owned())
    }

    /// 写好的文字，后面还能接着写（见 [`Object::resume`]）。
    pub(crate) fn unfinished(self) -> String {
        self.0
    }

    /// 接着写 [`Object::unfinished`] 留下的。
    pub(crate) fn resume(text: String) -> Self {
        Self(text)
    }

    fn key(&mut self, key: &str) -> &mut String {
        if !self.0.ends_with('{') {
            self.0.push(',');
        }
        self.0.push('"');
        self.0.push_str(key);
        self.0.push_str("\":");
        &mut self.0
    }

    pub(crate) fn text(mut self, key: &str, value: &str) -> Self {
        quote_into(self.key(key), value);
        self
    }

    /// 没有值时不写这一项。
    pub(crate) fn maybe_text(self, key: &str, value: Option<&str>) -> Self {
        match value {
            Some(value) => self.text(key, value),
            None => self,
        }
    }

    pub(crate) fn number(self, key: &str, value: u64) -> Self {
        self.raw(key, &value.to_string())
    }

    /// 没有值时不写这一项。
    pub(crate) fn maybe_number(self, key: &str, value: Option<u64>) -> Self {
        match value {
            Some(value) => self.number(key, value),
            None => self,
        }
    }

    pub(crate) fn flag(self, key: &str, value: bool) -> Self {
        self.raw(key, if value { "true" } else { "false" })
    }

    /// `value` 已经是 JSON。
    pub(crate) fn raw(mut self, key: &str, value: &str) -> Self {
        self.key(key).push_str(value);
        self
    }

    /// `value` 已经是 JSON。
    pub(crate) fn maybe_raw(self, key: &str, value: Option<String>) -> Self {
        match value {
            Some(value) => self.raw(key, &value),
            None => self,
        }
    }

    /// `items` 的每一项已经是 JSON。
    pub(crate) fn list<T: AsRef<str>>(
        mut self,
        key: &str,
        items: impl IntoIterator<Item = T>,
    ) -> Self {
        let out = self.key(key);
        out.push('[');
        for (n, item) in items.into_iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            out.push_str(item.as_ref());
        }
        out.push(']');
        self
    }

    pub(crate) fn texts<'a>(self, key: &str, items: impl IntoIterator<Item = &'a str>) -> Self {
        self.list(key, items.into_iter().map(quoted))
    }

    pub(crate) fn done(mut self) -> String {
        self.0.push('}');
        self.0
    }
}

/// 真的才写。
pub(crate) fn if_so(out: Object, key: &str, on: bool) -> Object {
    match on {
        true => out.flag(key, true),
        false => out,
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    quote_into(&mut out, text);
    out
}

/// `text` 开头的最多 `limit` 个字节，按字符边界截断。
pub(crate) fn clip(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `text` 开头的一段，写成 JSON 以后最多 `limit` 个字节。
pub(crate) fn clip_quoted(text: &str, limit: usize) -> &str {
    let mut used = 0;
    for (at, byte) in text.bytes().enumerate() {
        used += cost(byte);
        if used > limit {
            return clip(text, at);
        }
    }
    text
}

/// 只用来显示一行的文字：太长时截断，末尾加「…」。
pub(crate) fn clip_line(text: &str, limit: usize) -> std::borrow::Cow<'_, str> {
    match clip(text, limit) {
        whole if whole.len() == text.len() => whole.into(),
        _ => format!("{}…", clip(text, limit - '…'.len_utf8())).into(),
    }
}
