//! Finds the first real window of a process tree.

use std::collections::HashSet;

/// Is there a visible window at least `min_width` pixels wide?
#[cfg(windows)]
pub fn visible(pids: &HashSet<u32>, min_width: i32) -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible};
    use windows_sys::core::BOOL;

    struct Search<'a> {
        pids: &'a HashSet<u32>,
        min_width: i32,
        found: bool,
    }
    unsafe extern "system" fn each(w: HWND, p: LPARAM) -> BOOL {
        // SAFETY: `p` is the `Search` below, alive for the whole enumeration.
        let s = unsafe { &mut *(p as *mut Search) };
        let mut pid = 0;
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut cloaked = 0u32;
        // SAFETY: out-parameters point to locals of the right type.
        let ok = unsafe {
            GetWindowThreadProcessId(w, &mut pid);
            s.pids.contains(&pid)
                && IsWindowVisible(w) != 0
                && GetWindowRect(w, &mut r) != 0
                && (DwmGetWindowAttribute(w, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4) != 0 || cloaked == 0)
        };
        s.found |= ok && r.right - r.left >= s.min_width && r.bottom - r.top >= 200;
        (!s.found).into()
    }
    let mut s = Search { pids, min_width, found: false };
    // SAFETY: the callback matches the expected signature and does not unwind.
    unsafe { EnumWindows(Some(each), &raw mut s as LPARAM) };
    s.found
}

/// Other systems have no way to ask without extra permissions; there, only programs that report
/// their own start (`PUMICE_BENCH_COLD_START`) are timed.
#[cfg(not(windows))]
pub fn visible(_: &HashSet<u32>, _: i32) -> bool {
    false
}
