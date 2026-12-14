use crate::config::{to_wide_null, TabConfig, TabKind};
use std::ffi::OsString;
use std::io::BufWriter;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, FALSE, HGLOBAL, HWND, POINT, SYSTEMTIME, TRUE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_BITMAP, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    DragQueryFileW, SHFileOperationW, ShellExecuteW, DROPFILES, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FO_DELETE, HDROP, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[derive(Debug, Clone)]
pub struct FileItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified_secs: u64,
    pub exists: bool,
}

impl FileItem {
    pub fn from_path(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        if let Ok(meta) = std::fs::metadata(&path) {
            let is_dir = meta.is_dir();
            let size = if is_dir { 0 } else { meta.len() };
            let modified_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Self {
                name,
                path,
                is_dir,
                size,
                modified_secs,
                exists: true,
            }
        } else {
            Self {
                name,
                path,
                is_dir: false,
                size: 0,
                modified_secs: 0,
                exists: false,
            }
        }
    }

    pub fn formatted_size(&self) -> String {
        if !self.exists {
            return "未找到".to_string();
        }
        if self.is_dir {
            return "文件夹".to_string();
        }
        format_bytes(self.size)
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

pub fn load_tab_items(tab: &TabConfig, current_subpath: Option<&Path>) -> Vec<FileItem> {
    let mut items = match &tab.kind {
        TabKind::RealFolder { path } => {
            let target = current_subpath.unwrap_or_else(|| Path::new(path));
            read_directory(target)
        }
        TabKind::Virtual { items } => items
            .iter()
            .map(|p| FileItem::from_path(PathBuf::from(p)))
            .collect(),
    };

    items.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items
}

pub fn read_directory(dir: &Path) -> Vec<FileItem> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            // Skip desktop.ini and system hidden clutter like ~$ temp Office locks
            if name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db") {
                continue;
            }
        }
        out.push(FileItem::from_path(path));
    }
    out
}

pub fn filter_items<'a>(items: &'a [FileItem], query: &str) -> Vec<&'a FileItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return items.iter().collect();
    }
    items
        .iter()
        .filter(|it| it.name.to_lowercase().contains(&q))
        .collect()
}

pub fn open_item(hwnd: HWND, path: &Path) {
    let verb = to_wide_null("open");
    let file = to_wide_null(&path.to_string_lossy());
    unsafe {
        let _ = ShellExecuteW(
            hwnd,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn reveal_in_explorer(hwnd: HWND, path: &Path) {
    let verb = to_wide_null("open");
    let exe = to_wide_null("explorer.exe");
    let args = to_wide_null(&format!("/select,\"{}\"", path.to_string_lossy()));
    unsafe {
        let _ = ShellExecuteW(
            hwnd,
            PCWSTR(verb.as_ptr()),
            PCWSTR(exe.as_ptr()),
            PCWSTR(args.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let wide = to_wide_null(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, byte_len);
        let _ = GlobalUnlock(hmem);

        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(
            CF_UNICODETEXT.0 as u32,
            windows::Win32::Foundation::HANDLE(hmem.0),
        )
        .is_ok();
        let _ = CloseClipboard();
        ok
    }
}

pub fn copy_file_to_clipboard(hwnd: HWND, path: &Path) -> bool {
    let mut wide_paths: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    wide_paths.push(0); // null terminate single path
    wide_paths.push(0); // double null terminate list

    let header_size = std::mem::size_of::<DROPFILES>();
    let paths_bytes = wide_paths.len() * std::mem::size_of::<u16>();
    let total_size = header_size + paths_bytes;

    unsafe {
        let Ok(hmem): Result<HGLOBAL, _> = GlobalAlloc(GMEM_MOVEABLE, total_size) else {
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            return false;
        }
        let df = DROPFILES {
            pFiles: header_size as u32,
            pt: POINT::default(),
            fNC: FALSE,
            fWide: TRUE,
        };
        std::ptr::write(ptr as *mut DROPFILES, df);
        std::ptr::copy_nonoverlapping(
            wide_paths.as_ptr() as *const u8,
            ptr.add(header_size),
            paths_bytes,
        );
        let _ = GlobalUnlock(hmem);

        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(
            CF_HDROP.0 as u32,
            windows::Win32::Foundation::HANDLE(hmem.0),
        )
        .is_ok();
        let _ = CloseClipboard();
        ok
    }
}

pub fn rename_item(old_path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err("文件名不能为空".to_string());
    }
    if trimmed.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("文件名包含非法字符".to_string());
    }
    let Some(parent) = old_path.parent() else {
        return Err("无法确定父目录".to_string());
    };
    let target = parent.join(trimmed);
    if target.exists() {
        return Err("目标名称已存在".to_string());
    }
    std::fs::rename(old_path, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

pub fn delete_to_recycle_bin(hwnd: HWND, path: &Path) -> bool {
    let mut from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    from.push(0);
    from.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd,
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION).0 as u16,
        fAnyOperationsAborted: BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };

    unsafe { SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted.0 == 0 }
}

#[derive(Debug)]
pub enum PasteResult {
    Files(Vec<PathBuf>),
    ImageSaved(PathBuf),
    Text(String),
    Empty,
}

pub fn paste_from_clipboard(hwnd: HWND, clips_dir: &Path) -> PasteResult {
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return PasteResult::Empty;
        }

        let res = (|| {
            // 1. Files copied in Explorer or another app
            if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() {
                if let Ok(h) = GetClipboardData(CF_HDROP.0 as u32) {
                    let hdrop = HDROP(h.0);
                    let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                    let mut paths = Vec::new();
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, None);
                        if len == 0 {
                            continue;
                        }
                        let mut buf = vec![0u16; (len + 1) as usize];
                        let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                        if copied > 0 {
                            paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..copied as usize])));
                        }
                    }
                    if !paths.is_empty() {
                        return PasteResult::Files(paths);
                    }
                }
            }

            // 2. Screenshot / image bitmap -> save as PNG inside clips_dir
            if IsClipboardFormatAvailable(CF_BITMAP.0 as u32).is_ok() {
                if let Ok(h) = GetClipboardData(CF_BITMAP.0 as u32) {
                    let hbm = HBITMAP(h.0);
                    if let Some(saved) = save_hbitmap_to_png(hbm, clips_dir) {
                        return PasteResult::ImageSaved(saved);
                    }
                }
            }

            // 3. Plain Unicode text
            if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() {
                if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
                    let hmem = HGLOBAL(h.0);
                    let ptr = GlobalLock(hmem) as *const u16;
                    if !ptr.is_null() {
                        let len = (0..).take_while(|&i| *ptr.add(i) != 0).count();
                        let slice = std::slice::from_raw_parts(ptr, len);
                        let s = String::from_utf16_lossy(slice);
                        let _ = GlobalUnlock(hmem);
                        if !s.trim().is_empty() {
                            return PasteResult::Text(s);
                        }
                    }
                }
            }

            PasteResult::Empty
        })();

        let _ = CloseClipboard();
        res
    }
}

unsafe fn save_hbitmap_to_png(hbm: HBITMAP, clips_dir: &Path) -> Option<PathBuf> {
    if hbm.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    if GetObjectW(
        hbm,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut std::ffi::c_void),
    ) == 0
    {
        return None;
    }
    let w = bm.bmWidth.max(1) as u32;
    let h = bm.bmHeight.max(1) as u32;

    let hdc = CreateCompatibleDC(None);
    if hdc.is_invalid() {
        return None;
    }

    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: -(h as i32), // top-down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        hdc,
        hbm,
        0,
        h,
        Some(pixels.as_mut_ptr() as *mut std::ffi::c_void),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(hdc);
    if lines == 0 {
        return None;
    }

    let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2); // BGRA -> RGBA
        if !has_alpha {
            px[3] = 255;
        }
    }

    if std::fs::create_dir_all(clips_dir).is_err() {
        return None;
    }

    let st: SYSTEMTIME = GetLocalTime();
    let base = format!(
        "截图_{:04}{:02}{:02}_{:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    );
    let mut dest = clips_dir.join(format!("{base}.png"));
    if dest.exists() {
        for i in 1..1000 {
            let candidate = clips_dir.join(format!("{base}_{i}.png"));
            if !candidate.exists() {
                dest = candidate;
                break;
            }
        }
    }

    let file = std::fs::File::create(&dest).ok()?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header().ok()?;
    png_writer.write_image_data(&pixels).ok()?;
    Some(dest)
}

pub fn copy_into_folder(src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let Some(file_name) = src.file_name() else {
        return Err("无效路径".to_string());
    };
    if src.parent() == Some(dest_dir) {
        return Ok(src.to_path_buf());
    }
    let mut dest = dest_dir.join(file_name);
    if dest.exists() {
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
        let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("");
        for i in 1..1000 {
            let candidate = if ext.is_empty() {
                format!("{stem} ({i})")
            } else {
                format!("{stem} ({i}).{ext}")
            };
            let p = dest_dir.join(candidate);
            if !p.exists() {
                dest = p;
                break;
            }
        }
    }

    if src.is_dir() {
        copy_dir_recursive(src, &dest)?;
    } else {
        std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
    }
    Ok(dest)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_formatting_works() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn filter_is_case_insensitive() {
        let items = vec![
            FileItem {
                name: "Report_2026.pdf".into(),
                path: PathBuf::from("Report_2026.pdf"),
                is_dir: false,
                size: 100,
                modified_secs: 0,
                exists: true,
            },
            FileItem {
                name: "Notes.txt".into(),
                path: PathBuf::from("Notes.txt"),
                is_dir: false,
                size: 10,
                modified_secs: 0,
                exists: true,
            },
        ];
        let matched = filter_items(&items, "report");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].name, "Report_2026.pdf");
    }
}
