use crate::config::{mod_label, HotkeyConfig, HotkeyMode};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT, VK_LCONTROL, VK_RCONTROL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const HOTKEY_ID: i32 = 1;
pub const WM_APP_TOGGLE_PANEL: u32 = WM_APP + 10;

static TARGET_HWND: AtomicUsize = AtomicUsize::new(0);
static CTRL_IS_DOWN: AtomicU32 = AtomicU32::new(0);
static LAST_CTRL_TAP_MS: AtomicI64 = AtomicI64::new(0);
static OTHER_KEY_PRESSED: AtomicU32 = AtomicU32::new(0);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct HotkeyManager {
    hwnd: HWND,
    current: HotkeyConfig,
    hook: Option<HHOOK>,
    combo_registered: bool,
    last_error: Option<String>,
}

impl HotkeyManager {
    pub fn new(hwnd: HWND) -> Self {
        TARGET_HWND.store(hwnd.0 as usize, Ordering::SeqCst);
        Self {
            hwnd,
            current: HotkeyConfig::default(),
            hook: None,
            combo_registered: false,
            last_error: None,
        }
    }

    pub fn apply(&mut self, cfg: &HotkeyConfig) -> Result<(), String> {
        self.unregister();
        self.current = cfg.clone();
        self.last_error = None;

        match cfg.mode {
            HotkeyMode::Combo => unsafe {
                let mods = HOT_KEY_MODIFIERS(cfg.modifiers) | MOD_NOREPEAT;
                match RegisterHotKey(self.hwnd, HOTKEY_ID, mods, cfg.vk) {
                    Ok(()) => {
                        self.combo_registered = true;
                        Ok(())
                    }
                    Err(e) => {
                        let msg = format!("快捷键 {} 注册失败（可能被其他程序占用）: {}", format_hotkey(cfg), e);
                        self.last_error = Some(msg.clone());
                        Err(msg)
                    }
                }
            },
            HotkeyMode::DoubleCtrl => unsafe {
                CTRL_IS_DOWN.store(0, Ordering::SeqCst);
                LAST_CTRL_TAP_MS.store(0, Ordering::SeqCst);
                OTHER_KEY_PRESSED.store(0, Ordering::SeqCst);
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0) {
                    Ok(h) => {
                        self.hook = Some(h);
                        Ok(())
                    }
                    Err(e) => {
                        let msg = format!("双击 Ctrl 监听注册失败: {}", e);
                        self.last_error = Some(msg.clone());
                        Err(msg)
                    }
                }
            },
        }
    }

    /// Periodic self-healing check: re-registers global hotkey or LL hook if dropped by Windows.
    pub fn self_heal(&mut self) {
        match self.current.mode {
            HotkeyMode::Combo => unsafe {
                // Re-attempt registration if previously failed, or silently verify registration.
                // Calling RegisterHotKey when already registered fails with ERROR_HOTKEY_ALREADY_REGISTERED (1409),
                // so we only re-register if not marked registered or periodically ensure it stays alive.
                if !self.combo_registered {
                    let mods = HOT_KEY_MODIFIERS(self.current.modifiers) | MOD_NOREPEAT;
                    if RegisterHotKey(self.hwnd, HOTKEY_ID, mods, self.current.vk).is_ok() {
                        self.combo_registered = true;
                        self.last_error = None;
                    }
                }
            },
            HotkeyMode::DoubleCtrl => {
                if self.hook.is_none() {
                    let cfg = self.current.clone();
                    let _ = self.apply(&cfg);
                }
            }
        }
    }

    pub fn force_rebind(&mut self) {
        let cfg = self.current.clone();
        let _ = self.apply(&cfg);
    }

    pub fn unregister(&mut self) {
        unsafe {
            if self.combo_registered {
                let _ = UnregisterHotKey(self.hwnd, HOTKEY_ID);
                self.combo_registered = false;
            }
            if let Some(h) = self.hook.take() {
                let _ = UnhookWindowsHookEx(h);
            }
        }
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.unregister();
    }
}

pub fn format_hotkey(cfg: &HotkeyConfig) -> String {
    match cfg.mode {
        HotkeyMode::DoubleCtrl => "双击 Ctrl".to_string(),
        HotkeyMode::Combo => mod_label(cfg.modifiers, cfg.vk),
    }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let vk = kb.vkCode as u16;
        let is_ctrl = vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0;

        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            if is_ctrl {
                if CTRL_IS_DOWN.load(Ordering::Relaxed) == 0 {
                    CTRL_IS_DOWN.store(1, Ordering::Relaxed);
                    OTHER_KEY_PRESSED.store(0, Ordering::Relaxed);
                }
            } else {
                OTHER_KEY_PRESSED.store(1, Ordering::Relaxed);
                LAST_CTRL_TAP_MS.store(0, Ordering::Relaxed);
            }
        } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
            if is_ctrl && CTRL_IS_DOWN.swap(0, Ordering::Relaxed) == 1 {
                if OTHER_KEY_PRESSED.load(Ordering::Relaxed) == 0 {
                    let now = now_ms();
                    let prev = LAST_CTRL_TAP_MS.swap(now, Ordering::Relaxed);
                    if prev > 0 && (now - prev) <= 360 {
                        LAST_CTRL_TAP_MS.store(0, Ordering::Relaxed);
                        let raw_hwnd = TARGET_HWND.load(Ordering::Relaxed);
                        if raw_hwnd != 0 {
                            let _ = PostMessageW(
                                HWND(raw_hwnd as *mut std::ffi::c_void),
                                WM_APP_TOGGLE_PANEL,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}
