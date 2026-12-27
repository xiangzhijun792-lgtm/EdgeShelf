use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::UI::Shell::{
    ExtractIconExW, IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName, ShellLink,
    SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

pub struct IconRgba {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels suitable for Direct2D DXGI_FORMAT_B8G8R8A8_UNORM.
    pub pixels: Vec<u8>,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn hbitmap_to_rgba(hbitmap: HBITMAP) -> Option<IconRgba> {
    let mut bmp = BITMAP::default();
    let got = GetObjectW(
        hbitmap,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut _ as *mut _),
    );
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        return None;
    }

    let w = bmp.bmWidth;
    let h = bmp.bmHeight;
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h; // top-down
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB.0;

    let mut buf = vec![0u8; (w * h * 4) as usize];
    let hdc = GetDC(None);
    let lines = GetDIBits(
        hdc,
        hbitmap,
        0,
        h as u32,
        Some(buf.as_mut_ptr() as *mut _),
        &mut bi,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, hdc);

    if lines == 0 {
        return None;
    }

    // Convert straight alpha to premultiplied alpha for Direct2D/DComp.
    let mut has_alpha = false;
    let mut already_premul = true;
    for chunk in buf.chunks_exact(4) {
        let a = chunk[3];
        if a != 0 {
            has_alpha = true;
        }
        if chunk[0] > a || chunk[1] > a || chunk[2] > a {
            already_premul = false;
        }
    }
    if !has_alpha {
        for chunk in buf.chunks_exact_mut(4) {
            chunk[3] = 255;
        }
    } else if !already_premul {
        for chunk in buf.chunks_exact_mut(4) {
            let a = chunk[3] as u32;
            chunk[0] = ((chunk[0] as u32 * a + 127) / 255) as u8;
            chunk[1] = ((chunk[1] as u32 * a + 127) / 255) as u8;
            chunk[2] = ((chunk[2] as u32 * a + 127) / 255) as u8;
        }
    }

    Some(IconRgba {
        width: w as u32,
        height: h as u32,
        pixels: buf,
    })
}

fn extract_via_shell_item(path: &str, size_px: i32) -> Option<IconRgba> {
    unsafe {
        let wide = to_wide(path);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbitmap = factory
            .GetImage(
                SIZE {
                    cx: size_px,
                    cy: size_px,
                },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        let res = hbitmap_to_rgba(hbitmap);
        let _ = DeleteObject(hbitmap);
        res
    }
}

/// Directly extracts the first embedded icon from an `.exe` / `.dll` / `.ico` PE file,
/// completely bypassing Windows Shell's sometimes stale/broken white-page icon cache.
fn extract_via_extract_icon_ex(file_path: &str, icon_index: i32) -> Option<IconRgba> {
    unsafe {
        let wide = to_wide(file_path);
        let mut hlarge = HICON::default();
        let count = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            Some(&mut hlarge),
            None,
            1,
        );
        if count == 0 || hlarge.is_invalid() {
            return None;
        }

        let mut info = ICONINFO::default();
        let ok = GetIconInfo(hlarge, &mut info).is_ok();
        let res = if ok && !info.hbmColor.is_invalid() {
            hbitmap_to_rgba(info.hbmColor)
        } else {
            None
        };
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask);
        }
        let _ = DestroyIcon(hlarge);
        res
    }
}

/// Detects the flat white-page / near-monochrome generic Windows fallback icon.
fn looks_like_blank_fallback(icon: &IconRgba) -> bool {
    let mut opaque = 0u32;
    let mut bright_gray = 0u32;
    let mut colorful = 0u32;
    for px in icon.pixels.chunks_exact(4) {
        let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
        if a < 180 {
            continue;
        }
        opaque += 1;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c - min_c > 22 {
            colorful += 1;
        } else if r > 220 && g > 220 && b > 220 {
            bright_gray += 1;
        }
    }
    if opaque == 0 {
        return true;
    }
    colorful == 0 && (bright_gray * 100 / opaque) > 78
}

/// Parses `.url` shortcut files to find `IconFile=...`.
fn parse_url_icon_file(url_path: &str) -> Option<String> {
    let text = fs::read_to_string(url_path).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("IconFile=") {
            let p = rest.trim().trim_matches('"');
            if !p.is_empty() && Path::new(p).exists() {
                return Some(p.to_string());
            }
        }
    }
    None
}

/// Resolves `.lnk` IconLocation and TargetPath via IShellLinkW.
fn resolve_lnk_targets(lnk_path: &str) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return out;
        };
        let Ok(persist) = link.cast::<IPersistFile>() else {
            return out;
        };
        let wide = to_wide(lnk_path);
        if persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_err() {
            return out;
        }

        let mut icon_buf = [0u16; 520];
        let mut idx = 0i32;
        if link.GetIconLocation(&mut icon_buf, &mut idx).is_ok() {
            let end = icon_buf.iter().position(|&c| c == 0).unwrap_or(icon_buf.len());
            let icon_str = String::from_utf16_lossy(&icon_buf[..end]).trim().to_string();
            if !icon_str.is_empty() && Path::new(&icon_str).exists() {
                out.push((icon_str, idx.max(0)));
            }
        }

        let mut target_buf = [0u16; 520];
        if link.GetPath(&mut target_buf, std::ptr::null_mut(), 0).is_ok() {
            let end = target_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(target_buf.len());
            let target_str = String::from_utf16_lossy(&target_buf[..end]).trim().to_string();
            if !target_str.is_empty() && Path::new(&target_str).exists() {
                out.push((target_str, 0));
            }
        }
    }
    out
}

/// Multi-level icon extractor with direct PE resource fallback for broken Shell icon caches.
pub fn extract_icon_bgra(path: &str, custom_icon: Option<&str>, size_px: i32) -> Option<IconRgba> {
    // Level 1: explicit user custom icon override
    if let Some(custom) = custom_icon {
        let c = custom.trim();
        if !c.is_empty() && Path::new(c).exists() {
            if let Some(ico) = extract_via_shell_item(c, size_px) {
                return Some(ico);
            }
            if let Some(ico) = extract_via_extract_icon_ex(c, 0) {
                return Some(ico);
            }
        }
    }

    // Level 2: direct ShellItemImageFactory extraction
    let primary = extract_via_shell_item(path, size_px);
    if let Some(ref ico) = primary {
        if !looks_like_blank_fallback(ico) {
            return primary;
        }
    }

    // Level 3: bypass Shell cache using ExtractIconExW on resolved target / IconFile
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".url") {
        if let Some(icon_file) = parse_url_icon_file(path) {
            if let Some(ico) = extract_via_extract_icon_ex(&icon_file, 0) {
                return Some(ico);
            }
            if let Some(ico) = extract_via_shell_item(&icon_file, size_px) {
                if !looks_like_blank_fallback(&ico) {
                    return Some(ico);
                }
            }
        }
    } else if lower.ends_with(".lnk") {
        for (cand, idx) in resolve_lnk_targets(path) {
            if let Some(ico) = extract_via_extract_icon_ex(&cand, idx) {
                if !looks_like_blank_fallback(&ico) {
                    return Some(ico);
                }
            }
            if let Some(ico) = extract_via_shell_item(&cand, size_px) {
                if !looks_like_blank_fallback(&ico) {
                    return Some(ico);
                }
            }
        }
    } else if lower.ends_with(".exe") {
        if let Some(ico) = extract_via_extract_icon_ex(path, 0) {
            return Some(ico);
        }
    }

    primary
}
