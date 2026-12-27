//! The computer is turned off, or its user signs out: servers save their worlds first.

use pumice_core::Pumice;
use tauri::{AppHandle, Manager};

#[cfg(unix)]
pub fn watch(app: &AppHandle) {
    use tokio::signal::unix::{SignalKind, signal};
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(mut term) = signal(SignalKind::terminate()) else { return };
        term.recv().await;
        app.state::<Pumice>().stop_servers().await;
        std::process::exit(0);
    });
}

/// Windows tells windows, and the one of Pumice may be gone. So a window of its own waits for it,
/// never shown.
#[cfg(windows)]
pub fn watch(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let made = std::thread::Builder::new().name("session-end".into()).spawn(listen);
    if let Err(e) = made {
        tracing::warn!("nobody listens for the end of the session: {e}");
    }
}

#[cfg(windows)]
static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

#[cfg(windows)]
fn listen() {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::SetProcessShutdownParameters;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use windows_sys::w;
    // SAFETY: the class and the window belong to this thread, the strings are static, and `on_message`
    // has the signature that Windows calls. `WNDCLASSW` and `MSG` are plain data, valid when zeroed.
    unsafe {
        // Before Java, which Windows would otherwise end at the same moment. Programs start at 0x280.
        SetProcessShutdownParameters(0x300, 0);
        let instance = GetModuleHandleW(std::ptr::null());
        let class =
            WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: w!("PumiceSessionEnd"), ..std::mem::zeroed() };
        RegisterClassW(&class);
        // Not a message-only window: those do not hear it.
        let null = std::ptr::null_mut();
        let made = CreateWindowExW(0, class.lpszClassName, w!("Pumice"), WS_OVERLAPPED, 0, 0, 0, 0, null, null, instance, std::ptr::null());
        if made.is_null() {
            tracing::warn!("nobody listens for the end of the session");
            return;
        }
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null, 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn on_message(
    window: windows_sys::Win32::Foundation::HWND,
    message: u32,
    w: windows_sys::Win32::Foundation::WPARAM,
    l: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_ENDSESSION, WM_QUERYENDSESSION};
    match (message, APP.get()) {
        (WM_QUERYENDSESSION, Some(app)) => {
            if app.state::<Pumice>().hosts_something() {
                // SAFETY: called on the thread of the window, with a static string.
                unsafe { ShutdownBlockReasonCreate(window, windows_sys::w!("Saving your Minecraft server")) };
            }
            1
        }
        (WM_ENDSESSION, Some(app)) => {
            if w != 0 {
                // Windows waits while this runs, and shows the reason when it takes long.
                tauri::async_runtime::block_on(app.state::<Pumice>().stop_servers());
            }
            // SAFETY: called on the thread of the window.
            unsafe { ShutdownBlockReasonDestroy(window) };
            0
        }
        // SAFETY: the arguments are passed on unchanged.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}
