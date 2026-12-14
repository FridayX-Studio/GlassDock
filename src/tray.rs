use crate::config::{is_autostart_enabled, to_wide_null};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, ReleaseDC,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_APP_TRAY: u32 = WM_APP + 20;
pub const TRAY_ID: u32 = 1001;

pub const MENU_TOGGLE: usize = 2001;
pub const MENU_SETTINGS: usize = 2002;
pub const MENU_AUTOSTART: usize = 2003;
pub const MENU_EXIT: usize = 2004;

pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = create_glass_cube_icon();
        let mut tip = [0u16; 128];
        let tip_w = to_wide_null("GlassDock - Liquid Glass File Box");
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

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid).as_bool() };
        Self { hwnd, icon, added }
    }

    pub fn show_context_menu(&self) {
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let toggle_txt = to_wide_null("显示 / 隐藏 GlassDock");
            let settings_txt = to_wide_null("设置");
            let autostart_txt = to_wide_null("开机自启动");
            let exit_txt = to_wide_null("退出");

            let _ = AppendMenuW(hmenu, MF_STRING, MENU_TOGGLE, PCWSTR(toggle_txt.as_ptr()));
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

/// Programmatically renders a crisp 32x32 translucent Liquid Glass icon without needing external .ico assets.
fn create_glass_cube_icon() -> HICON {
    const SIZE: i32 = 32;
    let mut pixels = vec![0u32; (SIZE * SIZE) as usize];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            let fy = (y as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            // Rounded square SDF
            let qx = fx.abs() - 0.62;
            let qy = fy.abs() - 0.62;
            let dist = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - 0.24;

            if dist <= 0.04 {
                let aa = ((-dist + 0.04) / 0.08).clamp(0.0, 1.0);
                // Glass gradient + bright specular rim
                let rim = ((dist + 0.10) / 0.10).clamp(0.0, 1.0);
                let grad = (1.0 - (fx + fy) * 0.28).clamp(0.4, 1.0);
                let mut r = 115.0 * grad + 140.0 * rim;
                let mut g = 195.0 * grad + 60.0 * rim;
                let mut b = 255.0 * grad;
                // Top-left specular highlight arc
                if fx + fy < -0.55 && dist > -0.18 {
                    r = (r + 80.0).min(255.0);
                    g = (g + 80.0).min(255.0);
                    b = (b + 80.0).min(255.0);
                }
                let a = (aa * 238.0) as u32;
                let ri = r.clamp(0.0, 255.0) as u32;
                let gi = g.clamp(0.0, 255.0) as u32;
                let bi = b.clamp(0.0, 255.0) as u32;
                pixels[(y * SIZE + x) as usize] = (a << 24) | (ri << 16) | (gi << 8) | bi;
            }
        }
    }

    unsafe {
        let hdc_screen = GetDC(None);
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm_color = windows::Win32::Graphics::Gdi::CreateBitmap(
            SIZE,
            SIZE,
            1,
            32,
            Some(pixels.as_ptr() as *const std::ffi::c_void),
        );
        let hbm_mask = CreateCompatibleBitmap(hdc_screen, SIZE, SIZE);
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
