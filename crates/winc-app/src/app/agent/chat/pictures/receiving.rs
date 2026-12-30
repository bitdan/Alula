//! 新一档预览还没解好时，继续画上一档。临时图片和收好的文件不共用编号。
use alula_host::phone::transfer::Record;

use super::{App, ChatPictures, Seen, Thumb};

impl App {
    pub(crate) fn receiving_thumb(
        &mut self,
        key: &str,
        count: usize,
        record: &Record,
    ) -> (String, Seen) {
        let id = format!("receiving/{count}/{key}");
        let snapshot = record.clone();
        let seen = self.cached_thumb(&id, move |_, _| snapshot.partial_thumbnail());
        if !matches!(seen, Seen::Ready(_))
            && let Some(previous) = self.agent.view.pictures.previous(key, count)
        {
            return previous;
        }
        (id, seen)
    }
}

impl ChatPictures {
    fn previous(&mut self, key: &str, mut count: usize) -> Option<(String, Seen)> {
        while count > 32 << 10 {
            count /= 2;
            let id = format!("receiving/{count}/{key}");
            if let Some(Thumb::Ready(pixels)) = self.thumbs.get(&id) {
                self.used.insert(id.clone());
                return Some((id, Seen::Ready(pixels.clone())));
            }
        }
        None
    }
}

#[test]
fn previous_preview_stays_with_its_transfer() {
    let mut pictures = ChatPictures::default();
    let id = "receiving/32768/transfer/a".to_owned();
    let pixels = super::Pixels {
        width: 1,
        height: 1,
        rgba: vec![255; 4],
    };
    pictures
        .thumbs
        .insert(id.clone(), Thumb::Ready(pixels.into()));
    pictures
        .thumbs
        .insert("receiving/65536/transfer/a".into(), Thumb::Loading);
    assert!(pictures.previous("transfer/b", 131072).is_none());
    assert!(pictures.previous("transfer/a", 32768).is_none());
    assert_eq!(pictures.previous("transfer/a", 131072).unwrap().0, id);
    assert!(pictures.used.contains(&id));
}
