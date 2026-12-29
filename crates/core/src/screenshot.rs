use crate::AppError;
use image::RgbaImage;
use serde::Deserialize;
use snapforge_capture::capture;
use snapforge_domain::{CaptureFormat, Rect};
use snapforge_encode::format;
use snapforge_storage::{clipboard, history::ScreenshotHistory};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ScreenshotRequest {
    pub display: usize,
    pub region: Option<Rect>,
    pub output_path: PathBuf,
    pub format: CaptureFormat,
    pub quality: u8,
    pub copy_to_clipboard: bool,
    pub add_to_history: bool,
}

impl Default for ScreenshotRequest {
    fn default() -> Self {
        Self {
            display: 0,
            region: None,
            output_path: PathBuf::new(),
            format: CaptureFormat::default(),
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScreenshotResult {
    pub saved_path: PathBuf,
}

fn save_unique(
    image: &RgbaImage,
    requested: &Path,
    fmt: CaptureFormat,
    quality: u8,
) -> Result<(PathBuf, Option<Vec<u8>>), AppError> {
    let bytes = format::encode_image(image, fmt, quality)?;
    let path = crate::claim_unique_path(requested)?;
    if let Err(e) = std::fs::write(&path, &bytes) {
        let _ = std::fs::remove_file(&path);
        return Err(format::FormatError::WriteFailed(e).into());
    }
    let png = (fmt == CaptureFormat::Png).then_some(bytes);
    Ok((path, png))
}

fn copy_after_save(image: &RgbaImage, png: Option<&[u8]>) -> Option<String> {
    let e = clipboard::copy_image_to_clipboard_with_png(image, png).err()?;
    tracing::warn!("[screenshot] saved, but clipboard copy failed: {}", e);
    Some(e.to_string())
}

pub(crate) fn index_best_effort(path: &Path) {
    if let Err(e) = ScreenshotHistory::add_entry(&path.to_string_lossy()) {
        tracing::warn!("[history] failed to index {}: {}", path.display(), e);
    }
}

pub fn take_screenshot(req: ScreenshotRequest) -> Result<ScreenshotResult, AppError> {
    if req.output_path.as_os_str().is_empty() {
        return Err(AppError::InvalidRequest("output_path is empty".into()));
    }

    let image = match req.region {
        Some(r) => {
            if r.width == 0 || r.height == 0 {
                return Err(AppError::InvalidRequest(
                    "region has zero width or height".into(),
                ));
            }
            capture::capture_region(req.display, r)?
        }
        None => capture::capture_fullscreen(req.display)?,
    };

    let (saved_path, png) = save_unique(&image, &req.output_path, req.format, req.quality)?;

    if req.copy_to_clipboard {
        copy_after_save(&image, png.as_deref());
    }
    if req.add_to_history {
        index_best_effort(&saved_path);
    }

    Ok(ScreenshotResult { saved_path })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SavePrerenderedRequest {
    #[serde(skip)]
    pub rgba: Vec<u8>,
    #[serde(skip)]
    pub width: u32,
    #[serde(skip)]
    pub height: u32,
    pub output_path: Option<PathBuf>,
    pub format: CaptureFormat,
    pub quality: u8,
    pub copy_to_clipboard: bool,
    pub add_to_history: bool,
}

impl Default for SavePrerenderedRequest {
    fn default() -> Self {
        Self {
            rgba: Vec::new(),
            width: 0,
            height: 0,
            output_path: None,
            format: CaptureFormat::default(),
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SavePrerenderedResult {
    pub saved_path: Option<PathBuf>,
    pub clipboard_error: Option<String>,
}

pub fn save_prerendered(req: SavePrerenderedRequest) -> Result<SavePrerenderedResult, AppError> {
    let expected = (req.width as usize)
        .checked_mul(req.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| AppError::InvalidRequest("width*height*4 overflows".into()))?;
    if req.width == 0 || req.height == 0 {
        return Err(AppError::InvalidRequest("width or height is zero".into()));
    }
    if req.rgba.len() != expected {
        return Err(AppError::InvalidRequest(format!(
            "rgba length {} does not match width*height*4 ({})",
            req.rgba.len(),
            expected
        )));
    }
    let image = RgbaImage::from_raw(req.width, req.height, req.rgba)
        .ok_or_else(|| AppError::InvalidRequest("RgbaImage::from_raw failed".into()))?;

    let mut clipboard_error = None;
    let saved_path = if let Some(path) = req.output_path {
        if path.as_os_str().is_empty() {
            return Err(AppError::InvalidRequest("output_path is empty".into()));
        }
        let (saved, png) = save_unique(&image, &path, req.format, req.quality)?;
        if req.copy_to_clipboard {
            clipboard_error = copy_after_save(&image, png.as_deref());
        }
        if req.add_to_history {
            index_best_effort(&saved);
        }
        Some(saved)
    } else {
        if req.copy_to_clipboard {
            clipboard::copy_image_to_clipboard(&image)?;
        }
        None
    };

    Ok(SavePrerenderedResult {
        saved_path,
        clipboard_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_lowercase_and_pascalcase_format_to_same_value() {
        let lower: ScreenshotRequest =
            serde_json::from_str(r#"{"output_path":"/tmp/x.png","format":"jpg"}"#).unwrap();
        let pascal: ScreenshotRequest =
            serde_json::from_str(r#"{"output_path":"/tmp/x.png","format":"Jpg"}"#).unwrap();
        assert_eq!(lower.format, CaptureFormat::Jpg);
        assert_eq!(pascal.format, CaptureFormat::Jpg);
    }

    #[test]
    fn deserialize_defaults_missing_fields() {
        let req: ScreenshotRequest = serde_json::from_str(r#"{"display":2}"#).unwrap();
        assert_eq!(req.display, 2);
        assert_eq!(req.quality, 90);
        assert_eq!(req.format, CaptureFormat::Png);
        assert!(req.region.is_none());
        assert!(!req.copy_to_clipboard);
    }

    #[test]
    fn deserialize_rejects_unknown_format() {
        let r: Result<ScreenshotRequest, _> =
            serde_json::from_str(r#"{"output_path":"/tmp/x.png","format":"tiff"}"#);
        assert!(r.is_err());
    }

    #[test]
    fn rejects_empty_output_path() {
        let req = ScreenshotRequest {
            display: 0,
            region: None,
            output_path: PathBuf::new(),
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let err = take_screenshot(req).unwrap_err();
        assert!(matches!(err, AppError::InvalidRequest(_)));
    }

    #[test]
    fn rejects_zero_size_region() {
        let req = ScreenshotRequest {
            display: 0,
            region: Some(Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            }),
            output_path: PathBuf::from("/tmp/snapforge-zero.png"),
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let err = take_screenshot(req).unwrap_err();
        assert!(matches!(err, AppError::InvalidRequest(_)));
    }

    #[ignore = "needs a real display + Screen Recording permission; manual smoke test only"]
    #[test]
    fn happy_path_fullscreen_writes_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("shot.png");
        let req = ScreenshotRequest {
            display: 0,
            region: None,
            output_path: out.clone(),
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let res = take_screenshot(req).expect("capture should succeed on a real display");
        assert_eq!(res.saved_path, out);
        assert!(out.exists());
    }

    fn solid_rgba(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            v.extend_from_slice(&[255, 0, 0, 255]);
        }
        v
    }

    #[test]
    fn save_prerendered_rejects_length_mismatch() {
        let req = SavePrerenderedRequest {
            rgba: vec![0u8; 10],
            width: 4,
            height: 4,
            output_path: None,
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let err = save_prerendered(req).unwrap_err();
        assert!(matches!(err, AppError::InvalidRequest(_)));
    }

    #[test]
    fn save_prerendered_rejects_zero_dim() {
        let req = SavePrerenderedRequest {
            rgba: Vec::new(),
            width: 0,
            height: 0,
            output_path: None,
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let err = save_prerendered(req).unwrap_err();
        assert!(matches!(err, AppError::InvalidRequest(_)));
    }

    #[test]
    fn save_prerendered_writes_file_when_path_given() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("pre.png");
        let req = SavePrerenderedRequest {
            rgba: solid_rgba(8, 8),
            width: 8,
            height: 8,
            output_path: Some(out.clone()),
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let res = save_prerendered(req).expect("save");
        assert_eq!(res.saved_path.as_deref(), Some(out.as_path()));
        assert!(out.exists());
    }

    #[test]
    fn save_prerendered_never_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("same.png");
        let mk = || SavePrerenderedRequest {
            rgba: solid_rgba(2, 2),
            width: 2,
            height: 2,
            output_path: Some(out.clone()),
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let first = save_prerendered(mk()).unwrap().saved_path.unwrap();
        let second = save_prerendered(mk()).unwrap().saved_path.unwrap();
        assert_eq!(first, out);
        assert_eq!(second, dir.path().join("same-1.png"));
        assert!(std::fs::metadata(&first).unwrap().len() > 0);
        assert!(std::fs::metadata(&second).unwrap().len() > 0);
    }

    #[test]
    fn save_prerendered_clipboard_only_writes_nothing() {
        let req = SavePrerenderedRequest {
            rgba: solid_rgba(2, 2),
            width: 2,
            height: 2,
            output_path: None,
            format: CaptureFormat::Png,
            quality: 90,
            copy_to_clipboard: false,
            add_to_history: false,
        };
        let res = save_prerendered(req).expect("noop");
        assert!(res.saved_path.is_none());
    }
}
