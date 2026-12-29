use snapforge_core::screenshot::{take_screenshot, ScreenshotRequest};
use snapforge_core::{CaptureFormat, Rect};
use std::path::PathBuf;

fn require_display() -> bool {
    std::env::var("SNAPFORGE_REQUIRE_DISPLAY")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn assert_or_skip<T>(name: &str, result: Result<T, impl std::fmt::Debug>) -> Option<T> {
    match result {
        Ok(v) => Some(v),
        Err(e) => {
            assert!(
                !require_display(),
                "{}: capture failed but SNAPFORGE_REQUIRE_DISPLAY=1: {:?}",
                name,
                e
            );
            eprintln!(
                "[integration] skipping {}: capture unavailable on this runner: {:?}",
                name, e
            );
            None
        }
    }
}

fn request(
    region: Option<Rect>,
    path: PathBuf,
    format: CaptureFormat,
    quality: u8,
) -> ScreenshotRequest {
    ScreenshotRequest {
        display: 0,
        region,
        output_path: path,
        format,
        quality,
        copy_to_clipboard: false,
        add_to_history: false,
    }
}

#[test]
fn test_fullscreen_screenshot_png() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("fullscreen.png");

    let result = take_screenshot(request(None, path, CaptureFormat::Png, 90));

    let Some(res) = assert_or_skip("test_fullscreen_screenshot_png", result) else {
        return;
    };
    assert!(res.saved_path.exists());
    let metadata = std::fs::metadata(&res.saved_path).unwrap();
    assert!(metadata.len() > 100, "PNG should be more than 100 bytes");

    let img = image::open(&res.saved_path).unwrap();
    assert!(img.width() > 0);
    assert!(img.height() > 0);
}

#[test]
fn test_region_screenshot_jpg() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("region.jpg");
    let region = Rect {
        x: 0,
        y: 0,
        width: 200,
        height: 150,
    };

    let result = take_screenshot(request(Some(region), path, CaptureFormat::Jpg, 85));

    let Some(res) = assert_or_skip("test_region_screenshot_jpg", result) else {
        return;
    };
    assert!(res.saved_path.exists());
    let img = image::open(&res.saved_path).unwrap();
    assert_eq!(img.width(), 200);
    assert_eq!(img.height(), 150);
}
