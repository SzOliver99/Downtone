use gpui_kit::Window;

/// Drag-and-drop events forwarded from native OS drag-and-drop hooks into the GPUI shell.
#[derive(Debug, Clone)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub enum PlatformDropEvent {
    Hover { count: usize, preview: String },
    Leave,
    Drop { urls: Vec<String> },
}

/// RAII handle keeping any native OS drop target registered for the lifetime of the window.
pub struct PlatformDropGuard {
    #[cfg(target_os = "windows")]
    hwnd: windows::Win32::Foundation::HWND,
}

#[cfg(target_os = "windows")]
impl Drop for PlatformDropGuard {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = windows::Win32::System::Ole::RevokeDragDrop(self.hwnd);
            }
        }
    }
}

/// Install a native OS drop target that accepts browser URL drags (`UniformResourceLocatorW`,
/// `CF_UNICODETEXT`, `CF_TEXT`) as well as dropped shortcut/list files (`CF_HDROP`).
///
/// On non-Windows platforms this returns `None`, and GPUI's built-in `on_drop::<ExternalPaths>`
/// handles dropped `.url` / `.desktop` / `.webloc` / `.txt` files.
#[cfg(target_os = "windows")]
pub fn install_platform_drop_target(
    window: &Window,
) -> Option<(
    PlatformDropGuard,
    async_channel::Receiver<PlatformDropEvent>,
)> {
    win_impl::install(window)
}

#[cfg(not(target_os = "windows"))]
pub fn install_platform_drop_target(
    _window: &Window,
) -> Option<(
    PlatformDropGuard,
    async_channel::Receiver<PlatformDropEvent>,
)> {
    None
}

#[cfg(target_os = "windows")]
mod win_impl {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HGLOBAL, HWND, POINTL, S_OK},
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            DataExchange::RegisterClipboardFormatW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{
                CF_HDROP, CF_TEXT, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
                IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{DragQueryFileW, HDROP},
    };
    use windows_core::{Ref, Result, implement, w};

    use super::{PlatformDropEvent, PlatformDropGuard};
    use crate::core::drop::{extract_urls_from_paths, extract_urls_from_text, format_drop_preview};

    #[implement(IDropTarget)]
    struct DowntoneDropTarget {
        tx: async_channel::Sender<PlatformDropEvent>,
        cf_url_w: u16,
        cf_url_a: u16,
        has_valid_urls: AtomicBool,
    }

    impl DowntoneDropTarget {
        fn new(tx: async_channel::Sender<PlatformDropEvent>) -> Self {
            let cf_url_w =
                unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16;
            let cf_url_a = unsafe { RegisterClipboardFormatW(w!("UniformResourceLocator")) } as u16;
            Self {
                tx,
                cf_url_w,
                cf_url_a,
                has_valid_urls: AtomicBool::new(false),
            }
        }

        fn extract_urls(&self, data_obj: &IDataObject) -> Vec<String> {
            // 1. Browser Unicode URL drag (Chrome, Edge, Firefox, Brave, Opera, Arc)
            if self.cf_url_w != 0
                && let Some(text) = read_hglobal_utf16(data_obj, self.cf_url_w)
            {
                let urls = extract_urls_from_text(&text);
                if !urls.is_empty() {
                    return urls;
                }
            }

            // 2. Browser ANSI/UTF-8 URL drag
            if self.cf_url_a != 0
                && let Some(text) = read_hglobal_bytes_text(data_obj, self.cf_url_a)
            {
                let urls = extract_urls_from_text(&text);
                if !urls.is_empty() {
                    return urls;
                }
            }

            // 3. Plain Unicode text drag (selected link/URL from any app or browser)
            if let Some(text) = read_hglobal_utf16(data_obj, CF_UNICODETEXT.0) {
                let urls = extract_urls_from_text(&text);
                if !urls.is_empty() {
                    return urls;
                }
            }

            // 4. Plain ANSI/UTF-8 text drag
            if let Some(text) = read_hglobal_bytes_text(data_obj, CF_TEXT.0) {
                let urls = extract_urls_from_text(&text);
                if !urls.is_empty() {
                    return urls;
                }
            }

            // 5. Dropped files (.url shortcuts, .desktop, .webloc, .txt / .m3u link lists)
            if let Some(paths) = read_hdrop_paths(data_obj) {
                let urls = extract_urls_from_paths(&paths);
                if !urls.is_empty() {
                    return urls;
                }
            }

            Vec::new()
        }
    }

    #[allow(non_snake_case)]
    impl IDropTarget_Impl for DowntoneDropTarget_Impl {
        fn DragEnter(
            &self,
            pdataobj: Ref<IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            _pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            let urls = pdataobj
                .as_ref()
                .map(|obj| self.extract_urls(obj))
                .unwrap_or_default();

            let valid = !urls.is_empty();
            self.has_valid_urls.store(valid, Ordering::SeqCst);

            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = if valid {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }

            if valid {
                let preview = format_drop_preview(&urls);
                let _ = self.tx.try_send(PlatformDropEvent::Hover {
                    count: urls.len(),
                    preview,
                });
            }

            Ok(())
        }

        fn DragOver(
            &self,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            _pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            if !pdweffect.is_null() {
                let valid = self.has_valid_urls.load(Ordering::SeqCst);
                unsafe {
                    *pdweffect = if valid {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }
            Ok(())
        }

        fn DragLeave(&self) -> Result<()> {
            let was_valid = self.has_valid_urls.swap(false, Ordering::SeqCst);
            if was_valid {
                let _ = self.tx.try_send(PlatformDropEvent::Leave);
            }
            Ok(())
        }

        fn Drop(
            &self,
            pdataobj: Ref<IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            _pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            self.has_valid_urls.store(false, Ordering::SeqCst);

            let urls = pdataobj
                .as_ref()
                .map(|obj| self.extract_urls(obj))
                .unwrap_or_default();

            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = if urls.is_empty() {
                        DROPEFFECT_NONE
                    } else {
                        DROPEFFECT_COPY
                    };
                }
            }

            if urls.is_empty() {
                let _ = self.tx.try_send(PlatformDropEvent::Leave);
            } else {
                let _ = self.tx.try_send(PlatformDropEvent::Drop { urls });
            }

            Ok(())
        }
    }

    pub fn install(
        window: &Window,
    ) -> Option<(
        PlatformDropGuard,
        async_channel::Receiver<PlatformDropEvent>,
    )> {
        let raw_handle = HasWindowHandle::window_handle(window).ok()?.as_raw();
        let RawWindowHandle::Win32(win32) = raw_handle else {
            return None;
        };
        let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
        if hwnd.is_invalid() {
            return None;
        }

        let (tx, rx) = async_channel::bounded(64);
        let drop_target: IDropTarget = DowntoneDropTarget::new(tx).into();

        unsafe {
            // Replace GPUI's default CF_HDROP-only drop target with our URL + file drop target.
            let _ = RevokeDragDrop(hwnd);
            RegisterDragDrop(hwnd, &drop_target).ok()?;
        }

        Some((PlatformDropGuard { hwnd }, rx))
    }

    fn formatetc_hglobal(cf_format: u16) -> FORMATETC {
        FORMATETC {
            cfFormat: cf_format,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    fn read_hglobal_bytes(data_obj: &IDataObject, cf_format: u16) -> Option<Vec<u8>> {
        let fmt = formatetc_hglobal(cf_format);
        unsafe {
            if data_obj.QueryGetData(&fmt) != S_OK {
                return None;
            }
            let mut medium = data_obj.GetData(&fmt).ok()?;
            let result = if (medium.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
                None
            } else {
                let hglobal: HGLOBAL = medium.u.hGlobal;
                if hglobal.is_invalid() {
                    None
                } else {
                    let byte_len = GlobalSize(hglobal);
                    let ptr = GlobalLock(hglobal);
                    let bytes = if ptr.is_null() || byte_len == 0 {
                        None
                    } else {
                        Some(std::slice::from_raw_parts(ptr as *const u8, byte_len).to_vec())
                    };
                    if !ptr.is_null() {
                        let _ = GlobalUnlock(hglobal);
                    }
                    bytes
                }
            };
            ReleaseStgMedium(&mut medium);
            result
        }
    }

    fn read_hglobal_utf16(data_obj: &IDataObject, cf_format: u16) -> Option<String> {
        let bytes = read_hglobal_bytes(data_obj, cf_format)?;
        if bytes.len() < 2 {
            return None;
        }
        let mut units = Vec::with_capacity(bytes.len() / 2);
        for chunk in bytes.chunks_exact(2) {
            let unit = u16::from_le_bytes([chunk[0], chunk[1]]);
            if unit == 0 {
                break;
            }
            units.push(unit);
        }
        if units.is_empty() {
            return None;
        }
        Some(String::from_utf16_lossy(&units))
    }

    fn read_hglobal_bytes_text(data_obj: &IDataObject, cf_format: u16) -> Option<String> {
        let bytes = read_hglobal_bytes(data_obj, cf_format)?;
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        if end == 0 {
            return None;
        }
        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    fn read_hdrop_paths(data_obj: &IDataObject) -> Option<Vec<PathBuf>> {
        let fmt = formatetc_hglobal(CF_HDROP.0);
        unsafe {
            if data_obj.QueryGetData(&fmt) != S_OK {
                return None;
            }
            let mut medium = data_obj.GetData(&fmt).ok()?;
            let mut paths = Vec::new();
            if (medium.tymed & (TYMED_HGLOBAL.0 as u32)) != 0 {
                let hglobal: HGLOBAL = medium.u.hGlobal;
                if !hglobal.is_invalid() {
                    let hdrop = HDROP(hglobal.0);
                    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                    for idx in 0..count {
                        let len = DragQueryFileW(hdrop, idx, None) as usize;
                        if len == 0 {
                            continue;
                        }
                        let mut buf = vec![0u16; len + 1];
                        let written = DragQueryFileW(hdrop, idx, Some(&mut buf)) as usize;
                        if written > 0 {
                            let s = String::from_utf16_lossy(&buf[..written]);
                            paths.push(PathBuf::from(s));
                        }
                    }
                }
            }
            ReleaseStgMedium(&mut medium);
            if paths.is_empty() { None } else { Some(paths) }
        }
    }
}
