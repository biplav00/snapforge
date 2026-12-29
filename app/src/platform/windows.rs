use gpui::{AnyWindowHandle, AsyncApp, Bounds, DisplayId, Pixels, Size, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, WDA_EXCLUDEFROMCAPTURE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

pub fn cover_display_outside_app_update(_: &AsyncApp, _: AnyWindowHandle, _: Size<Pixels>) {}

pub fn is_mirror(_: DisplayId) -> bool {
    false
}

fn native_window(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn hide_from_capture(window: &Window) {
    if let Some(window) = native_window(window) {
        hide(window);
    }
}

fn hide(window: HWND) {
    // SAFETY: the handle comes from a window GPUI still has open.
    if unsafe { SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) } == 0 {
        let error = std::io::Error::last_os_error();
        tracing::warn!("Could not keep a window out of the recording: {error}");
    }
}

pub fn float_outside_app_update(
    cx: &AsyncApp,
    window: AnyWindowHandle,
    _: Bounds<Pixels>,
    clicks_pass: bool,
) {
    let native = cx.update(|cx| window.update(cx, |_, window, _| native_window(window)));
    let Ok(Some(window)) = native else { return };
    hide(window);
    // SAFETY: the handle comes from a window GPUI still has open, on the
    // thread that owns it, and no pointers are passed.
    unsafe {
        if clicks_pass {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            let through = (WS_EX_TRANSPARENT | WS_EX_LAYERED).cast_signed() as isize;
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | through);
            SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, flags);
    }
}
