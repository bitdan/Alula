//! Pack only a single refresh of the control connection.
use std::collections::VecDeque;

use crate::limits::SEGMENT_BODY;
use crate::write::Object;

pub(crate) use crate::wire::BATCH_LIMIT as COUNT;
const EMPTY: &str = r#"{"t":"batch","messages":[]}"#;

/// The queue contains only events. Keep singletons and large events unchanged.
pub(crate) fn pack(events: &mut VecDeque<String>, limit: usize) {
    let limit = limit.min(COUNT);
    if limit < 2 || events.len() < 2 {
        return;
    }
    let mut input = std::mem::take(events);
    while let Some(first) = input.pop_front() {
        let mut bytes = EMPTY.len() + first.len();
        let mut group = vec![first];
        while group.len() < limit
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
    fn respects_negotiated_limit() {
        let mut events: VecDeque<_> = (0..5).map(|n| n.to_string()).collect();
        pack(&mut events, 1);
        assert_eq!(events.len(), 5);
        pack(&mut events, 2);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0], r#"{"t":"batch","messages":[0,1]}"#);
        assert_eq!(events[1], r#"{"t":"batch","messages":[2,3]}"#);
        assert_eq!(events[2], "4");
    }

    #[test]
    fn preserves_order_and_splits_at_both_limits() {
        let mut events: VecDeque<_> = (0..=COUNT).map(|n| n.to_string()).collect();
        pack(&mut events, usize::MAX);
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
            pack(&mut values, COUNT);
            assert_eq!(values.len(), 1 + extra);
            if extra == 0 {
                assert_eq!(values[0].len(), SEGMENT_BODY);
            }
        }
    }
}
