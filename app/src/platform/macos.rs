use gpui::{AnyWindowHandle, AsyncApp, DisplayId, Pixels, Size};
use objc2_app_kit::{NSView, NSWindowAnimationBehavior, NSWindowStyleMask};
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CAMetalLayer;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

unsafe extern "C" {
    safe fn CGDisplayMirrorsDisplay(display: u32) -> u32;
}

const SCREEN_SAVER_LEVEL: isize = 1000;

pub fn cover_display_outside_app_update(
    cx: &AsyncApp,
    window: AnyWindowHandle,
    size: Size<Pixels>,
) {
    let handle = cx.update(|cx| {
        window.update(cx, |_, window, _| {
            HasWindowHandle::window_handle(window).map(|h| h.as_raw())
        })
    });
    let Ok(Ok(RawWindowHandle::AppKit(handle))) = handle else {
        return;
    };
    // SAFETY: GPUI's handle points at its live NSView. The window was open a
    // line ago and only this (main) thread can close it.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let Some(window) = view.window() else { return };

    window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
    window.setLevel(SCREEN_SAVER_LEVEL);
    window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    window.setHidesOnDeactivate(false);
    let (width, height) = (size.width.to_f64(), size.height.to_f64());
    let old = window.frame();
    let top = old.origin.y + old.size.height;
    window.setFrame_display(
        NSRect::new(
            NSPoint::new(old.origin.x, top - height),
            NSSize::new(width, height),
        ),
        false,
    );
    window.makeFirstResponder(Some(view));

    if let Some(layer) = view.layer()
        && let Some(layer) = layer.downcast_ref::<CAMetalLayer>()
    {
        // SAFETY: an immutable CoreGraphics constant.
        let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        layer.setColorspace(srgb.as_deref());
    }
}

pub fn is_mirror(display: DisplayId) -> bool {
    CGDisplayMirrorsDisplay(u64::from(display) as u32) != 0
}
