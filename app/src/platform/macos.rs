use gpui::{AnyWindowHandle, AsyncApp, Bounds, DisplayId, Pixels, Size, Window};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSView, NSWindow, NSWindowAnimationBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_core_graphics::{CGColorSpace, CGDisplayBounds, CGMainDisplayID, kCGColorSpaceSRGB};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CAMetalLayer;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

unsafe extern "C" {
    safe fn CGDisplayMirrorsDisplay(display: u32) -> u32;
}

const SCREEN_SAVER_LEVEL: isize = 1000;

fn native_window(window: &Window) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    // SAFETY: GPUI's handle points at the live NSView of the window we were
    // given. The view is only borrowed, and the window is retained.
    unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()
}

pub fn hide_from_capture(window: &Window) {
    if let Some(window) = native_window(window) {
        window.setSharingType(NSWindowSharingType::None);
    }
}

pub fn float_outside_app_update(
    cx: &AsyncApp,
    window: AnyWindowHandle,
    bounds: Bounds<Pixels>,
    clicks_pass: bool,
) {
    let native = cx.update(|cx| window.update(cx, |_, window, _| native_window(window)));
    let Ok(Some(window)) = native else { return };
    window.setSharingType(NSWindowSharingType::None);
    window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
    window.setLevel(SCREEN_SAVER_LEVEL);
    window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    window.setHidesOnDeactivate(false);
    window.setIgnoresMouseEvents(clicks_pass);
    window.setHasShadow(!clicks_pass);
    let main_height = CGDisplayBounds(CGMainDisplayID()).size.height;
    window.setFrame_display(
        NSRect::new(
            NSPoint::new(
                bounds.left().to_f64(),
                main_height - bounds.bottom().to_f64(),
            ),
            NSSize::new(bounds.size.width.to_f64(), bounds.size.height.to_f64()),
        ),
        false,
    );
    window.orderFrontRegardless();
}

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
