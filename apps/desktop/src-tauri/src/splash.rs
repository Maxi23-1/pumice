//! The name of the launcher on the screen from the first moment, while Windows makes the web view.
//! That takes longer than everything else together, and nothing can be shown in it before.
//!
//! It is a picture with nothing around it, in a window of its own on a thread of its own, so it waits
//! for nobody and nobody waits for it.

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

const PICTURE: &[u8] = include_bytes!("../../src/assets/wordmark.webp");
/// In pixels of a screen at 100 %.
const WIDTH: u32 = 340;
/// Something went wrong if the window is still not there. Then the picture must not stay either.
const GIVE_UP_MS: u32/// The window was faster than the picture.
static LATE: AtomicBool = AtomicBool::new(false);
 = 12_000;

/// Id of the thread with the picture. Zero before and after.
static THREAD: AtomicU32 = AtomicU32::new(0);

pub fn show() {
    let made = std::thread::Builder::new().name("splash".into()).spawn(|| {
        if run().is_none() {
            tracing::debug!("no picture while starting");
        }
        THREAD.store(0, Ordering::SeqCst);
    });
    if let Err(e) = made {
        tracing::debug!("no picture while starting: {e}");
    }
}

/// The window is there.
pub fn hide() {
    LATE.store(true, Ordering::SeqCst);
    let id = THREAD.swap(0, Ordering::SeqCst);
    if id != 0 {
        // SAFETY: posts a message without pointers. If the thread is gone by now, it fails.
        unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
    }
}

fn run() -> Option<()> {
    let picture = image::load_from_memory_with_format(PICTURE, image::ImageFormat::WebP).ok()?;
    // SAFETY: plain calls into the system with values that live long enough. The structures are plain
    // data, valid when zeroed. Everything that is made here is given back below.
    unsafe {
        let mut mouse: POINT = std::mem::zeroed();
        GetCursorPos(&mut mouse);
        let monitor = MonitorFromPoint(mouse, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let (mut dpi, mut same) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        let small = picture.resize(WIDTH * dpi / 96, u32::MAX, image::imageops::FilterType::Triangle).into_rgba8();
        let (wide, high) = (small.width() as i32, small.height() as i32);
        let area = info.rcWork;
        let at = POINT { x: (area.left + area.right - wide) / 2, y: (area.top + area.bottom - high) / 2 };

        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut format: BITMAPINFO = std::mem::zeroed();
        format.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wide,
            // Negative: the first row is the one on top.
            biHeight: -high,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(memory, &format, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut shown = false;
        if !bitmap.is_null() && !bits.is_null() {
            let target = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (wide * high * 4) as usize);
            for (to, from) in target.chunks_exact_mut(4).zip(small.pixels()) {
                let [r, g, b, a] = from.0;
                let dim = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
                to.copy_from_slice(&[dim(b), dim(g), dim(r), a]);
            }
            let old = SelectObject(memory, bitmap);
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: w!("PumiceSplash"),
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            // Not in the taskbar, never active, and clicks go through it.
            let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST;
            let window = CreateWindowExW(
                style,
                class.lpszClassName,
                w!("Pumice"),
                WS_POPUP,
                at.x,
                at.y,
                wide,
                high,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if !window.is_null() {
                let size = SIZE { cx: wide, cy: high };
                let blend =
                    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                shown = UpdateLayeredWindow(window, screen, &at, &size, memory, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA) != 0;
                if shown {
                    ShowWindow(window, SW_SHOWNOACTIVATE);
                    crate::marks::add("splash");
                    SetTimer(window, 1, GIVE_UP_MS, None);
                    THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
                    let mut m: MSG = std::mem::zeroed();
                    while !LATE.load(Ordering::SeqCst) && GetMessageW(&mut m, null_mut(), 0, 0) > 0 && m.message != WM_TIMER {
                        DispatchMessageW(&m);
                    }
                }
                DestroyWindow(window);
            }
            SelectObject(memory, old);
            DeleteObject(bitmap);
        }
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        shown.then_some(())
    }
}
