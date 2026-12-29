//! Pack only a single refresh of a negotiated control connection.
use std::collections::VecDeque;

use crate::limits::SEGMENT_BODY;
use crate::write::Object;

pub(crate) const COUNT: usize = 32;
const EMPTY: &str = r#"{"t":"batch","messages":[]}"#;

/// The queue contains only events. Keep singletons and large events unchanged.
pub(crate) fn pack(events: &mut VecDeque<String>) {
    if events.len() < 2 {
        return;
    }
    let mut input = std::mem::take(events);
    while let Some(first) = input.pop_front() {
        let mut bytes = EMPTY.len() + first.len();
        let mut group = vec![first];
        while group.len() < COUNT
            && input
                .front()
                .is_some_and(|s| bytes + 1 + s.len() <= SEGMENT_BODY)
        {
            let next = input.pop_front().unwrap();
            bytes += 1 + next.len();
            group.push(next);
        }
        if group.len() == 1 {
            events.push_back(group.pop().unwrap());
        } else {
            let json = Object::new()
                .text("t", "batch")
                .list("messages", group)
                .done();
            debug_assert_eq!(json.len(), bytes);
            events.push_back(json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_config::Json;

    #[test]
    fn preserves_order_and_splits_at_both_limits() {
        let mut events: VecDeque<_> = (0..=COUNT).map(|n| n.to_string()).collect();
        pack(&mut events);
        assert_eq!(events.len(), 2);
        let json = Json::parse(&events[0]).unwrap();
        assert_eq!(
            json.get("messages").unwrap().as_array().unwrap().len(),
            COUNT
        );
        assert_eq!(events[1], COUNT.to_string());
        for extra in 0..=1 {
            let large = format!("\"{}\"", "x".repeat(SEGMENT_BODY - EMPTY.len() - 4 + extra));
            let mut values = VecDeque::from([large, "1".to_owned()]);
            pack(&mut values);
            assert_eq!(values.len(), 1 + extra);
            if extra == 0 {
                assert_eq!(values[0].len(), SEGMENT_BODY);
            }
        }
    }
}
