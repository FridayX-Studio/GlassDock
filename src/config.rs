use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlassConfig {
    pub theme: GlassTheme,
    pub blur_px: f32,
    pub refraction: f32,
    pub chromatic_aberration: f32,
    pub corner_radius: f32,
    pub panel_width: f32,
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
        }
    }
}

impl GlassConfig {
    pub fn clamp(&mut self) {
        self.blur_px = self.blur_px.clamp(0.0, 40.0);
        self.refraction = self.refraction.clamp(0.0, 1.0);
        self.chromatic_aberration = self.chromatic_aberration.clamp(0.0, 1.0);
        self.corner_radius = self.corner_radius.clamp(8.0, 36.0);
        self.panel_width = self.panel_width.clamp(280.0, 720.0);
    }
}

pub const CURRENT_CONFIG_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub config_version: u32,
    pub hotkey: HotkeyConfig,
    pub tabs: Vec<TabConfig>,
    pub active_tab_index: usize,
    pub view_mode: ViewMode,
    pub icon_size: f32,
    pub glass: GlassConfig,
    pub pinned: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let tabs = vec![TabConfig {
            id: "box_1".to_string(),
            name: "文件盒".to_string(),
            kind: TabKind::Virtual { items: Vec::new() },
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
                    cfg.config_version = CURRENT_CONFIG_VERSION;
                    cfg.hotkey = HotkeyConfig::default();
                    cfg.tabs = Self::default().tabs;
                    cfg.active_tab_index = 0;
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
            *self = Self::default();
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
const RUN_VALUE_NAME: &str = "GlassDock";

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
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut data_size),
        );
        let _ = RegCloseKey(hkey);
        status == ERROR_SUCCESS && data_size > 0
    }
}

pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        let open_res = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        );
        if open_res != ERROR_SUCCESS {
            return Err(format!("无法打开开机自启注册表项: {:?}", open_res));
        }

        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let quoted = format!("\"{}\"", exe.to_string_lossy());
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
                Ok(())
            } else {
                Err(format!("写入开机自启失败: {:?}", st))
            }
        } else {
            let st = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            if st == ERROR_SUCCESS || st.0 == 2 {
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
    fn default_is_blank_virtual_box_with_double_ctrl() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.hotkey.mode, HotkeyMode::DoubleCtrl);
        assert_eq!(cfg.tabs.len(), 1);
        assert_eq!(cfg.tabs[0].name, "文件盒");
        assert!(matches!(&cfg.tabs[0].kind, TabKind::Virtual { items } if items.is_empty()));
    }

    #[test]
    fn hotkey_label_formatting() {
        assert_eq!(mod_label(MOD_ALT.0, 0x20), "Alt + Space");
        assert_eq!(mod_label(0, 0x76), "F7");
        assert_eq!(mod_label(MOD_CONTROL.0 | MOD_SHIFT.0, b'Q' as u32), "Ctrl + Shift + Q");
    }
}
