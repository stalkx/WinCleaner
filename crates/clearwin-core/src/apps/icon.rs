//! Small, dependency-free Windows icon extraction for the application list.
//!
//! Icons are read from the executable or icon file Windows records for an
//! application. Nothing is downloaded or guessed: when extraction fails the
//! interface shows a neutral placeholder instead.

/// Decoded RGBA icon pixels, top-down and tightly packed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaIcon {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes in RGBA order.
    pub pixels: Vec<u8>,
}

/// Load the first small icon from an executable, DLL, or `.ico` file.
pub fn load_icon(path: &std::path::Path) -> Option<RgbaIcon> {
    #[cfg(windows)]
    {
        windows::extract(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, HDC, ReleaseDC,
        SelectObject,
    };
    use windows_sys::Win32::UI::Shell::ExtractIconExW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    use super::RgbaIcon;

    pub fn extract(path: &std::path::Path) -> Option<RgbaIcon> {
        let wide = wide(&path.to_string_lossy());
        let mut large: HICON = null_mut();
        let mut small: HICON = null_mut();
        let count = unsafe { ExtractIconExW(wide.as_ptr(), 0, &mut large, &mut small, 1) };
        if count == 0 {
            if !large.is_null() {
                unsafe { DestroyIcon(large) };
            }
            if !small.is_null() {
                unsafe { DestroyIcon(small) };
            }
            return None;
        }
        // Prefer the large icon: it survives UI scaling better.
        let icon = if !large.is_null() { large } else { small };
        if icon.is_null() {
            return None;
        }
        if !large.is_null() && !small.is_null() {
            unsafe { DestroyIcon(small) };
        }
        let result = icon_to_rgba(icon);
        unsafe { DestroyIcon(icon) };
        result
    }

    fn icon_to_rgba(icon: HICON) -> Option<RgbaIcon> {
        let mut info = ICONINFO::default();
        if unsafe { GetIconInfo(icon, &mut info) } == 0 {
            return None;
        }
        let color = info.hbmColor;
        let mask = info.hbmMask;
        if color.is_null() {
            if !mask.is_null() {
                unsafe { DeleteObject(mask) };
            }
            return None;
        }

        let mut bitmap = BITMAP::default();
        let read = unsafe {
            GetObjectW(
                color,
                std::mem::size_of::<BITMAP>() as i32,
                &mut bitmap as *mut BITMAP as *mut c_void,
            )
        };
        if read == 0 || bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0 {
            unsafe {
                DeleteObject(color);
                if !mask.is_null() {
                    DeleteObject(mask);
                }
            }
            return None;
        }
        let width = bitmap.bmWidth as u32;
        let height = bitmap.bmHeight as u32;

        let screen: HDC = unsafe { GetDC(null_mut::<c_void>() as HWND) };
        if screen.is_null() {
            unsafe {
                DeleteObject(color);
                if !mask.is_null() {
                    DeleteObject(mask);
                }
            }
            return None;
        }
        let dc = unsafe { CreateCompatibleDC(screen) };
        let dib = if dc.is_null() {
            null_mut()
        } else {
            unsafe { CreateCompatibleBitmap(screen, width as i32, height as i32) }
        };

        let mut pixels = vec![
            0u8;
            (width as usize)
                .saturating_mul(height as usize)
                .saturating_mul(4)
        ];
        let mut result = None;
        if !dc.is_null() && !dib.is_null() {
            let previous = unsafe { SelectObject(dc, dib) };
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    // Negative height requests a top-down buffer.
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: Default::default(),
            };
            let lines = unsafe {
                GetDIBits(
                    dc,
                    color,
                    0,
                    height,
                    pixels.as_mut_ptr() as *mut c_void,
                    &mut header,
                    DIB_RGB_COLORS,
                )
            };
            if lines == height as i32 {
                // Windows gives BGRA. Convert to RGBA and repair icons without
                // an alpha channel by treating every pixel as opaque.
                let mut any_alpha = false;
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                    if pixel[3] != 0 {
                        any_alpha = true;
                    }
                }
                if !any_alpha {
                    for pixel in pixels.as_chunks_mut::<4>().0 {
                        pixel[3] = 255;
                    }
                }
                result = Some(RgbaIcon {
                    width,
                    height,
                    pixels,
                });
            }
            if !previous.is_null() {
                unsafe { SelectObject(dc, previous) };
            }
        }

        unsafe {
            if !dib.is_null() {
                DeleteObject(dib);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
            ReleaseDC(null_mut::<c_void>() as HWND, screen);
            DeleteObject(color);
            if !mask.is_null() {
                DeleteObject(mask);
            }
        }
        result
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
}
