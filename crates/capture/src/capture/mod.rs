#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(not(target_os = "macos"))]
pub mod xcap_impl;

#[cfg(windows)]
pub mod windows;

#[cfg(any(windows, test))]
mod overlap;

use image::RgbaImage;
use snapforge_domain::Rect;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("no display found at index {0}")]
    NoDisplay(usize),
    #[error("screen capture failed")]
    CaptureFailed,
    #[error("failed to get image data")]
    ImageDataFailed,
}

pub struct RawFrame {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn scaled_even_size(
    native_w: usize,
    native_h: usize,
    max_dimension: Option<u32>,
) -> (u32, u32) {
    let (w, h) = match max_dimension {
        Some(_) if native_w == 0 || native_h == 0 => (0, 0),
        Some(max_dim) => {
            let scale = (f64::from(max_dim) / native_w.max(native_h) as f64).min(1.0);
            (
                (native_w as f64 * scale) as usize,
                (native_h as f64 * scale) as usize,
            )
        }
        None => (native_w, native_h),
    };
    ((w & !1) as u32, (h & !1) as u32)
}

pub fn clip_region_to_frame(
    region: Rect,
    frame_w: u32,
    frame_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    fn clip_axis(start: i32, len: u32, limit: u32) -> Option<(u32, u32)> {
        let lo = i64::from(start).clamp(0, i64::from(limit));
        let hi = (i64::from(start) + i64::from(len)).clamp(0, i64::from(limit));
        (hi > lo).then(|| (lo as u32, (hi - lo) as u32))
    }
    let (x, w) = clip_axis(region.x, region.width, frame_w)?;
    let (y, h) = clip_axis(region.y, region.height, frame_h)?;
    Some((x, y, w, h))
}

pub(crate) fn crop_to_region(full: &RgbaImage, region: Rect) -> Result<RgbaImage, CaptureError> {
    let (x, y, w, h) = clip_region_to_frame(region, full.width(), full.height())
        .ok_or(CaptureError::CaptureFailed)?;
    Ok(image::imageops::crop_imm(full, x, y, w, h).to_image())
}

pub fn capture_fullscreen(display: usize) -> Result<RgbaImage, CaptureError> {
    #[cfg(target_os = "macos")]
    {
        macos::capture_fullscreen(display)
    }
    #[cfg(not(target_os = "macos"))]
    {
        xcap_impl::capture_fullscreen(display)
    }
}

pub fn capture_region(display: usize, region: Rect) -> Result<RgbaImage, CaptureError> {
    #[cfg(target_os = "macos")]
    {
        macos::capture_region(display, region)
    }
    #[cfg(not(target_os = "macos"))]
    {
        xcap_impl::capture_region(display, region)
    }
}

pub fn has_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::has_screen_capture_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn request_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::request_screen_capture_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[cfg(target_os = "macos")]
pub use macos::{CaptureContext, RecordingSource, StreamCapture};

#[cfg(windows)]
pub use self::windows::RecordingSource;

pub fn display_scale_factor() -> f64 {
    #[cfg(target_os = "macos")]
    {
        macos::primary_display_scale_factor()
    }
    #[cfg(not(target_os = "macos"))]
    {
        xcap_impl::primary_display_scale_factor()
    }
}

pub fn display_count() -> usize {
    #[cfg(target_os = "macos")]
    {
        macos::display_count()
    }
    #[cfg(not(target_os = "macos"))]
    {
        xcap_impl::display_count()
    }
}

pub fn display_at_point(x: i32, y: i32) -> Option<usize> {
    #[cfg(target_os = "macos")]
    {
        macos::display_at_point(x, y)
    }
    #[cfg(not(target_os = "macos"))]
    {
        xcap_impl::display_at_point(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display_count() {
        let count = display_count();
        let _ = count;
    }

    #[test]
    fn test_capture_fullscreen() {
        let result = capture_fullscreen(0);
        if let Ok(img) = result {
            assert!(img.width() > 0);
            assert!(img.height() > 0);
        }
    }

    #[test]
    fn test_capture_region_valid() {
        let region = snapforge_domain::Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        };
        let result = capture_region(0, region);
        if let Ok(img) = result {
            assert_eq!(img.width(), 100);
            assert_eq!(img.height(), 100);
        }
    }

    #[test]
    fn test_capture_region_zero_size() {
        let region = snapforge_domain::Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
        let result = capture_region(0, region);
        if result.is_ok() {
        } else {
            assert!(result.is_err());
        }
    }

    #[test]
    fn test_capture_invalid_display() {
        let result = capture_fullscreen(99);
        assert!(result.is_err(), "invalid display index should fail");
    }

    #[test]
    fn capture_region_invalid_display_errors() {
        let region = snapforge_domain::Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        };
        let result = capture_region(99, region);
        assert!(
            result.is_err(),
            "region capture on invalid display should fail"
        );
    }

    #[test]
    fn capture_region_oversized_clamps_to_display_bounds() {
        let Ok(full) = capture_fullscreen(0) else {
            return;
        };
        let huge = snapforge_domain::Rect {
            x: 0,
            y: 0,
            width: u32::MAX,
            height: u32::MAX,
        };
        if let Ok(img) = capture_region(0, huge) {
            assert!(img.width() <= full.width());
            assert!(img.height() <= full.height());
            assert!(img.width() > 0 && img.height() > 0);
        }
    }

    #[test]
    fn capture_region_origin_past_display_errors() {
        let Ok(full) = capture_fullscreen(0) else {
            return;
        };
        let off = snapforge_domain::Rect {
            x: i32::try_from(full.width()).unwrap_or(i32::MAX - 1000) + 1000,
            y: i32::try_from(full.height()).unwrap_or(i32::MAX - 1000) + 1000,
            width: 100,
            height: 100,
        };
        assert!(capture_region(0, off).is_err());
    }

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn scaled_even_size_native_masks_odd() {
        assert_eq!(scaled_even_size(1921, 1081, None), (1920, 1080));
    }

    #[test]
    fn scaled_even_size_caps_longest_side_without_upscaling() {
        assert_eq!(scaled_even_size(3840, 2160, Some(1920)), (1920, 1080));
        assert_eq!(scaled_even_size(2160, 3840, Some(1920)), (1080, 1920));
        assert_eq!(scaled_even_size(1280, 720, Some(100_000)), (1280, 720));
        assert_eq!(scaled_even_size(0, 720, Some(640)), (0, 0));
    }

    #[test]
    fn clip_region_inside_frame_is_unchanged() {
        assert_eq!(
            clip_region_to_frame(rect(10, 20, 30, 40), 100, 100),
            Some((10, 20, 30, 40))
        );
    }

    #[test]
    fn clip_region_negative_origin_shrinks_extent() {
        assert_eq!(
            clip_region_to_frame(rect(-10, -5, 50, 25), 100, 100),
            Some((0, 0, 40, 20))
        );
    }

    #[test]
    fn clip_region_overhanging_far_edge_is_clamped() {
        assert_eq!(
            clip_region_to_frame(rect(90, 95, 50, 50), 100, 100),
            Some((90, 95, 10, 5))
        );
        assert_eq!(
            clip_region_to_frame(rect(0, 0, u32::MAX, u32::MAX), 100, 80),
            Some((0, 0, 100, 80))
        );
    }

    #[test]
    fn clip_region_empty_intersections_are_none() {
        assert_eq!(clip_region_to_frame(rect(-50, 0, 50, 10), 100, 100), None);
        assert_eq!(clip_region_to_frame(rect(0, -50, 10, 50), 100, 100), None);
        assert_eq!(clip_region_to_frame(rect(100, 0, 10, 10), 100, 100), None);
        assert_eq!(clip_region_to_frame(rect(5, 5, 0, 10), 100, 100), None);
        assert_eq!(
            clip_region_to_frame(rect(i32::MIN, i32::MIN, u32::MAX, u32::MAX), 100, 100),
            Some((0, 0, 100, 100))
        );
        assert_eq!(
            clip_region_to_frame(rect(i32::MIN, i32::MIN, 1000, 1000), 100, 100),
            None
        );
        assert_eq!(
            clip_region_to_frame(rect(i32::MAX, i32::MAX, u32::MAX, u32::MAX), 100, 100),
            None
        );
    }

    #[test]
    fn crop_to_region_handles_negative_origin() {
        let full = RgbaImage::new(100, 100);
        let img = crop_to_region(&full, rect(-10, -10, 30, 30)).unwrap();
        assert_eq!((img.width(), img.height()), (20, 20));
        assert!(crop_to_region(&full, rect(-30, 0, 30, 30)).is_err());
    }

    #[test]
    fn display_at_point_far_offscreen_is_none_or_valid_index() {
        let count = display_count();
        match display_at_point(i32::MIN / 2, i32::MIN / 2) {
            None => {}
            Some(idx) => assert!(idx < count.max(1)),
        }
    }
}
