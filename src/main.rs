#![windows_subsystem = "windows"]

mod backdrop;
mod config;
mod dragdrop;
mod files;
mod hotkey;
mod icons;
mod renderer;
mod tray;
mod window;

use config::to_wide_null;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, LPARAM, WPARAM};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, PostMessageW, RegisterWindowMessageW,
};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mutex_name = to_wide_null("Local\\GlassDock_SingleInstance");
        let _mutex = CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cls = to_wide_null("GlassDockDrawerClass");
            if let Ok(existing) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                if !existing.is_invalid() {
                    let msg_name = to_wide_null("GlassDock_ShowExistingInstance");
                    let msg = RegisterWindowMessageW(PCWSTR(msg_name.as_ptr()));
                    if msg != 0 {
                        let _ = PostMessageW(existing, msg, WPARAM(0), LPARAM(0));
                    }
                }
            }
            return;
        }

        let _ = OleInitialize(None);
        if let Err(e) = window::run_app() {
            eprintln!("GlassDock exited with error: {e}");
        }
    }
}
