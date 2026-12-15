use crate::config::{is_autostart_enabled, to_wide_null};
use std::io::Cursor;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
    ReleaseDC,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_APP_TRAY: u32 = WM_APP + 20;
pub const TRAY_ID: u32 = 1001;

pub const MENU_TOGGLE: usize = 2001;
pub const MENU_SETTINGS: usize = 2002;
pub const MENU_AUTOSTART: usize = 2003;
pub const MENU_EXIT: usize = 2004;
pub const MENU_OPEN_FOLDER: usize = 2005;

const TRAY_PNG: &[u8] = include_bytes!("../assets/tray.png");

pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = load_tray_hicon();
        let added = add_tray_icon(hwnd, icon);
        Self { hwnd, icon, added }
    }

    pub fn ensure_added(&mut self) {
        if !self.added {
            self.added = add_tray_icon(self.hwnd, self.icon);
        }
    }

    pub fn readd(&mut self) {
        self.added = add_tray_icon(self.hwnd, self.icon);
    }

    pub fn show_context_menu(&self) {
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let ver_txt = to_wide_null(concat!("GlassDock v", env!("CARGO_PKG_VERSION")));
            let toggle_txt = to_wide_null("显示 / 隐藏文件盒");
            let folder_txt = to_wide_null("打开关联文件夹");
            let settings_txt = to_wide_null("偏好设置");
            let autostart_txt = to_wide_null("开机自启动");
            let exit_txt = to_wide_null("退出");

            let _ = AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, PCWSTR(ver_txt.as_ptr()));
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_TOGGLE, PCWSTR(toggle_txt.as_ptr()));
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_OPEN_FOLDER, PCWSTR(folder_txt.as_ptr()));
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_SETTINGS, PCWSTR(settings_txt.as_ptr()));
            let autostart_flags = if is_autostart_enabled() {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(hmenu, autostart_flags, MENU_AUTOSTART, PCWSTR(autostart_txt.as_ptr()));
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_EXIT, PCWSTR(exit_txt.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                hmenu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let mut nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: TRAY_ID,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &mut nid);
            }
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

fn add_tray_icon(hwnd: HWND, icon: HICON) -> bool {
    let mut tip = [0u16; 128];
    let tip_w = to_wide_null("GlassDock · 液态玻璃文件盒");
    let copy_len = tip_w.len().min(127);
    tip[..copy_len].copy_from_slice(&tip_w[..copy_len]);

    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: icon,
        szTip: tip,
        ..Default::default()
    };

    unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid).as_bool() }
}

fn load_tray_hicon() -> HICON {
    if let Some((w, h, pixels)) = decode_png_argb32(TRAY_PNG) {
        return create_hicon_from_argb32(w as i32, h as i32, &pixels);
    }
    create_fallback_icon()
}

fn decode_png_argb32(bytes: &[u8]) -> Option<(u32, u32, Vec<u32>)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let mut pixels = Vec::with_capacity((info.width * info.height) as usize);
    for px in raw.chunks_exact(4) {
        let (r, g, b, a) = (px[0] as u32, px[1] as u32, px[2] as u32, px[3] as u32);
        pixels.push((a << 24) | (r << 16) | (g << 8) | b);
    }
    Some((info.width, info.height, pixels))
}

fn create_hicon_from_argb32(w: i32, h: i32, pixels: &[u32]) -> HICON {
    unsafe {
        let hdc_screen = GetDC(None);
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm_color = CreateBitmap(
            w,
            h,
            1,
            32,
            Some(pixels.as_ptr() as *const std::ffi::c_void),
        );
        let hbm_mask = CreateCompatibleBitmap(hdc_screen, w, h);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);
        icon
    }
}

fn create_fallback_icon() -> HICON {
    const SIZE: i32 = 32;
    let pixels = vec![0xFF38BDF8u32; (SIZE * SIZE) as usize];
    create_hicon_from_argb32(SIZE, SIZE, &pixels)
}
