use crate::config::to_wide_null;
use std::path::{Path, PathBuf};
use windows::core::{implement, HRESULT, PCWSTR};
use windows::Win32::Foundation::{BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, S_OK};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    DragFinish, DragQueryFileW, IShellFolder, SHBindToParent, SHParseDisplayName, HDROP,
};

#[implement(IDropSource)]
struct GlassDropSource;

impl IDropSource_Impl for GlassDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        // MK_LBUTTON = 0x0001
        if (grfkeystate.0 & 0x0001) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

pub fn extract_dropped_files(hdrop: HDROP) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    unsafe {
        let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
            if copied > 0 {
                let s = String::from_utf16_lossy(&buf[..copied as usize]);
                paths.push(PathBuf::from(s));
            }
        }
        DragFinish(hdrop);
    }
    paths
}

pub fn start_file_drag_out(hwnd: HWND, path: &Path) -> bool {
    let Ok(data_obj) = create_shell_data_object(hwnd, path) else {
        return false;
    };
    let drop_source: IDropSource = GlassDropSource.into();
    let mut effect = DROPEFFECT::default();
    unsafe {
        let _ = DoDragDrop(
            &data_obj,
            &drop_source,
            DROPEFFECT_COPY | DROPEFFECT_MOVE,
            &mut effect,
        );
    }
    true
}

fn create_shell_data_object(hwnd: HWND, path: &Path) -> windows::core::Result<IDataObject> {
    unsafe {
        let wide = to_wide_null(&path.to_string_lossy());
        let mut pidl_abs = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl_abs, 0, None)?;

        let mut pidl_child = std::ptr::null_mut();
        let parent_res: windows::core::Result<IShellFolder> =
            SHBindToParent(pidl_abs, Some(&mut pidl_child));

        let data_obj = match parent_res {
            Ok(folder) => {
                let child_arr = [pidl_child as *const _];
                folder.GetUIObjectOf::<HWND, IDataObject>(hwnd, &child_arr, None)
            }
            Err(e) => Err(e),
        };

        CoTaskMemFree(Some(pidl_abs as *const std::ffi::c_void));
        data_obj
    }
}
