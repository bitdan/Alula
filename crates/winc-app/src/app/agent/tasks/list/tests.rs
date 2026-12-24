use super::*;

#[test]
fn every_word_must_appear_in_the_title() {
    let titles = [
        "看看上游项目 Winc 有更新吗",
        "Fix the build",
        "winc 的终端滚动",
    ];
    let found = |query: &str| -> Vec<usize> {
        let words = Words::new(query);
        (titles.iter().enumerate())
            .filter(|(_, t)| words.all_in(t))
            .map(|(i, _)| i)
            .collect()
    };
    assert_eq!(found(""), [0, 1, 2]);
    assert_eq!(found("WINC"), [0, 2]);
    assert_eq!(found("winc 终端"), [2]);
    assert!(found("nothing").is_empty());
}
