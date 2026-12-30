//! 先在原文里识别网址，再把它映射到每个折行。折行时不会把一段地址当作完整链接打开。

use std::ops::Range;

use super::*;

fn addresses(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut next = 0;
    for (start, _) in text.match_indices(['h', 'H']) {
        if start < next
            || text[..start].ends_with(|c: char| c.is_ascii_alphanumeric() || "_+./@:-".contains(c))
        {
            continue;
        }
        let rest = &text[start..];
        let Some(prefix) = ["https://", "http://"].into_iter().find(|s| {
            rest.get(..s.len())
                .is_some_and(|part| part.eq_ignore_ascii_case(s))
        }) else {
            continue;
        };
        let body = &rest[prefix.len()..];
        let stop = body
            .find(|c: char| {
                c.is_whitespace()
                    || c.is_control()
                    || "<>\"'\\{}，。！？；：（）【】《》“”‘’、".contains(c)
                    || c == '`'
            })
            .unwrap_or(body.len());
        let mut url = &body[..stop];
        next = start + prefix.len() + stop;
        let mut parens = url
            .matches(')')
            .count()
            .saturating_sub(url.matches('(').count());
        let mut brackets = url
            .matches(']')
            .count()
            .saturating_sub(url.matches('[').count());
        url = url.trim_end_matches(|c| match c {
            ')' if parens > 0 => {
                parens -= 1;
                true
            }
            ']' if brackets > 0 => {
                brackets -= 1;
                true
            }
            _ => matches!(c, '.' | ',' | ';' | ':' | '!' | '?'),
        });
        let authority = url.split(['/', '?', '#']).next().unwrap_or_default();
        if !authority.contains('@')
            && authority.starts_with(|c: char| c.is_alphanumeric() || c == '[')
        {
            found.push(start..start + prefix.len() + url.len());
        }
    }
    found
}

pub(super) const CARD: f32 = 32.0;

pub(super) fn first(text: &str) -> Option<&str> {
    addresses(text).into_iter().next().map(|range| &text[range])
}

pub(super) fn preview(text: &str) -> Option<&str> {
    let end = text
        .char_indices()
        .nth(TEXT_CHARS + 1)
        .map_or(text.len(), |(i, _)| i);
    let range = addresses(&text[..end]).into_iter().next()?;
    (range.end < end || end == text.len()).then(|| &text[range])
}

pub(super) fn label(url: &str) -> &str {
    url.split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
}

pub(super) fn card(pen: &mut Pen<'_, '_>, url: &str, rect: Rect, clip: Rect) {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let hit = rect.intersect(clip);
    if hit.w <= 0.0 || hit.h <= 0.0 {
        return;
    }
    pen.frame.rect_clipped(rect, 5.0, p.editor_bg, clip);
    let title = ellipsize(
        pen.frame,
        label(url),
        pen.app.fonts.ui_small,
        (rect.w - 12.0).max(0.0),
    );
    ui_text_small(
        pen.frame,
        pen.app,
        rect.x + 6.0,
        rect,
        &title,
        p.accent,
        clip,
    );
    pen.hits.push((hit, TransferHit::Link(url.to_owned())));
}

pub(super) fn draw(
    pen: &mut Pen<'_, '_>,
    bubble: &Bubble<'_>,
    x: f32,
    right: f32,
    mut y: f32,
    clip: Rect,
) -> f32 {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let mut text = String::new();
    let mut links = Vec::new();
    if let Goods::Text(raw) = &bubble.record.goods {
        // 多读一个字符，截断的地址不可点击。与 lay_out 的制表符宽度保持一致。
        let end = raw
            .char_indices()
            .nth(TEXT_CHARS + 1)
            .map_or(raw.len(), |(i, _)| i);
        if raw[..end].contains("://") {
            text = raw[..end].replace('\t', "    ");
            links = addresses(&text);
            links.retain(|link| link.end < text.len() || end == raw.len());
        }
    }
    let mut offset = 0;
    for line in &bubble.lines {
        let row = Rect::new(x, y, right - x, LINE);
        y += LINE;
        let visible = line.strip_suffix('…').unwrap_or(line);
        let Some(skip) = text[offset..].find(visible) else {
            ui_text(pen.frame, pen.app, x, row, line, p.text, clip);
            continue;
        };
        let start = offset + skip;
        offset = start + visible.len();
        let mut left = x;
        let mut at = 0;
        for link in &links {
            if link.end <= start || link.start >= offset {
                continue;
            }
            let from = link.start.saturating_sub(start);
            let to = link.end.min(offset) - start;
            left = ui_text(pen.frame, pen.app, left, row, &line[at..from], p.text, clip);
            let last = ui_text(
                pen.frame,
                pen.app,
                left,
                row,
                &line[from..to],
                p.accent,
                clip,
            );
            let rect = Rect::new(left, row.y, last - left, LINE);
            let hit = rect.intersect(clip);
            if hit.w > 0.0 && hit.h > 0.0 {
                pen.frame.rect_clipped(
                    Rect::new(left, row.bottom() - 1.0, rect.w, 1.0),
                    0.0,
                    p.accent,
                    clip,
                );
                pen.hits
                    .push((hit, TransferHit::Link(text[link.clone()].to_owned())));
            }
            left = last;
            at = to;
        }
        ui_text(pen.frame, pen.app, left, row, &line[at..], p.text, clip);
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_keeps_destination_but_hides_parameters_and_skips_partial_urls() {
        let url = preview("看 https://example.org:8080/a?q=secret#here").unwrap();
        assert_eq!(label(url), "example.org:8080/a");
        assert!(url.ends_with("?q=secret#here"));
        assert!(preview(&format!("https://example.org/{}", "a".repeat(TEXT_CHARS))).is_none());
    }

    #[test]
    fn multiple_addresses_keep_balanced_parentheses_and_drop_punctuation() {
        let line = "看（https://example.com/a_(b)），再看 HTTP://localhost:8080/a?b=1#c.";
        let found: Vec<_> = addresses(line)
            .into_iter()
            .map(|range| &line[range])
            .collect();
        assert_eq!(
            found,
            ["https://example.com/a_(b)", "HTTP://localhost:8080/a?b=1#c"]
        );
    }

    #[test]
    fn no_local_files_credentials_or_empty_hosts() {
        assert!(
            addresses(
                "file:///x data:text javascript:https://x ftp://a myhttps://x http:///x https://user@host"
            )
            .is_empty()
        );
    }
}
