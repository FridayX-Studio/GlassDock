use crate::config::to_wide_null;
use std::collections::HashMap;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1RenderTarget, D2D1_BITMAP_PROPERTIES,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SYSICONINDEX,
    SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

pub struct CachedIcon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub bitmap: Option<ID2D1Bitmap>,
}

pub struct IconCache {
    entries: HashMap<String, CachedIcon>,
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Release GPU bitmaps & cached icon buffers when the drawer hides to keep idle RAM ultra-low.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn invalidate_bitmaps(&mut self) {
        for entry in self.entries.values_mut() {
            entry.bitmap = None;
        }
    }

    pub fn get_bitmap(
        &mut self,
        rt: &ID2D1RenderTarget,
        path: &Path,
        is_dir: bool,
        exists: bool,
    ) -> Option<ID2D1Bitmap> {
        let key = cache_key(path, is_dir, exists);
        if !self.entries.contains_key(&key) {
            if let Some(icon) = extract_icon_pixels(path, is_dir, exists) {
                self.entries.insert(key.clone(), icon);
            } else {
                return None;
            }
        }

        let entry = self.entries.get_mut(&key)?;
        if entry.bitmap.is_none() {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                width: entry.width,
                height: entry.height,
            };
            unsafe {
                if let Ok(bmp) = rt.CreateBitmap(
                    size,
                    Some(entry.pixels.as_ptr() as *const std::ffi::c_void),
                    entry.width * 4,
                    &props,
                ) {
                    entry.bitmap = Some(bmp);
                }
            }
        }
        entry.bitmap.clone()
    }
}

fn cache_key(path: &Path, is_dir: bool, exists: bool) -> String {
    if is_dir || !exists {
        return format!("__path__:{}", path.to_string_lossy().to_lowercase());
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let low = ext.to_ascii_lowercase();
        if matches!(low.as_str(), "exe" | "lnk" | "ico" | "url" | "png" | "jpg" | "jpeg") {
            return format!("__path__:{}", path.to_string_lossy().to_lowercase());
        }
        return format!("__ext__:{low}");
    }
    "__ext__:".to_string()
}

fn extract_icon_pixels(path: &Path, is_dir: bool, exists: bool) -> Option<CachedIcon> {
    unsafe {
        let wide = to_wide_null(&path.to_string_lossy());
        let mut shfi = SHFILEINFOW::default();

        let base_flags = if exists {
            SHGFI_SYSICONINDEX
        } else {
            SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES
        };
        let attrs = if is_dir {
            windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };

        let mut hicon = HICON::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attrs,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            base_flags,
        );
        if res != 0 {
            if let Ok(img_list) = SHGetImageList::<IImageList>(SHIL_EXTRALARGE as i32) {
                if let Ok(ic) = img_list.GetIcon(shfi.iIcon, ILD_TRANSPARENT.0) {
                    hicon = ic;
                }
            }
        }

        if hicon.is_invalid() {
            let fallback_flags = if exists {
                SHGFI_ICON | SHGFI_LARGEICON
            } else {
                SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES
            };
            let ok = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                attrs,
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                fallback_flags,
            );
            if ok != 0 {
                hicon = shfi.hIcon;
            }
        }

        if hicon.is_invalid() {
            return None;
        }

        let decoded = hicon_to_premultiplied_bgra(hicon);
        let _ = DestroyIcon(hicon);
        decoded
    }
}

unsafe fn hicon_to_premultiplied_bgra(hicon: HICON) -> Option<CachedIcon> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let result = (|| {
        let hbm = if !info.hbmColor.is_invalid() {
            info.hbmColor
        } else {
            info.hbmMask
        };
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
        let h = if info.hbmColor.is_invalid() {
            (bm.bmHeight / 2).max(1) as u32
        } else {
            bm.bmHeight.max(1) as u32
        };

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

        let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
        if !has_alpha && !info.hbmMask.is_invalid() {
            let mut mask_pixels = vec![0u8; (w * h * 4) as usize];
            let mlines = GetDIBits(
                hdc,
                info.hbmMask,
                0,
                h,
                Some(mask_pixels.as_mut_ptr() as *mut std::ffi::c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if mlines > 0 {
                for (px, m) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                    px[3] = if m[0] == 0 { 255 } else { 0 };
                }
            }
        }

        let _ = DeleteDC(hdc);
        if lines == 0 {
            return None;
        }

        // Premultiply alpha for Direct2D
        for px in pixels.chunks_exact_mut(4) {
            let a = px[3] as u16;
            if a < 255 {
                px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
            }
        }

        Some(CachedIcon {
            width: w,
            height: h,
            pixels,
            bitmap: None,
        })
    })();

    if !info.hbmColor.is_invalid() {
        let _ = DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.is_invalid() {
        let _ = DeleteObject(info.hbmMask);
    }
    result
}
