use crate::backdrop::{capture_screen_rect, enable_exclude_from_capture};
use crate::config::{
    is_autostart_enabled, set_autostart_enabled, to_wide_null, AppConfig, HotkeyConfig,
    HotkeyMode, TabConfig, TabKind, ViewMode, MAX_PANEL_WIDTH, MIN_PANEL_HEIGHT, MIN_PANEL_WIDTH,
};
use crate::dragdrop::{extract_dropped_files, start_file_drag_out};
use crate::files::{
    copy_file_to_clipboard, copy_into_folder, copy_text_to_clipboard, delete_to_recycle_bin,
    filter_items, load_tab_items, move_into_folder, open_item, paste_from_clipboard,
    paths_equal_ci, pick_folder, rename_item, reveal_in_explorer, FileItem, MoveOutcome,
    PasteResult,
};
use crate::hotkey::{HotkeyManager, HOTKEY_ID, WM_APP_TOGGLE_PANEL};
use crate::icons::IconCache;
use crate::renderer::{GlassRenderer, HitAction, SliderKind, UiFrameState, UiRect, SHADOW_MARGIN};
use crate::tray::{
    TrayIcon, MENU_AUTOSTART, MENU_EXIT, MENU_OPEN_FOLDER, MENU_SETTINGS, MENU_TOGGLE, WM_APP_TRAY,
};
use std::path::PathBuf;
use std::time::{Instant, SystemTime};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_BACK,
    VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_F2, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    TrackPopupMenu, CS_DBLCLKS, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_SIZENESW, IDC_SIZENS,
    IDC_SIZENWSE, IDC_SIZEWE, MF_SEPARATOR, MF_STRING, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNA, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, WA_INACTIVE,
    WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES,
    WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEWHEEL, WM_MOUSEMOVE, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TIMER_ANIM: usize = 1;
const TIMER_HOTKEY_HEAL: usize = 2;
const TIMER_BACKDROP_REFRESH: usize = 3;
const TIMER_TOAST: usize = 4;
const TIMER_TRIM_MEM: usize = 5;

const CTX_OPEN: u32 = 3001;
const CTX_REVEAL: u32 = 3002;
const CTX_COPY_FILE: u32 = 3003;
const CTX_COPY_PATH: u32 = 3004;
const CTX_RENAME: u32 = 3005;
const CTX_DELETE: u32 = 3006;

const CTX_DEL_TAB: u32 = 3103;
const CTX_OPEN_TAB_FOLDER: u32 = 3104;
const CTX_RENAME_TAB: u32 = 3105;
const CTX_CHANGE_TAB_FOLDER: u32 = 3106;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawerVis {
    Hidden,
    SlidingIn,
    Visible,
    SlidingOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeEdge {
    Left,
    Top,
    Bottom,
    TopLeft,
    BottomLeft,
}

pub struct AppState {
    hwnd: HWND,
    config: AppConfig,
    hotkey: HotkeyManager,
    _tray: TrayIcon,
    renderer: Option<GlassRenderer>,
    icon_cache: IconCache,

    vis: DrawerVis,
    anim_start: Instant,
    anim_from_x: i32,
    anim_to_x: i32,
    dock_x: i32,
    dock_y: i32,
    win_w: i32,
    win_h: i32,
    screen_right: i32,
    dpi_scale: f32,
    current_work: RECT,

    items: Vec<FileItem>,
    subpath_stack: Vec<PathBuf>,
    last_dir_mtime: Option<SystemTime>,
    search_query: String,
    search_focused: bool,
    scroll_offset: f32,
    settings_scroll: f32,
    selected_index: Option<usize>,
    hovered_index: Option<usize>,
    hovered_tab: Option<usize>,
    hovered_header_btn: Option<usize>,

    settings_open: bool,
    recording_hotkey: bool,
    renaming_index: Option<usize>,
    renaming_tab: Option<usize>,
    rename_buffer: String,
    status_toast: Option<String>,

    mouse_dip: (f32, f32),
    active_slider: Option<(SliderKind, UiRect)>,
    drag_candidate: Option<(usize, f32, f32)>,
    is_dragging: bool,
    active_resize: Option<ResizeEdge>,
    resize_start_cursor: POINT,
    resize_start_width: f32,
    resize_start_height: f32,
    resize_start_top_offset: f32,
    resize_work: RECT,
    resize_dpi: f32,
    in_modal_dialog: bool,

    msg_show_existing: u32,
    msg_taskbar_created: u32,
}

pub fn run_app() -> windows::core::Result<()> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let class_name = to_wide_null("GlassDockDrawerClass");
        let show_msg_name = to_wide_null("GlassDock_ShowExistingInstance");
        let msg_show_existing = RegisterWindowMessageW(PCWSTR(show_msg_name.as_ptr()));
        let tb_msg_name = to_wide_null("TaskbarCreated");
        let msg_taskbar_created = RegisterWindowMessageW(PCWSTR(tb_msg_name.as_ptr()));

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut config = AppConfig::load();
        let reg_autostart = is_autostart_enabled();
        if reg_autostart {
            let _ = set_autostart_enabled(true);
        }
        if config.autostart != reg_autostart {
            config.autostart = reg_autostart;
            let _ = config.save();
        }

        let init_w = (config.glass.panel_width + SHADOW_MARGIN * 2.0).round() as i32;
        let init_h = (config.glass.panel_height.unwrap_or(700.0) + SHADOW_MARGIN * 2.0).round() as i32;

        let title = to_wide_null("GlassDock");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            -2000,
            0,
            init_w,
            init_h,
            None,
            None,
            hinst,
            None,
        )?;

        let _ = enable_exclude_from_capture(hwnd);
        DragAcceptFiles(hwnd, true);

        // Disable Windows 11 default DWM corner rounding & border outline (glass shader draws our own)
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const std::ffi::c_void,
            std::mem::size_of_val(&corner) as u32,
        );
        let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &no_border as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let mut hotkey = HotkeyManager::new(hwnd);
        let _ = hotkey.apply(&config.hotkey);

        let tray = TrayIcon::new(hwnd);
        let init_panel_w = config.glass.panel_width;

        let mut state = Box::new(AppState {
            hwnd,
            config,
            hotkey,
            _tray: tray,
            renderer: None,
            icon_cache: IconCache::new(),
            vis: DrawerVis::Hidden,
            anim_start: Instant::now(),
            anim_from_x: 0,
            anim_to_x: 0,
            dock_x: 0,
            dock_y: 0,
            win_w: init_w,
            win_h: init_h,
            screen_right: 1920,
            dpi_scale: 1.0,
            current_work: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            items: Vec::new(),
            subpath_stack: Vec::new(),
            last_dir_mtime: None,
            search_query: String::new(),
            search_focused: false,
            scroll_offset: 0.0,
            settings_scroll: 0.0,
            selected_index: None,
            hovered_index: None,
            hovered_tab: None,
            hovered_header_btn: None,
            settings_open: false,
            recording_hotkey: false,
            renaming_index: None,
            renaming_tab: None,
            rename_buffer: String::new(),
            status_toast: None,
            mouse_dip: (0.0, 0.0),
            active_slider: None,
            drag_candidate: None,
            is_dragging: false,
            active_resize: None,
            resize_start_cursor: POINT::default(),
            resize_start_width: init_panel_w,
            resize_start_height: 680.0,
            resize_start_top_offset: 0.0,
            resize_work: RECT::default(),
            resize_dpi: 1.0,
            in_modal_dialog: false,
            msg_show_existing,
            msg_taskbar_created,
        });

        state.ensure_default_folder_exists();
        state.reload_items();

        let state_ptr = Box::into_raw(state);
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            state_ptr as isize,
        );

        // Hotkey self-healing watchdog every 5s
        let _ = SetTimer(hwnd, TIMER_HOTKEY_HEAL, 5000, None);
        trim_working_set();

        let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        while windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
            windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
        }

        // Clean up boxed state
        let _ = Box::from_raw(state_ptr);
        Ok(())
    }
}

impl AppState {
    fn monitor_work_and_dpi_at_cursor(&self) -> (RECT, f32) {
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(hmon, &mut mi);
            let mut dpi_x = 0u32;
            let mut dpi_y = 0u32;
            let dpi = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
                && dpi_x > 0
            {
                dpi_x
            } else {
                GetDpiForWindow(self.hwnd)
            };
            let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            (mi.rcWork, scale)
        }
    }

    fn apply_geometry(&mut self, work: RECT, dpi_scale: f32) {
        self.current_work = work;
        self.dpi_scale = dpi_scale.max(0.5);

        let margin_px = (SHADOW_MARGIN * self.dpi_scale).round() as i32;
        let edge_gap_px = (14.0 * self.dpi_scale).round() as i32;

        let max_card_w_dip = ((work.right - work.left - edge_gap_px * 2) as f32 / self.dpi_scale)
            .max(MIN_PANEL_WIDTH);
        let card_w_dip = self
            .config
            .glass
            .panel_width
            .clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH.min(max_card_w_dip));
        let card_w_px = (card_w_dip * self.dpi_scale).round() as i32;
        self.win_w = card_w_px + margin_px * 2;
        self.dock_x = work.right - edge_gap_px - card_w_px - margin_px;

        let max_card_h_dip = ((work.bottom - work.top - edge_gap_px * 2) as f32 / self.dpi_scale)
            .max(MIN_PANEL_HEIGHT);
        let card_h_dip = self
            .config
            .glass
            .panel_height
            .map(|h| h.clamp(MIN_PANEL_HEIGHT, max_card_h_dip))
            .unwrap_or(max_card_h_dip);
        let max_top_dip = (max_card_h_dip - card_h_dip).max(0.0);
        let top_offset_dip = self
            .config
            .glass
            .panel_top_offset
            .unwrap_or(max_top_dip * 0.5)
            .clamp(0.0, max_top_dip);

        let card_h_px = (card_h_dip * self.dpi_scale).round() as i32;
        self.win_h = card_h_px + margin_px * 2;
        self.dock_y =
            work.top + edge_gap_px + (top_offset_dip * self.dpi_scale).round() as i32 - margin_px;
        self.screen_right = work.right;
    }

    fn compute_dock_geometry(&mut self) {
        let (work, dpi_scale) = self.monitor_work_and_dpi_at_cursor();
        self.apply_geometry(work, dpi_scale);
    }

    fn active_folder_path(&self) -> Option<PathBuf> {
        if let Some(sub) = self.subpath_stack.last() {
            return Some(sub.clone());
        }
        match self
            .config
            .tabs
            .get(self.config.active_tab_index)
            .map(|t| &t.kind)
        {
            Some(TabKind::RealFolder { path }) => Some(PathBuf::from(path)),
            _ => None,
        }
    }

    fn current_dir_mtime(&self) -> Option<SystemTime> {
        let dir = self.active_folder_path()?;
        std::fs::metadata(dir).ok()?.modified().ok()
    }

    fn ensure_default_folder_exists(&self) {
        let default_dir = AppConfig::default_drawer_dir();
        if let Some(active_dir) = self.active_folder_path() {
            if paths_equal_ci(&active_dir, &default_dir) && !active_dir.exists() {
                let _ = std::fs::create_dir_all(&active_dir);
            }
        }
    }

    fn open_active_folder(&self) {
        let dir = self
            .active_folder_path()
            .unwrap_or_else(AppConfig::default_drawer_dir);
        let _ = std::fs::create_dir_all(&dir);
        open_item(self.hwnd, &dir);
    }

    fn reload_items(&mut self) {
        self.ensure_default_folder_exists();
        if let Some(tab) = self.config.tabs.get(self.config.active_tab_index) {
            let sub = self.subpath_stack.last().map(|p| p.as_path());
            self.items = load_tab_items(tab, sub);
        } else {
            self.items.clear();
        }
        self.last_dir_mtime = self.current_dir_mtime();
        self.selected_index = None;
        self.hovered_index = None;
        self.scroll_offset = 0.0;
    }

    fn reload_items_preserve_scroll(&mut self) {
        if let Some(tab) = self.config.tabs.get(self.config.active_tab_index) {
            let sub = self.subpath_stack.last().map(|p| p.as_path());
            self.items = load_tab_items(tab, sub);
        } else {
            self.items.clear();
        }
        self.last_dir_mtime = self.current_dir_mtime();
        let filtered_len = filter_items(&self.items, &self.search_query).len();
        if self.selected_index.is_some_and(|i| i >= filtered_len) {
            self.selected_index = None;
        }
        if self.hovered_index.is_some_and(|i| i >= filtered_len) {
            self.hovered_index = None;
        }
    }

    fn ensure_renderer(&mut self) {
        if self.renderer.is_none() {
            if let Ok(r) = GlassRenderer::new(self.hwnd) {
                self.renderer = Some(r);
            }
        }
    }

    fn capture_backdrop(&mut self) {
        if let Some(cap) = capture_screen_rect(self.dock_x, self.dock_y, self.win_w, self.win_h) {
            if let Some(ref mut r) = self.renderer {
                let _ = r.set_backdrop(&cap);
            }
        }
    }

    fn show_drawer(&mut self, open_settings: bool) {
        self.settings_open = open_settings;
        if open_settings {
            self.settings_scroll = 0.0;
        }
        self.recording_hotkey = false;
        self.renaming_index = None;
        self.renaming_tab = None;

        if self.vis == DrawerVis::Visible || self.vis == DrawerVis::SlidingIn {
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
            self.render_now(0.0);
            return;
        }

        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TRIM_MEM);
        }
        self.ensure_renderer();
        self.compute_dock_geometry();
        self.reload_items();
        self.capture_backdrop();

        self.anim_from_x = self.screen_right + 16;
        self.anim_to_x = self.dock_x;
        self.anim_start = Instant::now();
        self.vis = DrawerVis::SlidingIn;

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.anim_from_x,
                self.dock_y,
                self.win_w,
                self.win_h,
                SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNA);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetTimer(self.hwnd, TIMER_ANIM, 8, None);
            let _ = SetTimer(self.hwnd, TIMER_BACKDROP_REFRESH, 1200, None);
        }

        self.render_now((self.anim_from_x - self.dock_x) as f32);
    }

    fn hide_drawer(&mut self) {
        if self.vis == DrawerVis::Hidden || self.vis == DrawerVis::SlidingOut {
            return;
        }
        self.recording_hotkey = false;
        self.renaming_index = None;
        self.renaming_tab = None;
        self.search_focused = false;
        self.active_slider = None;

        self.anim_from_x = self.dock_x;
        self.anim_to_x = self.screen_right + 16;
        self.anim_start = Instant::now();
        self.vis = DrawerVis::SlidingOut;

        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_BACKDROP_REFRESH);
            let _ = SetTimer(self.hwnd, TIMER_ANIM, 8, None);
        }
    }

    fn toggle_drawer(&mut self) {
        match self.vis {
            DrawerVis::Hidden | DrawerVis::SlidingOut => self.show_drawer(false),
            DrawerVis::Visible | DrawerVis::SlidingIn => self.hide_drawer(),
        }
    }

    fn finish_hide(&mut self) {
        self.vis = DrawerVis::Hidden;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_ANIM);
            let _ = KillTimer(self.hwnd, TIMER_BACKDROP_REFRESH);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = SetTimer(self.hwnd, TIMER_TRIM_MEM, 500, None);
        }
        if let Some(ref mut r) = self.renderer {
            r.suspend_gpu(&mut self.icon_cache);
        }
        trim_working_set();
    }

    fn tick_animation(&mut self) {
        let elapsed = self.anim_start.elapsed().as_secs_f32();
        match self.vis {
            DrawerVis::SlidingIn => {
                let dur = 0.22;
                let t = (elapsed / dur).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - t).powi(3);
                let cur_x = self.anim_from_x as f32
                    + (self.anim_to_x - self.anim_from_x) as f32 * ease;
                let xi = cur_x.round() as i32;
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        xi,
                        self.dock_y,
                        self.win_w,
                        self.win_h,
                        SWP_NOACTIVATE,
                    );
                }
                self.render_now((xi - self.dock_x) as f32);
                if t >= 1.0 {
                    self.vis = DrawerVis::Visible;
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_ANIM);
                    }
                    self.render_now(0.0);
                }
            }
            DrawerVis::SlidingOut => {
                let dur = 0.17;
                let t = (elapsed / dur).clamp(0.0, 1.0);
                let ease = t.powi(2);
                let cur_x = self.anim_from_x as f32
                    + (self.anim_to_x - self.anim_from_x) as f32 * ease;
                let xi = cur_x.round() as i32;
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        xi,
                        self.dock_y,
                        self.win_w,
                        self.win_h,
                        SWP_NOACTIVATE,
                    );
                }
                self.render_now((xi - self.dock_x) as f32);
                if t >= 1.0 {
                    self.finish_hide();
                }
            }
            _ => unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            },
        }
    }

    fn render_now(&mut self, slide_offset_px: f32) {
        if self.vis == DrawerVis::Hidden {
            return;
        }
        let Some(ref mut renderer) = self.renderer else {
            return;
        };
        let filtered = filter_items(&self.items, &self.search_query);
        let subpath_label = self
            .subpath_stack
            .last()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let state = UiFrameState {
            config: &self.config,
            items: &filtered,
            settings_open: self.settings_open,
            subpath_label: subpath_label.as_deref(),
            search_query: &self.search_query,
            search_focused: self.search_focused,
            scroll_offset: self.scroll_offset,
            settings_scroll: self.settings_scroll,
            max_scroll: renderer.last_max_scroll,
            selected_index: self.selected_index,
            hovered_index: self.hovered_index,
            hovered_tab: self.hovered_tab,
            hovered_header_btn: self.hovered_header_btn,
            renaming_index: self.renaming_index,
            renaming_tab: self.renaming_tab,
            rename_buffer: &self.rename_buffer,
            recording_hotkey: self.recording_hotkey,
            hotkey_error: self.hotkey.last_error(),
            status_toast: self.status_toast.as_deref(),
            mouse_dip: self.mouse_dip,
            slide_offset_px,
        };
        let _ = renderer.render(
            self.win_w as u32,
            self.win_h as u32,
            self.dpi_scale,
            &state,
            &mut self.icon_cache,
        );
        self.scroll_offset = self.scroll_offset.clamp(0.0, renderer.last_max_scroll);
        self.settings_scroll = self
            .settings_scroll
            .clamp(0.0, renderer.last_settings_max_scroll);
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some(msg.into());
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_TOAST, 2200, None);
        }
    }

    fn hit_test(&self, x_dip: f32, y_dip: f32) -> Option<HitAction> {
        let renderer = self.renderer.as_ref()?;
        for hb in &renderer.hit_boxes {
            if hb.rect.contains(x_dip, y_dip) {
                return Some(hb.action.clone());
            }
        }
        None
    }

    fn hit_test_resize_edge(&self, x_dip: f32, y_dip: f32) -> Option<ResizeEdge> {
        let w_dip = self.win_w as f32 / self.dpi_scale.max(0.5);
        let h_dip = self.win_h as f32 / self.dpi_scale.max(0.5);
        let left = SHADOW_MARGIN;
        let right = w_dip - SHADOW_MARGIN;
        let top = SHADOW_MARGIN;
        let bottom = h_dip - SHADOW_MARGIN;

        let in_v = y_dip >= top - 6.0 && y_dip <= bottom + 6.0;
        let in_h = x_dip >= left - 6.0 && x_dip <= right + 6.0;
        let near_left = in_v && x_dip >= left - 6.0 && x_dip <= left + 10.0;
        let near_top = in_h && y_dip >= top - 6.0 && y_dip <= top + 9.0;
        let near_bottom = in_h && y_dip >= bottom - 9.0 && y_dip <= bottom + 6.0;

        match (near_left, near_top, near_bottom) {
            (true, true, _) => Some(ResizeEdge::TopLeft),
            (true, _, true) => Some(ResizeEdge::BottomLeft),
            (true, false, false) => Some(ResizeEdge::Left),
            (false, true, _) => Some(ResizeEdge::Top),
            (false, false, true) => Some(ResizeEdge::Bottom),
            (false, false, false) => None,
        }
    }

    fn apply_slider_value(&mut self, kind: SliderKind, rect: UiRect, x_dip: f32) {
        let t = ((x_dip - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        match kind {
            SliderKind::Blur => self.config.glass.blur_px = (t * 40.0).round(),
            SliderKind::Refraction => self.config.glass.refraction = (t * 100.0).round() / 100.0,
            SliderKind::Aberration => {
                self.config.glass.chromatic_aberration = (t * 100.0).round() / 100.0
            }
            SliderKind::Radius => self.config.glass.corner_radius = (8.0 + t * 28.0).round(),
        }
        self.config.glass.clamp();
        self.render_now(0.0);
    }

    fn handle_mouse_move(&mut self, x_px: i32, y_px: i32, wparam: WPARAM) {
        let x_dip = x_px as f32 / self.dpi_scale;
        let y_dip = y_px as f32 / self.dpi_scale;
        self.mouse_dip = (x_dip, y_dip);

        if let Some(edge) = self.active_resize {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let dpi = self.resize_dpi.max(0.5);
            let dx_dip = (pt.x - self.resize_start_cursor.x) as f32 / dpi;
            let dy_dip = (pt.y - self.resize_start_cursor.y) as f32 / dpi;
            let edge_gap_px = (14.0 * dpi).round() as i32;
            let max_card_w_dip = ((self.resize_work.right - self.resize_work.left - edge_gap_px * 2)
                as f32
                / dpi)
                .max(MIN_PANEL_WIDTH);
            let max_card_h_dip = ((self.resize_work.bottom - self.resize_work.top - edge_gap_px * 2)
                as f32
                / dpi)
                .max(MIN_PANEL_HEIGHT);

            let mut changed = false;

            if matches!(
                edge,
                ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft
            ) {
                let new_w = (self.resize_start_width - dx_dip)
                    .clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH.min(max_card_w_dip))
                    .round();
                if (new_w - self.config.glass.panel_width).abs() >= 1.0 {
                    self.config.glass.panel_width = new_w;
                    changed = true;
                }
            }

            if matches!(edge, ResizeEdge::Bottom | ResizeEdge::BottomLeft) {
                let max_h = (max_card_h_dip - self.resize_start_top_offset).max(MIN_PANEL_HEIGHT);
                let new_h = (self.resize_start_height + dy_dip)
                    .clamp(MIN_PANEL_HEIGHT, max_h)
                    .round();
                let prev_h = self
                    .config
                    .glass
                    .panel_height
                    .unwrap_or(self.resize_start_height);
                let prev_top = self
                    .config
                    .glass
                    .panel_top_offset
                    .unwrap_or(self.resize_start_top_offset);
                if (new_h - prev_h).abs() >= 1.0
                    || self.config.glass.panel_height.is_none()
                    || (self.resize_start_top_offset - prev_top).abs() >= 1.0
                {
                    self.config.glass.panel_height = Some(new_h);
                    self.config.glass.panel_top_offset =
                        Some(self.resize_start_top_offset.round());
                    changed = true;
                }
            }

            if matches!(edge, ResizeEdge::Top | ResizeEdge::TopLeft) {
                let bottom_dip = self.resize_start_top_offset + self.resize_start_height;
                let max_top = (bottom_dip - MIN_PANEL_HEIGHT).max(0.0);
                let new_top = (self.resize_start_top_offset + dy_dip)
                    .clamp(0.0, max_top)
                    .round();
                let new_h = (bottom_dip - new_top)
                    .clamp(MIN_PANEL_HEIGHT, max_card_h_dip)
                    .round();
                let prev_h = self
                    .config
                    .glass
                    .panel_height
                    .unwrap_or(self.resize_start_height);
                let prev_top = self
                    .config
                    .glass
                    .panel_top_offset
                    .unwrap_or(self.resize_start_top_offset);
                if (new_h - prev_h).abs() >= 1.0
                    || (new_top - prev_top).abs() >= 1.0
                    || self.config.glass.panel_height.is_none()
                {
                    self.config.glass.panel_height = Some(new_h);
                    self.config.glass.panel_top_offset = Some(new_top);
                    changed = true;
                }
            }

            if changed {
                self.apply_geometry(self.resize_work, dpi);
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.dock_x,
                        self.dock_y,
                        self.win_w,
                        self.win_h,
                        SWP_NOACTIVATE,
                    );
                }
                self.capture_backdrop();
                self.render_now(0.0);
            }
            return;
        }

        if let Some((kind, rect)) = self.active_slider {
            self.apply_slider_value(kind, rect, x_dip);
            return;
        }

        // Check OLE drag-out threshold (MK_LBUTTON = 1)
        if (wparam.0 & 1) != 0 {
            if let Some((idx, sx, sy)) = self.drag_candidate {
                if (x_dip - sx).hypot(y_dip - sy) > 6.0 {
                    self.drag_candidate = None;
                    let filtered = filter_items(&self.items, &self.search_query);
                    if let Some(item) = filtered.get(idx) {
                        if item.exists {
                            let path = item.path.clone();
                            self.is_dragging = true;
                            start_file_drag_out(self.hwnd, &path);
                            self.is_dragging = false;
                            self.reload_items_preserve_scroll();
                            if !self.config.pinned && !self.is_foreground() {
                                self.hide_drawer();
                                return;
                            }
                            self.render_now(0.0);
                        }
                    }
                }
            }
        } else {
            self.drag_candidate = None;
        }

        // Hover state updates
        let hit = self.hit_test(x_dip, y_dip);
        self.hovered_index = match hit {
            Some(HitAction::FileItem(i)) => Some(i),
            _ => None,
        };
        self.hovered_tab = match hit {
            Some(HitAction::SelectTab(i)) => Some(i),
            _ => None,
        };
        self.hovered_header_btn = match hit {
            Some(HitAction::TogglePin) => Some(0),
            Some(HitAction::ToggleViewMode) => Some(1),
            Some(HitAction::ToggleSettings) => Some(2),
            _ => None,
        };

        if self.vis == DrawerVis::Visible {
            self.render_now(0.0);
        }
    }

    fn is_foreground(&self) -> bool {
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == self.hwnd }
    }

    fn handle_lbutton_down(&mut self, x_px: i32, y_px: i32) {
        let x_dip = x_px as f32 / self.dpi_scale;
        let y_dip = y_px as f32 / self.dpi_scale;
        self.mouse_dip = (x_dip, y_dip);

        if let Some(edge) = self.hit_test_resize_edge(x_dip, y_dip) {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
                SetCapture(self.hwnd);
            }
            let dpi = self.dpi_scale.max(0.5);
            let margin_px = (SHADOW_MARGIN * dpi).round() as i32;
            let edge_gap_px = (14.0 * dpi).round() as i32;
            let max_card_h_dip =
                ((self.current_work.bottom - self.current_work.top - edge_gap_px * 2) as f32 / dpi)
                    .max(MIN_PANEL_HEIGHT);
            let cur_card_h_dip = ((self.win_h - margin_px * 2) as f32 / dpi)
                .clamp(MIN_PANEL_HEIGHT, max_card_h_dip);
            let max_top_dip = (max_card_h_dip - cur_card_h_dip).max(0.0);
            let cur_top_offset_dip = self
                .config
                .glass
                .panel_top_offset
                .unwrap_or(max_top_dip * 0.5)
                .clamp(0.0, max_top_dip);

            self.active_resize = Some(edge);
            self.resize_start_cursor = pt;
            self.resize_start_width = self.config.glass.panel_width;
            self.resize_start_height = cur_card_h_dip;
            self.resize_start_top_offset = cur_top_offset_dip;
            self.resize_work = self.current_work;
            self.resize_dpi = dpi;
            return;
        }

        let Some(action) = self.hit_test(x_dip, y_dip) else {
            self.search_focused = false;
            self.renaming_index = None;
            self.renaming_tab = None;
            self.render_now(0.0);
            return;
        };

        if !matches!(action, HitAction::FocusSearch | HitAction::ClearSearch) {
            self.search_focused = false;
        }
        if !matches!(action, HitAction::SelectTab(_)) {
            self.renaming_tab = None;
        }

        match action {
            HitAction::HeaderBack => {
                if self.settings_open {
                    self.settings_open = false;
                    self.recording_hotkey = false;
                } else if self.subpath_stack.pop().is_some() {
                    self.reload_items();
                }
            }
            HitAction::TogglePin => {
                self.config.pinned = !self.config.pinned;
                let _ = self.config.save();
                self.set_toast(if self.config.pinned {
                    "已钉住面板（不会自动收起）"
                } else {
                    "已取消钉住"
                });
            }
            HitAction::ToggleViewMode => {
                self.config.view_mode = match self.config.view_mode {
                    ViewMode::Grid => ViewMode::List,
                    ViewMode::List => ViewMode::Grid,
                };
                let _ = self.config.save();
            }
            HitAction::ToggleSettings => {
                self.settings_open = !self.settings_open;
                if self.settings_open {
                    self.settings_scroll = 0.0;
                }
                self.recording_hotkey = false;
                self.renaming_index = None;
            }
            HitAction::SelectTab(i) => {
                if i < self.config.tabs.len() && self.renaming_tab != Some(i) {
                    self.renaming_tab = None;
                    self.config.active_tab_index = i;
                    self.subpath_stack.clear();
                    self.search_query.clear();
                    self.renaming_index = None;
                    let _ = self.config.save();
                    self.reload_items();
                }
            }
            HitAction::AddTabMenu => {
                self.add_folder_tab();
            }
            HitAction::FocusSearch => {
                self.search_focused = true;
                self.renaming_index = None;
            }
            HitAction::ClearSearch => {
                self.search_query.clear();
                self.search_focused = true;
                self.scroll_offset = 0.0;
            }
            HitAction::FileItem(idx) => {
                self.selected_index = Some(idx);
                if self.renaming_index != Some(idx) {
                    self.renaming_index = None;
                    self.drag_candidate = Some((idx, x_dip, y_dip));
                }
            }
            HitAction::FileAreaBackground => {
                self.selected_index = None;
                self.renaming_index = None;
            }
            HitAction::OpenCurrentFolder => {
                self.open_active_folder();
            }
            HitAction::ChangeCurrentFolder => {
                self.change_tab_folder(self.config.active_tab_index);
            }
            HitAction::PresetHotkeyDoubleCtrl => {
                let hk = HotkeyConfig {
                    mode: HotkeyMode::DoubleCtrl,
                    modifiers: 0,
                    vk: 0,
                };
                self.apply_new_hotkey(hk);
            }
            HitAction::RecordCustomHotkey => {
                self.recording_hotkey = !self.recording_hotkey;
            }
            HitAction::SetTheme(theme) => {
                self.config.glass.theme = theme;
                let _ = self.config.save();
            }
            HitAction::SliderBlur(r) => {
                self.active_slider = Some((SliderKind::Blur, r));
                self.apply_slider_value(SliderKind::Blur, r, x_dip);
            }
            HitAction::SliderRefraction(r) => {
                self.active_slider = Some((SliderKind::Refraction, r));
                self.apply_slider_value(SliderKind::Refraction, r, x_dip);
            }
            HitAction::SliderAberration(r) => {
                self.active_slider = Some((SliderKind::Aberration, r));
                self.apply_slider_value(SliderKind::Aberration, r, x_dip);
            }
            HitAction::SliderRadius(r) => {
                self.active_slider = Some((SliderKind::Radius, r));
                self.apply_slider_value(SliderKind::Radius, r, x_dip);
            }
            HitAction::ToggleAutostart => {
                self.toggle_autostart();
            }
            HitAction::AddFolderTab => {
                self.add_folder_tab();
            }
            HitAction::ResetGlassDefaults => {
                self.config.glass.reset_visual_defaults();
                let _ = self.config.save();
                self.capture_backdrop();
                self.set_toast("已恢复默认液态玻璃参数");
            }
        }

        self.render_now(0.0);
    }

    fn toggle_autostart(&mut self) {
        let next = !is_autostart_enabled();
        match set_autostart_enabled(next) {
            Ok(()) => {
                self.config.autostart = next;
                let _ = self.config.save();
                self.set_toast(if next {
                    "已开启开机自启动"
                } else {
                    "已关闭开机自启动"
                });
            }
            Err(e) => {
                self.set_toast(e);
            }
        }
    }

    fn handle_lbutton_up(&mut self) {
        self.drag_candidate = None;
        if self.active_resize.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
            let _ = self.config.save();
        }
        if self.active_slider.take().is_some() {
            let _ = self.config.save();
        }
    }

    fn handle_lbutton_dblclk(&mut self, x_px: i32, y_px: i32) {
        let x_dip = x_px as f32 / self.dpi_scale;
        let y_dip = y_px as f32 / self.dpi_scale;
        match self.hit_test(x_dip, y_dip) {
            Some(HitAction::FileItem(idx)) => {
                self.activate_item(idx);
            }
            Some(HitAction::SelectTab(idx)) => {
                if let Some(tab) = self.config.tabs.get(idx) {
                    self.renaming_tab = Some(idx);
                    self.renaming_index = None;
                    self.rename_buffer = tab.name.clone();
                    self.render_now(0.0);
                }
            }
            _ => {}
        }
    }

    fn activate_item(&mut self, filtered_idx: usize) {
        let filtered = filter_items(&self.items, &self.search_query);
        let Some(item) = filtered.get(filtered_idx).cloned() else {
            return;
        };
        if !item.exists {
            self.set_toast("文件不存在或已被移动");
            self.render_now(0.0);
            return;
        }
        let is_real_tab = matches!(
            self.config.tabs.get(self.config.active_tab_index).map(|t| &t.kind),
            Some(TabKind::RealFolder { .. })
        );
        if item.is_dir && is_real_tab {
            self.subpath_stack.push(item.path.clone());
            self.search_query.clear();
            self.reload_items();
            self.render_now(0.0);
        } else {
            open_item(self.hwnd, &item.path);
            if !self.config.pinned {
                self.hide_drawer();
            }
        }
    }

    fn handle_rbutton_up(&mut self, x_px: i32, y_px: i32) {
        let x_dip = x_px as f32 / self.dpi_scale;
        let y_dip = y_px as f32 / self.dpi_scale;
        match self.hit_test(x_dip, y_dip) {
            Some(HitAction::FileItem(idx)) => {
                self.selected_index = Some(idx);
                self.render_now(0.0);
                self.show_item_context_menu(idx);
            }
            Some(HitAction::SelectTab(tab_idx)) => {
                self.show_tab_context_menu(tab_idx);
            }
            _ => {}
        }
    }

    fn show_item_context_menu(&mut self, filtered_idx: usize) {
        let filtered = filter_items(&self.items, &self.search_query);
        let Some(item) = filtered.get(filtered_idx) else {
            return;
        };
        let item_path = item.path.clone();
        let item_name = item.name.clone();
        let item_exists = item.exists;
        let is_virtual = matches!(
            self.config.tabs.get(self.config.active_tab_index).map(|t| &t.kind),
            Some(TabKind::Virtual { .. })
        );

        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(hmenu, MF_STRING, CTX_OPEN as usize, PCWSTR(to_wide_null("打开").as_ptr()));
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CTX_REVEAL as usize,
                PCWSTR(to_wide_null("在资源管理器中显示").as_ptr()),
            );
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CTX_COPY_FILE as usize,
                PCWSTR(to_wide_null("复制文件").as_ptr()),
            );
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CTX_COPY_PATH as usize,
                PCWSTR(to_wide_null("复制完整路径").as_ptr()),
            );
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            if !is_virtual {
                let _ = AppendMenuW(
                    hmenu,
                    MF_STRING,
                    CTX_RENAME as usize,
                    PCWSTR(to_wide_null("重命名 (F2)").as_ptr()),
                );
            }
            let del_label = if is_virtual { "从收藏移除" } else { "删除到回收站" };
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CTX_DELETE as usize,
                PCWSTR(to_wide_null(del_label).as_ptr()),
            );

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            self.in_modal_dialog = true;
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            self.in_modal_dialog = false;
            let _ = DestroyMenu(hmenu);

            match cmd.0 as u32 {
                CTX_OPEN => {
                    if item_exists {
                        open_item(self.hwnd, &item_path);
                    }
                }
                CTX_REVEAL => {
                    reveal_in_explorer(self.hwnd, &item_path);
                }
                CTX_COPY_FILE => {
                    if copy_file_to_clipboard(self.hwnd, &item_path) {
                        self.set_toast("已复制文件到剪贴板");
                    }
                }
                CTX_COPY_PATH => {
                    if copy_text_to_clipboard(self.hwnd, &item_path.to_string_lossy()) {
                        self.set_toast("已复制路径");
                    }
                }
                CTX_RENAME => {
                    self.renaming_index = Some(filtered_idx);
                    self.rename_buffer = item_name;
                }
                CTX_DELETE => {
                    self.delete_selected_item(filtered_idx);
                }
                _ => {}
            }
            self.render_now(0.0);
        }
    }

    fn delete_selected_item(&mut self, filtered_idx: usize) {
        let filtered = filter_items(&self.items, &self.search_query);
        let Some(item) = filtered.get(filtered_idx) else {
            return;
        };
        let path = item.path.clone();
        let tab_idx = self.config.active_tab_index;
        if let Some(tab) = self.config.tabs.get_mut(tab_idx) {
            match &mut tab.kind {
                TabKind::Virtual { items } => {
                    let s = path.to_string_lossy().to_string();
                    items.retain(|p| p != &s);
                    let _ = self.config.save();
                    self.reload_items();
                    self.set_toast("已从收藏移除");
                }
                TabKind::RealFolder { .. } => {
                    self.in_modal_dialog = true;
                    let ok = delete_to_recycle_bin(self.hwnd, &path);
                    self.in_modal_dialog = false;
                    if ok {
                        self.reload_items();
                        self.set_toast("已移至回收站");
                    }
                }
            }
        }
    }

    fn change_tab_folder(&mut self, tab_idx: usize) {
        let initial_dir = match self.config.tabs.get(tab_idx).map(|t| &t.kind) {
            Some(TabKind::RealFolder { path }) => Some(PathBuf::from(path)),
            _ => None,
        };
        self.in_modal_dialog = true;
        let picked = pick_folder(
            self.hwnd,
            initial_dir.as_deref(),
            Some("选择要关联的文件夹"),
        );
        self.in_modal_dialog = false;
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
        let Some(dir) = picked else {
            return;
        };
        if let Some(tab) = self.config.tabs.get_mut(tab_idx) {
            tab.kind = TabKind::RealFolder {
                path: dir.to_string_lossy().into_owned(),
            };
            if tab_idx == self.config.active_tab_index {
                self.subpath_stack.clear();
                self.search_query.clear();
                self.renaming_index = None;
            }
            let _ = self.config.save();
            self.reload_items();
            let label = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| dir.to_string_lossy().into_owned());
            self.set_toast(format!("已关联文件夹: {label}"));
        }
    }

    fn add_folder_tab(&mut self) {
        let initial_dir = self.active_folder_path();
        self.in_modal_dialog = true;
        let picked = pick_folder(
            self.hwnd,
            initial_dir.as_deref(),
            Some("选择要新增关联的文件夹"),
        );
        self.in_modal_dialog = false;
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
        let Some(dir) = picked else {
            return;
        };
        if let Some(existing_idx) = self.config.tabs.iter().position(|t| match &t.kind {
            TabKind::RealFolder { path } => paths_equal_ci(std::path::Path::new(path), &dir),
            _ => false,
        }) {
            self.config.active_tab_index = existing_idx;
            self.subpath_stack.clear();
            self.search_query.clear();
            self.settings_open = false;
            let _ = self.config.save();
            self.reload_items();
            self.set_toast("该文件夹已关联，已为你切换");
            return;
        }
        let idx = self.config.tabs.len() + 1;
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| dir.to_string_lossy().into_owned());
        self.config.tabs.push(TabConfig {
            id: format!("folder_{idx}"),
            name: name.clone(),
            kind: TabKind::RealFolder {
                path: dir.to_string_lossy().into_owned(),
            },
        });
        self.config.active_tab_index = self.config.tabs.len() - 1;
        self.subpath_stack.clear();
        self.search_query.clear();
        self.settings_open = false;
        let _ = self.config.save();
        self.reload_items();
        self.set_toast(format!("已关联文件夹: {name}"));
    }

    fn handle_paste_clipboard(&mut self) {
        let save_dir = self
            .active_folder_path()
            .unwrap_or_else(AppConfig::clips_dir);
        let res = paste_from_clipboard(self.hwnd, &save_dir);
        let tab_idx = self.config.active_tab_index;
        let subpath = self.subpath_stack.last().cloned();

        match res {
            PasteResult::ImageSaved(path) => {
                if let Some(tab) = self.config.tabs.get_mut(tab_idx) {
                    if let TabKind::Virtual { items } = &mut tab.kind {
                        let s = path.to_string_lossy().to_string();
                        if !items.iter().any(|e| e.eq_ignore_ascii_case(&s)) {
                            items.push(s);
                        }
                        let _ = self.config.save();
                    }
                }
                self.reload_items();
                self.set_toast("已保存截图到当前文件夹");
                self.render_now(0.0);
            }
            PasteResult::Files { paths, is_move } => {
                let mut done = 0usize;
                let mut skipped_same = 0usize;
                let mut failed = 0usize;
                let mut last_err: Option<String> = None;
                let mut is_real = false;
                if let Some(tab) = self.config.tabs.get_mut(tab_idx) {
                    match &mut tab.kind {
                        TabKind::Virtual { items } => {
                            for p in paths {
                                let s = p.to_string_lossy().to_string();
                                if !items.iter().any(|e| e.eq_ignore_ascii_case(&s)) {
                                    items.push(s);
                                    done += 1;
                                }
                            }
                            let _ = self.config.save();
                        }
                        TabKind::RealFolder { path: dir_path } => {
                            is_real = true;
                            let dest = subpath.unwrap_or_else(|| PathBuf::from(dir_path.as_str()));
                            for src in paths {
                                if is_move {
                                    match move_into_folder(&src, &dest) {
                                        Ok(MoveOutcome::Moved(_)) => done += 1,
                                        Ok(MoveOutcome::AlreadyInFolder) => skipped_same += 1,
                                        Err(e) => {
                                            failed += 1;
                                            last_err = Some(e);
                                        }
                                    }
                                } else {
                                    match copy_into_folder(&src, &dest) {
                                        Ok(_) => done += 1,
                                        Err(e) => {
                                            failed += 1;
                                            last_err = Some(e);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                self.reload_items();
                if is_real && is_move {
                    if done > 0 && failed == 0 {
                        self.set_toast(format!("已移入 {done} 项"));
                    } else if done > 0 {
                        self.set_toast(format!("已移入 {done} 项，{failed} 项失败"));
                    } else if skipped_same > 0 && failed == 0 {
                        self.set_toast("文件已在此文件夹中");
                    } else if let Some(err) = last_err {
                        self.set_toast(err);
                    }
                } else if done > 0 && failed == 0 {
                    self.set_toast(format!("已粘贴 {done} 项到当前文件夹"));
                } else if done > 0 {
                    self.set_toast(format!("已粘贴 {done} 项，{failed} 项失败"));
                } else if let Some(err) = last_err {
                    self.set_toast(err);
                }
                self.render_now(0.0);
            }
            PasteResult::Text(text) => {
                if self.search_focused {
                    if let Some(line) = text.lines().next() {
                        self.search_query.push_str(line.trim());
                        self.scroll_offset = 0.0;
                    }
                } else {
                    self.set_toast("剪贴板为文本（请复制截图或文件）");
                }
                self.render_now(0.0);
            }
            PasteResult::Empty => {
                self.set_toast("剪贴板为空");
                self.render_now(0.0);
            }
        }
    }

    fn show_tab_context_menu(&mut self, tab_idx: usize) {
        let is_real = matches!(
            self.config.tabs.get(tab_idx).map(|t| &t.kind),
            Some(TabKind::RealFolder { .. })
        );
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CTX_CHANGE_TAB_FOLDER as usize,
                PCWSTR(to_wide_null("更改关联文件夹...").as_ptr()),
            );
            if is_real {
                let _ = AppendMenuW(
                    hmenu,
                    MF_STRING,
                    CTX_OPEN_TAB_FOLDER as usize,
                    PCWSTR(to_wide_null("在资源管理器中打开目录").as_ptr()),
                );
            }
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CTX_RENAME_TAB as usize,
                PCWSTR(to_wide_null("重命名分组").as_ptr()),
            );
            if self.config.tabs.len() > 1 {
                let _ = AppendMenuW(
                    hmenu,
                    MF_STRING,
                    CTX_DEL_TAB as usize,
                    PCWSTR(to_wide_null("删除此分组").as_ptr()),
                );
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            self.in_modal_dialog = true;
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            self.in_modal_dialog = false;
            let _ = DestroyMenu(hmenu);

            match cmd.0 as u32 {
                CTX_CHANGE_TAB_FOLDER => {
                    self.change_tab_folder(tab_idx);
                    self.render_now(0.0);
                }
                CTX_OPEN_TAB_FOLDER => {
                    if let Some(TabConfig {
                        kind: TabKind::RealFolder { path },
                        ..
                    }) = self.config.tabs.get(tab_idx)
                    {
                        let p = std::path::Path::new(path);
                        let _ = std::fs::create_dir_all(p);
                        open_item(self.hwnd, p);
                    }
                }
                CTX_RENAME_TAB => {
                    if let Some(tab) = self.config.tabs.get(tab_idx) {
                        self.renaming_tab = Some(tab_idx);
                        self.renaming_index = None;
                        self.rename_buffer = tab.name.clone();
                        self.render_now(0.0);
                    }
                }
                CTX_DEL_TAB => {
                    if self.config.tabs.len() > 1 && tab_idx < self.config.tabs.len() {
                        self.config.tabs.remove(tab_idx);
                        if self.config.active_tab_index >= self.config.tabs.len() {
                            self.config.active_tab_index = self.config.tabs.len() - 1;
                        }
                        self.subpath_stack.clear();
                        let _ = self.config.save();
                        self.reload_items();
                        self.set_toast("已取消关联该分组");
                        self.render_now(0.0);
                    }
                }
                _ => {}
            }
        }
    }

    fn apply_new_hotkey(&mut self, hk: HotkeyConfig) {
        self.recording_hotkey = false;
        if self.hotkey.apply(&hk).is_ok() {
            self.config.hotkey = hk;
            let _ = self.config.save();
            self.set_toast("快捷键已更新");
        }
    }

    fn handle_drop_files(&mut self, hdrop: HDROP) {
        let dropped = extract_dropped_files(hdrop);
        if dropped.is_empty() {
            return;
        }
        let tab_idx = self.config.active_tab_index;
        let subpath = self.subpath_stack.last().cloned();

        if let Some(tab) = self.config.tabs.get_mut(tab_idx) {
            match &mut tab.kind {
                TabKind::Virtual { items } => {
                    let mut added = 0usize;
                    for p in dropped {
                        let s = p.to_string_lossy().to_string();
                        if !items.iter().any(|e| e.eq_ignore_ascii_case(&s)) {
                            items.push(s);
                            added += 1;
                        }
                    }
                    let _ = self.config.save();
                    self.set_toast(format!("已收藏 {added} 项"));
                }
                TabKind::RealFolder { path } => {
                    let dest = subpath.unwrap_or_else(|| PathBuf::from(path.as_str()));
                    let mut moved = 0usize;
                    let mut skipped_same = 0usize;
                    let mut failed = 0usize;
                    let mut last_err: Option<String> = None;
                    for src in dropped {
                        match move_into_folder(&src, &dest) {
                            Ok(MoveOutcome::Moved(_)) => moved += 1,
                            Ok(MoveOutcome::AlreadyInFolder) => skipped_same += 1,
                            Err(e) => {
                                failed += 1;
                                last_err = Some(e);
                            }
                        }
                    }
                    if moved > 0 && failed == 0 {
                        self.set_toast(format!("已移入 {moved} 项"));
                    } else if moved > 0 {
                        self.set_toast(format!("已移入 {moved} 项，{failed} 项失败"));
                    } else if skipped_same > 0 && failed == 0 {
                        self.set_toast("文件已在此文件夹中");
                    } else if let Some(err) = last_err {
                        self.set_toast(err);
                    }
                }
            }
        }
        self.reload_items();
        self.render_now(0.0);
    }

    fn handle_wheel(&mut self, delta: i16, wparam: WPARAM) {
        let ctrl_down = (wparam.0 & 0x0008) != 0; // MK_CONTROL
        let steps = delta as f32 / 120.0;
        if self.settings_open {
            let max_s = self
                .renderer
                .as_ref()
                .map(|r| r.last_settings_max_scroll)
                .unwrap_or(0.0);
            self.settings_scroll = (self.settings_scroll - steps * 42.0).clamp(0.0, max_s);
            self.render_now(0.0);
        } else if ctrl_down {
            self.config.icon_size = (self.config.icon_size + steps * 4.0).clamp(32.0, 80.0);
            let _ = self.config.save();
            self.render_now(0.0);
        } else {
            let max_s = self
                .renderer
                .as_ref()
                .map(|r| r.last_max_scroll)
                .unwrap_or(0.0);
            self.scroll_offset = (self.scroll_offset - steps * 46.0).clamp(0.0, max_s);
            self.render_now(0.0);
        }
    }

    fn handle_key_down(&mut self, vk: u32) {
        unsafe {
            if self.recording_hotkey {
                if vk == VK_ESCAPE.0 as u32 {
                    self.recording_hotkey = false;
                    self.render_now(0.0);
                    return;
                }
                // Ignore pure modifier presses until main key arrives
                if matches!(
                    vk as u16,
                    x if x == VK_CONTROL.0
                        || x == VK_MENU.0
                        || x == VK_SHIFT.0
                        || x == VK_LWIN.0
                        || x == VK_RWIN.0
                ) || vk == 0x11 || vk == 0x12 || vk == 0x10
                {
                    return;
                }
                let mut mods = 0u32;
                if GetKeyState(VK_CONTROL.0 as i32) < 0 {
                    mods |= MOD_CONTROL.0;
                }
                if GetKeyState(VK_MENU.0 as i32) < 0 {
                    mods |= MOD_ALT.0;
                }
                if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                    mods |= MOD_SHIFT.0;
                }
                if GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0 {
                    mods |= MOD_WIN.0;
                }
                // Require at least one modifier or F1-F12
                if mods != 0 || (0x70..=0x87).contains(&vk) {
                    let hk = HotkeyConfig {
                        mode: HotkeyMode::Combo,
                        modifiers: mods,
                        vk,
                    };
                    self.apply_new_hotkey(hk);
                    self.render_now(0.0);
                }
                return;
            }

            if self.renaming_index.is_some() || self.renaming_tab.is_some() {
                match vk as u16 {
                    x if x == VK_ESCAPE.0 => {
                        self.renaming_index = None;
                        self.renaming_tab = None;
                        self.render_now(0.0);
                    }
                    x if x == VK_RETURN.0 => {
                        if self.renaming_tab.is_some() {
                            self.commit_tab_rename();
                        } else {
                            self.commit_rename();
                        }
                    }
                    x if x == VK_BACK.0 => {
                        self.rename_buffer.pop();
                        self.render_now(0.0);
                    }
                    _ => {}
                }
                return;
            }

            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            if ctrl && vk == b'F' as u32 && !self.settings_open {
                self.search_focused = true;
                self.render_now(0.0);
                return;
            }
            if ctrl && vk == b'V' as u32 && !self.settings_open {
                self.handle_paste_clipboard();
                return;
            }

            match vk as u16 {
                x if x == VK_ESCAPE.0 => {
                    if !self.search_query.is_empty() {
                        self.search_query.clear();
                        self.scroll_offset = 0.0;
                        self.render_now(0.0);
                    } else if self.settings_open {
                        self.settings_open = false;
                        self.render_now(0.0);
                    } else if self.subpath_stack.pop().is_some() {
                        self.reload_items();
                        self.render_now(0.0);
                    } else {
                        self.hide_drawer();
                    }
                }
                x if x == VK_BACK.0 => {
                    if self.search_focused {
                        self.search_query.pop();
                        self.scroll_offset = 0.0;
                        self.render_now(0.0);
                    } else if !self.settings_open && self.subpath_stack.pop().is_some() {
                        self.reload_items();
                        self.render_now(0.0);
                    }
                }
                x if x == VK_RETURN.0 => {
                    if let Some(idx) = self.selected_index {
                        self.activate_item(idx);
                    }
                }
                x if x == VK_F2.0 => {
                    let is_real = matches!(
                        self.config.tabs.get(self.config.active_tab_index).map(|t| &t.kind),
                        Some(TabKind::RealFolder { .. })
                    );
                    if is_real && !self.settings_open {
                        if let Some(idx) = self.selected_index {
                            let filtered = filter_items(&self.items, &self.search_query);
                            if let Some(it) = filtered.get(idx) {
                                self.renaming_index = Some(idx);
                                self.rename_buffer = it.name.clone();
                                self.render_now(0.0);
                            }
                        }
                    }
                }
                x if x == VK_DELETE.0 => {
                    if !self.search_focused && !self.settings_open {
                        if let Some(idx) = self.selected_index {
                            self.delete_selected_item(idx);
                            self.render_now(0.0);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_char(&mut self, ch_code: u32) {
        if self.recording_hotkey {
            return;
        }
        let Some(c) = char::from_u32(ch_code) else {
            return;
        };
        if c.is_control() {
            return;
        }
        if self.renaming_index.is_some() || self.renaming_tab.is_some() {
            self.rename_buffer.push(c);
            self.render_now(0.0);
            return;
        }
        if !self.settings_open {
            self.search_focused = true;
            self.search_query.push(c);
            self.scroll_offset = 0.0;
            self.render_now(0.0);
        }
    }

    fn commit_tab_rename(&mut self) {
        let Some(idx) = self.renaming_tab.take() else {
            return;
        };
        let trimmed = self.rename_buffer.trim().to_string();
        if !trimmed.is_empty() {
            if let Some(tab) = self.config.tabs.get_mut(idx) {
                tab.name = trimmed;
                let _ = self.config.save();
                self.set_toast("分组已重命名");
            }
        }
        self.render_now(0.0);
    }

    fn commit_rename(&mut self) {
        let Some(idx) = self.renaming_index.take() else {
            return;
        };
        let new_name = self.rename_buffer.clone();
        let filtered = filter_items(&self.items, &self.search_query);
        if let Some(item) = filtered.get(idx) {
            match rename_item(&item.path, &new_name) {
                Ok(_) => {
                    self.reload_items();
                    self.set_toast("重命名成功");
                }
                Err(e) => {
                    self.set_toast(e);
                }
            }
        }
        self.render_now(0.0);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
    ) as *mut AppState;

    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    if msg == state.msg_show_existing && state.msg_show_existing != 0 {
        state.toggle_drawer();
        return LRESULT(0);
    }
    if msg == state.msg_taskbar_created && state.msg_taskbar_created != 0 {
        state._tray.readd();
        return LRESULT(0);
    }

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                state.toggle_drawer();
            }
            LRESULT(0)
        }
        WM_APP_TOGGLE_PANEL => {
            state.toggle_drawer();
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            // WM_LBUTTONUP = 0x0202, WM_RBUTTONUP = 0x0205
            if ev == 0x0202 {
                state.toggle_drawer();
            } else if ev == 0x0205 {
                state._tray.show_context_menu();
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            match cmd {
                MENU_TOGGLE => state.toggle_drawer(),
                MENU_OPEN_FOLDER => state.open_active_folder(),
                MENU_SETTINGS => state.show_drawer(true),
                MENU_AUTOSTART => {
                    state.toggle_autostart();
                    if state.vis == DrawerVis::Visible {
                        state.render_now(0.0);
                    }
                }
                MENU_EXIT => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) as u32;
            if active == WA_INACTIVE
                && state.vis == DrawerVis::Visible
                && !state.config.pinned
                && !state.in_modal_dialog
                && !state.is_dragging
                && state.active_resize.is_none()
                && !state.recording_hotkey
            {
                state.hide_drawer();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if state.active_resize.take().is_some() {
                let _ = state.config.save();
            }
            if state.active_slider.take().is_some() {
                let _ = state.config.save();
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                let x_dip = pt.x as f32 / state.dpi_scale.max(0.5);
                let y_dip = pt.y as f32 / state.dpi_scale.max(0.5);
                let edge = state
                    .active_resize
                    .or_else(|| state.hit_test_resize_edge(x_dip, y_dip));
                let cursor_id = match edge {
                    Some(ResizeEdge::Left) => IDC_SIZEWE,
                    Some(ResizeEdge::Top | ResizeEdge::Bottom) => IDC_SIZENS,
                    Some(ResizeEdge::TopLeft) => IDC_SIZENWSE,
                    Some(ResizeEdge::BottomLeft) => IDC_SIZENESW,
                    None => IDC_ARROW,
                };
                if let Ok(cur) = LoadCursorW(None, cursor_id) {
                    let _ = SetCursor(cur);
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_ANIM => state.tick_animation(),
                TIMER_HOTKEY_HEAL => {
                    state.hotkey.self_heal();
                    state._tray.ensure_added();
                }
                TIMER_BACKDROP_REFRESH => {
                    if state.vis == DrawerVis::Visible
                        && !state.is_dragging
                        && state.active_resize.is_none()
                        && state.active_slider.is_none()
                    {
                        if state.renaming_index.is_none()
                            && state.renaming_tab.is_none()
                            && state.current_dir_mtime() != state.last_dir_mtime
                        {
                            state.reload_items_preserve_scroll();
                        }
                        state.capture_backdrop();
                        state.render_now(0.0);
                    }
                }
                TIMER_TOAST => {
                    let _ = KillTimer(hwnd, TIMER_TOAST);
                    state.status_toast = None;
                    if state.vis == DrawerVis::Visible {
                        state.render_now(0.0);
                    }
                }
                TIMER_TRIM_MEM => {
                    let _ = KillTimer(hwnd, TIMER_TRIM_MEM);
                    if state.vis == DrawerVis::Hidden {
                        trim_working_set();
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            state.handle_mouse_move(x, y, wparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            state.handle_lbutton_down(x, y);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            state.handle_lbutton_up();
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            state.handle_lbutton_dblclk(x, y);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            state.handle_rbutton_up(x, y);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            state.handle_wheel(delta, wparam);
            LRESULT(0)
        }
        WM_DROPFILES => {
            state.handle_drop_files(HDROP(wparam.0 as *mut std::ffi::c_void));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            state.handle_key_down(wparam.0 as u32);
            LRESULT(0)
        }
        WM_CHAR => {
            state.handle_char(wparam.0 as u32);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if matches!(state.vis, DrawerVis::Visible | DrawerVis::SlidingIn) {
                state.compute_dock_geometry();
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    state.dock_x,
                    state.dock_y,
                    state.win_w,
                    state.win_h,
                    SWP_NOACTIVATE,
                );
                state.capture_backdrop();
                state.render_now(0.0);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn trim_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}
