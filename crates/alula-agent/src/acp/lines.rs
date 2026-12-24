//! 限制单条消息的内存占用。超长时结束连接，不能跳过审批或响应后继续等它。
use std::io::{self, BufRead, Read};

pub(crate) const LIMIT: usize = 16 * 1024 * 1024;

pub(crate) fn next(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    let n = reader.take(LIMIT as u64 + 1).read_line(&mut line)?;
    if n > LIMIT {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok((n != 0).then_some(line))
}
