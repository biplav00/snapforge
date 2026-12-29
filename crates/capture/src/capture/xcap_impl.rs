use image::RgbaImage;
use snapforge_domain::Rect;

use super::CaptureError;

pub fn display_count() -> usize {
    xcap::Monitor::all().map_or(0, |monitors| monitors.len())
}

pub fn display_at_point(x: i32, y: i32) -> Option<usize> {
    let monitors = xcap::Monitor::all().ok()?;
    let (px, py) = (i64::from(x), i64::from(y));
    monitors.iter().position(|m| {
        let (Ok(mx), Ok(my), Ok(mw), Ok(mh)) = (m.x(), m.y(), m.width(), m.height()) else {
            return false;
        };
        let (mx, my) = (i64::from(mx), i64::from(my));
        px >= mx && px < mx + i64::from(mw) && py >= my && py < my + i64::from(mh)
    })
}

pub fn primary_display_scale_factor() -> f64 {
    xcap::Monitor::all()
        .ok()
        .and_then(|monitors| {
            let primary = monitors
                .into_iter()
                .find(|m| m.is_primary().unwrap_or(false))?;
            primary.scale_factor().ok()
        })
        .map_or(1.0, f64::from)
}

pub(super) fn monitor(display: usize) -> Result<xcap::Monitor, CaptureError> {
    xcap::Monitor::all()
        .map_err(|_| CaptureError::CaptureFailed)?
        .into_iter()
        .nth(display)
        .ok_or(CaptureError::NoDisplay(display))
}

pub fn capture_fullscreen(display: usize) -> Result<RgbaImage, CaptureError> {
    monitor(display)?
        .capture_image()
        .map_err(|_| CaptureError::CaptureFailed)
}

pub fn capture_region(display: usize, region: Rect) -> Result<RgbaImage, CaptureError> {
    let full = capture_fullscreen(display)?;
    super::crop_to_region(&full, region)
}
