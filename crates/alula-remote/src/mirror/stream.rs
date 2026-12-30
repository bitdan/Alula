use super::{Batch, entry_id};
use crate::codec::TextAppend;

impl Batch {
    pub(crate) fn protobuf(&self, session: &str) -> Option<Vec<u8>> {
        let [change] = self.append.as_slice() else {
            return None;
        };
        let shown = &change.item.shown;
        if self.reset
            || !self.entries.is_empty()
            || shown.detail().is_some()
            || shown.text.cut().is_some()
        {
            return None;
        }
        TextAppend {
            session,
            r#gen: &self.chain,
            rev: self.rev,
            id: &entry_id(change.item.at),
            base: change.base,
            entry_rev: change.item.rev,
            text: shown.text.text.get(change.text..)?,
        }
        .encode()
    }
}
