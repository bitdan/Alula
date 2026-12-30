//! 原图提供给系统分享面板。查看器销毁或下一次分享时解除事件订阅。
use std::path::Path;

use winc_i18n::t;
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{StorageFile, Streams::RandomAccessStreamReference};
use windows::Win32::{Foundation::HWND, UI::Shell::IDataTransferManagerInterop};
use windows::core::{HSTRING, Result, factory};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::App;

#[derive(Debug)]
pub(super) struct Sharing(DataTransferManager, i64);

impl Drop for Sharing {
    fn drop(&mut self) {
        let _ = self.0.RemoveDataRequested(self.1);
    }
}

impl App {
    pub(super) fn share_picture(&mut self) {
        let Some(path) = self.viewed_file() else {
            return;
        };
        let Some(viewer) = self.overlays.picture.as_mut() else {
            return;
        };
        viewer.sharing = None;
        viewer.sharing = self.window.handle.as_ref().and_then(|window| {
            let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
                return None;
            };
            show(HWND(handle.hwnd.get() as _), &path).ok()
        });
        if viewer.sharing.is_none() {
            viewer.note = Some(t!("agent-picture-share-failed").to_owned());
        }
    }
}

#[allow(unsafe_code)]
fn show(hwnd: HWND, path: &Path) -> Result<Sharing> {
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    // SAFETY: 在拥有此窗口的 UI 线程上调用，窗口在调用期间存活。
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
    let bitmap = RandomAccessStreamReference::CreateFromFile(&file)?;
    let title = HSTRING::from(super::save_name(path));
    let handler =
        TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
            let data = args.ok()?.Request()?.Data()?;
            data.Properties()?.SetTitle(&title)?;
            data.SetBitmap(&bitmap)
        });
    let token = manager.DataRequested(&handler)?;
    let guard = Sharing(manager, token);
    // SAFETY: 同上，订阅在系统请求数据期间保持有效。
    unsafe { interop.ShowShareUIForWindow(hwnd)? };
    Ok(guard)
}
