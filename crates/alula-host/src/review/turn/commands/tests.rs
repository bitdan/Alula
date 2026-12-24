//! 在临时目录里走完一轮：开始、像命令那样直接改磁盘、结束，看改动记成什么样、能不能丢弃。

use super::*;

#[test]
fn renames_pair_by_content() {
    assert!(renamed("a\nb\nc\nd\n", "a\nb\nC\nd\n"));
    assert!(!renamed("a\nb\nc\nd\n", "x\ny\nz\nd\n"));
    assert!(!renamed("", ""));
}
