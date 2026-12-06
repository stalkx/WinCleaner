//! Small platform integration helpers.

/// Match the native window frame to the in-app theme.
///
/// Slint does not currently expose the native HWND through a stable API, so
/// ClearWin looks up its own top-level window by the title it sets in Slint.
/// Failures are silent: the frame simply keeps the system theme.
pub fn apply_window_theme(dark: bool) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

        let title: Vec<u16> = "ClearWin\0".encode_utf16().collect();
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return;
        }

        let value: i32 = i32::from(dark);
        let size = std::mem::size_of::<i32>() as u32;
        let mut result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &value as *const i32 as *const _,
            size,
        );

        // Windows 10 builds before 20H1 used attribute 19.
        if result < 0 {
            result = DwmSetWindowAttribute(hwnd, 19, &value as *const i32 as *const _, size);
        }
        let _ = result;
    }

    #[cfg(not(windows))]
    let _ = dark;
}
