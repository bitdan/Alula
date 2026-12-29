//! 设备聊天粘贴的截图在确认前只驻留内存，确认后和目标设备一起交给后台。
use super::*;
use crate::app::editor::clipboard::ClipImage;
use crate::app::terminal::local_paste;

pub(crate) struct Pasted(ClipImage);

impl std::fmt::Debug for Pasted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pasted")
    }
}

impl App {
    pub(in crate::app::agent) fn paste_into_transfer(&mut self, image: ClipImage) {
        if let Some(panel) = &mut self.agent.transfer
            && !panel.media
            && panel.device.is_some()
        {
            panel.error = None;
            panel.pasted = Some(Pasted(image));
        }
    }

    pub(super) fn send_pasted_image(
        &mut self,
        transfers: Transfers,
        device: String,
        image: Pasted,
    ) {
        let dir = local_paste::paste_dir().with_file_name("transfer");
        self.transfer_job(move || {
            let path = match local_paste::save(&dir, image.0) {
                Ok(path) => path,
                Err(error) => {
                    return TransferAnswer::Unsent(vec![t!(
                        "agent-chat-image-paste-failed",
                        error = error.to_string()
                    )]);
                }
            };
            let sent = transfers.send_files(&device, std::slice::from_ref(&path));
            if let Some(Err(problem)) = sent.first() {
                let _ = fs::remove_file(path);
                return TransferAnswer::Unsent(vec![unsent_text(problem)]);
            }
            TransferAnswer::Unsent(vec![])
        });
    }
}
