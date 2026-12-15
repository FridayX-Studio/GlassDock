use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD, REG_OPTION_NON_VOLATILE,
    REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyMode {
    Combo,
    DoubleCtrl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyConfig {
    pub mode: HotkeyMode,
    pub modifiers: u32,
    pub vk: u32,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            mode: HotkeyMode::DoubleCtrl,
            modifiers: 0,
            vk: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TabKind {
    RealFolder { path: String },
    Virtual { items: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabConfig {
    pub id: String,
    pub name: String,
    pub kind: TabKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlassTheme {
    System,
    Light,
    Dark,
}

pub const MIN_PANEL_WIDTH: f32 = 280.0;
pub const MAX_PANEL_WIDTH: f32 = 720.0;
pub const MIN_PANEL_HEIGHT: f32 = 320.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassConfig {
    pub theme: GlassTheme,
    pub blur_px: f32,
    pub refraction: f32,
    pub chromatic_aberration: f32,
    pub corner_radius: f32,
    pub panel_width: f32,
    pub panel_height: Option<f32>,
    pub panel_top_offset: Option<f32>,
}

impl Default for GlassConfig {
    fn default() -> Self {
        Self {
            theme: GlassTheme::System,
            blur_px: 18.0,
            refraction: 0.45,
            chromatic_aberration: 0.35,
            corner_radius: 24.0,
            panel_width: 390.0,
            panel_height: None,
            panel_top_offset: None,
        }
    }
}

impl GlassConfig {
    pub fn clamp(&mut self) {
        self.blur_px = self.blur_px.clamp(0.0, 40.0);
        self.refraction = self.refraction.clamp(0.0, 1.0);
        self.chromatic_aberration = self.chromatic_aberration.clamp(0.0, 1.0);
        self.corner_radius = self.corner_radius.clamp(8.0, 36.0);
        self.panel_width = self.panel_width.clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH);
        if let Some(ref mut h) = self.panel_height {
            *h = h.clamp(MIN_PANEL_HEIGHT, 2400.0);
        }
        if let Some(ref mut y) = self.panel_top_offset {
            *y = y.clamp(0.0, 2400.0);
        }
    }

    pub fn reset_visual_defaults(&mut self) {
        let def = Self::default();
        self.theme = def.theme;
        self.blur_px = def.blur_px;
        self.refraction = def.refraction;
        self.chromatic_aberration = def.chromatic_aberration;
        self.corner_radius = def.corner_radius;
    }
}

pub const CURRENT_CONFIG_VERSION: u32 = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub config_version: u32,
    pub hotkey: HotkeyConfig,
    pub tabs: Vec<TabConfig>,
    pub active_tab_index: usize,
    pub view_mode: ViewMode,
    pub icon_size: f32,
    pub glass: GlassConfig,
    pub pinned: bool,
    pub autostart: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_dir = Self::default_drawer_dir();
        let tabs = vec![TabConfig {
            id: "box_1".to_string(),
            name: "文件盒".to_string(),
            kind: TabKind::RealFolder {
                path: default_dir.to_string_lossy().into_owned(),
            },
        }];

        Self {
            config_version: CURRENT_CONFIG_VERSION,
            hotkey: HotkeyConfig::default(),
            tabs,
            active_tab_index: 0,
            view_mode: ViewMode::Grid,
            icon_size: 48.0,
            glass: GlassConfig::default(),
            pinned: false,
            autostart: false,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable = dir.join("glassdock.json");
                if portable.exists() || is_dir_writable(dir) {
                    return portable;
                }
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("GlassDock").join("config.json");
        }
        PathBuf::from("glassdock.json")
    }

    pub fn default_drawer_dir() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if is_dir_writable(dir) {
                    return dir.join("GlassDock_Box");
                }
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("GlassDock").join("Box");
        }
        PathBuf::from("GlassDock_Box")
    }

    pub fn clips_dir() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if is_dir_writable(dir) {
                    return dir.join("GlassDock_Clips");
                }
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("GlassDock").join("Clips");
        }
        PathBuf::from("GlassDock_Clips")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
                if cfg.config_version < CURRENT_CONFIG_VERSION {
                    cfg.migrate_to_current(Self::default_drawer_dir());
                    cfg.sanitize();
                    let _ = cfg.save();
                    return cfg;
                }
                cfg.sanitize();
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    fn migrate_to_current(&mut self, default_dir: PathBuf) {
        if self.config_version < 2 {
            self.hotkey = HotkeyConfig::default();
            self.tabs = vec![TabConfig {
                id: "box_1".to_string(),
                name: "文件盒".to_string(),
                kind: TabKind::RealFolder {
                    path: default_dir.to_string_lossy().into_owned(),
                },
            }];
            self.active_tab_index = 0;
        } else if self.config_version < 3 {
            let mut virtual_migrated = 0usize;
            for tab in &mut self.tabs {
                if matches!(tab.kind, TabKind::Virtual { .. }) {
                    let folder = if virtual_migrated == 0 {
                        default_dir.clone()
                    } else {
                        let safe_name = sanitize_folder_component(&tab.name, virtual_migrated);
                        default_dir.join(safe_name)
                    };
                    virtual_migrated += 1;
                    tab.kind = TabKind::RealFolder {
                        path: folder.to_string_lossy().into_owned(),
                    };
                }
            }
        }
        self.config_version = CURRENT_CONFIG_VERSION;
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())
    }

    pub fn sanitize(&mut self) {
        self.icon_size = self.icon_size.clamp(32.0, 80.0);
        self.glass.clamp();
        if self.tabs.is_empty() {
            self.tabs = Self::default().tabs;
        }
        if self.active_tab_index >= self.tabs.len() {
            self.active_tab_index = 0;
        }
    }

    pub fn effective_is_dark(&self) -> bool {
        match self.glass.theme {
            GlassTheme::Light => false,
            GlassTheme::Dark => true,
            GlassTheme::System => !system_uses_light_theme(),
        }
    }
}

fn sanitize_folder_component(name: &str, idx: usize) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        format!("分组_{idx}")
    } else {
        trimmed.to_string()
    }
}

fn is_dir_writable(dir: &std::path::Path) -> bool {
    let probe = dir.join(".glassdock_write_test");
    if std::fs::write(&probe, b"").is_ok() {
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsString::from(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn system_uses_light_theme() -> bool {
    let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = to_wide_null("AppsUseLightTheme");
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return true;
        }
        let mut data: u32 = 1;
        let mut data_size: u32 = std::mem::size_of::<u32>() as u32;
        let mut val_type = REG_DWORD;
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut data_size),
        );
        let _ = RegCloseKey(hkey);
        if status == ERROR_SUCCESS {
            data != 0
        } else {
            true
        }
    }
}

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const RUN_VALUE_NAME: &str = "GlassDock";

fn extract_exe_path_from_run_cmd(raw: &str) -> &str {
    let trimmed = raw.trim().trim_end_matches('\0').trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return &rest[..end];
        }
    }
    trimmed
}

fn strip_verbatim_prefix(path: &str) -> &str {
    path.strip_prefix(r"\\?\").unwrap_or(path)
}

fn is_startup_approved_disabled() -> bool {
    let subkey = to_wide_null(STARTUP_APPROVED_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let mut buf = [0u8; 32];
        let mut data_size: u32 = buf.len() as u32;
        let mut val_type = REG_BINARY;
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut data_size),
        );
        let _ = RegCloseKey(hkey);
        if status == ERROR_SUCCESS && data_size >= 1 {
            buf[0] != 0x02
        } else {
            false
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let mut data_size: u32 = 0;
        let mut val_type = REG_SZ;
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut data_size),
        );
        if status != ERROR_SUCCESS || data_size < 2 {
            let _ = RegCloseKey(hkey);
            return false;
        }
        let mut wide_buf = vec![0u16; (data_size as usize + 1) / 2];
        let mut actual_size = (wide_buf.len() * std::mem::size_of::<u16>()) as u32;
        let status2 = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(wide_buf.as_mut_ptr() as *mut u8),
            Some(&mut actual_size),
        );
        let _ = RegCloseKey(hkey);
        if status2 != ERROR_SUCCESS {
            return false;
        }
        let used_u16 = (actual_size as usize) / 2;
        let raw_str = String::from_utf16_lossy(&wide_buf[..used_u16]);
        let exe_str = extract_exe_path_from_run_cmd(&raw_str);
        if exe_str.is_empty() || !Path::new(exe_str).exists() {
            return false;
        }
    }
    !is_startup_approved_disabled()
}

fn clear_startup_approved_entry() {
    let subkey = to_wide_null(STARTUP_APPROVED_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        ) == ERROR_SUCCESS
        {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        let open_res = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if open_res != ERROR_SUCCESS {
            return Err(format!("无法打开开机自启注册表项: {:?}", open_res));
        }

        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let exe_lossy = exe.to_string_lossy();
            let clean_path = strip_verbatim_prefix(&exe_lossy);
            let quoted = format!("\"{}\"", clean_path);
            let wide = to_wide_null(&quoted);
            let byte_slice = std::slice::from_raw_parts(
                wide.as_ptr() as *const u8,
                wide.len() * std::mem::size_of::<u16>(),
            );
            let st = RegSetValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                0,
                REG_SZ,
                Some(byte_slice),
            );
            if st == ERROR_SUCCESS {
                clear_startup_approved_entry();
                Ok(())
            } else {
                Err(format!("写入开机自启失败: {:?}", st))
            }
        } else {
            let st = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            if st == ERROR_SUCCESS || st.0 == 2 {
                clear_startup_approved_entry();
                Ok(())
            } else {
                Err(format!("移除开机自启失败: {:?}", st))
            }
        };
        let _ = RegCloseKey(hkey);
        res
    }
}

pub fn mod_label(modifiers: u32, vk: u32) -> String {
    let mut parts = Vec::new();
    if modifiers & MOD_CONTROL.0 != 0 {
        parts.push("Ctrl".to_string());
    }
    if modifiers & MOD_ALT.0 != 0 {
        parts.push("Alt".to_string());
    }
    if modifiers & MOD_SHIFT.0 != 0 {
        parts.push("Shift".to_string());
    }
    if modifiers & MOD_WIN.0 != 0 {
        parts.push("Win".to_string());
    }
    parts.push(vk_name(vk));
    parts.join(" + ")
}

pub fn vk_name(vk: u32) -> String {
    match vk {
        0x20 => "Space".to_string(),
        0x09 => "Tab".to_string(),
        0x0D => "Enter".to_string(),
        0x1B => "Esc".to_string(),
        0x08 => "Backspace".to_string(),
        0x2E => "Delete".to_string(),
        0x2D => "Insert".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0xC0 => "`".to_string(),
        0xBD => "-".to_string(),
        0xBB => "=".to_string(),
        0xDB => "[".to_string(),
        0xDD => "]".to_string(),
        0xDC => "\\".to_string(),
        0xBA => ";".to_string(),
        0xDE => "'".to_string(),
        0xBC => ",".to_string(),
        0xBE => ".".to_string(),
        0xBF => "/".to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => {
            char::from_u32(vk).map(|c| c.to_string()).unwrap_or_else(|| format!("0x{vk:X}"))
        }
        _ => format!("VK(0x{vk:X})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_clamp() {
        let mut cfg = AppConfig::default();
        cfg.glass.blur_px = 999.0;
        cfg.glass.refraction = -5.0;
        cfg.icon_size = 10.0;
        cfg.sanitize();
        assert_eq!(cfg.glass.blur_px, 40.0);
        assert_eq!(cfg.glass.refraction, 0.0);
        assert_eq!(cfg.icon_size, 32.0);

        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn default_is_real_folder_box_with_double_ctrl() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.config_version, CURRENT_CONFIG_VERSION);
        assert_eq!(cfg.hotkey.mode, HotkeyMode::DoubleCtrl);
        assert_eq!(cfg.tabs.len(), 1);
        assert_eq!(cfg.tabs[0].name, "文件盒");
        assert!(matches!(&cfg.tabs[0].kind, TabKind::RealFolder { path } if !path.is_empty()));
    }

    #[test]
    fn migrate_v2_virtual_tabs_to_real_folders_preserving_settings() {
        let v2_json = r#"{
            "config_version": 2,
            "hotkey": { "mode": "Combo", "modifiers": 1, "vk": 32 },
            "tabs": [
                { "id": "box_1", "name": "文件盒", "kind": { "type": "Virtual", "items": ["C:\\a.txt"] } },
                { "id": "virtual_2", "name": "工作", "kind": { "type": "Virtual", "items": [] } }
            ],
            "active_tab_index": 1,
            "view_mode": "List",
            "icon_size": 56.0,
            "glass": {
                "theme": "Dark",
                "blur_px": 22.0,
                "refraction": 0.6,
                "chromatic_aberration": 0.4,
                "corner_radius": 20.0,
                "panel_width": 440.0
            },
            "pinned": true,
            "autostart": true
        }"#;
        let mut cfg: AppConfig = serde_json::from_str(v2_json).unwrap();
        let base = PathBuf::from(r"D:\MyGlassBox");
        cfg.migrate_to_current(base.clone());
        cfg.sanitize();

        assert_eq!(cfg.config_version, CURRENT_CONFIG_VERSION);
        assert_eq!(cfg.hotkey.mode, HotkeyMode::Combo);
        assert_eq!(cfg.glass.panel_width, 440.0);
        assert!(cfg.pinned);
        assert!(cfg.autostart);
        assert_eq!(cfg.active_tab_index, 1);
        assert_eq!(cfg.tabs.len(), 2);
        assert_eq!(
            cfg.tabs[0].kind,
            TabKind::RealFolder {
                path: base.to_string_lossy().into_owned()
            }
        );
        assert_eq!(
            cfg.tabs[1].kind,
            TabKind::RealFolder {
                path: base.join("工作").to_string_lossy().into_owned()
            }
        );
    }

    #[test]
    fn hotkey_label_formatting() {
        assert_eq!(mod_label(MOD_ALT.0, 0x20), "Alt + Space");
        assert_eq!(mod_label(0, 0x76), "F7");
        assert_eq!(mod_label(MOD_CONTROL.0 | MOD_SHIFT.0, b'Q' as u32), "Ctrl + Shift + Q");
    }

    #[test]
    fn legacy_v03_config_preserves_width_and_defaults_new_fields() {
        let legacy_json = r#"{
            "config_version": 2,
            "hotkey": { "mode": "DoubleCtrl", "modifiers": 0, "vk": 0 },
            "tabs": [{ "id": "box_1", "name": "文件盒", "kind": { "type": "Virtual", "items": [] } }],
            "active_tab_index": 0,
            "view_mode": "Grid",
            "icon_size": 48.0,
            "glass": {
                "theme": "System",
                "blur_px": 0.0,
                "refraction": 0.2,
                "chromatic_aberration": 0.2,
                "corner_radius": 20.0,
                "panel_width": 280.0
            },
            "pinned": false
        }"#;
        let mut parsed: AppConfig = serde_json::from_str(legacy_json).unwrap();
        parsed.sanitize();
        assert_eq!(parsed.glass.panel_width, 280.0);
        assert_eq!(parsed.glass.panel_height, None);
        assert_eq!(parsed.glass.panel_top_offset, None);
        assert!(!parsed.autostart);
    }

    #[test]
    fn panel_height_clamp_and_reset_visual_defaults_preserves_size() {
        let mut cfg = AppConfig::default();
        cfg.glass.panel_width = 510.0;
        cfg.glass.panel_height = Some(120.0);
        cfg.glass.panel_top_offset = Some(-40.0);
        cfg.glass.blur_px = 5.0;
        cfg.sanitize();
        assert_eq!(cfg.glass.panel_height, Some(MIN_PANEL_HEIGHT));
        assert_eq!(cfg.glass.panel_top_offset, Some(0.0));

        cfg.glass.reset_visual_defaults();
        assert_eq!(cfg.glass.blur_px, GlassConfig::default().blur_px);
        assert_eq!(cfg.glass.panel_width, 510.0);
        assert_eq!(cfg.glass.panel_height, Some(MIN_PANEL_HEIGHT));
        assert_eq!(cfg.glass.panel_top_offset, Some(0.0));
    }
}
