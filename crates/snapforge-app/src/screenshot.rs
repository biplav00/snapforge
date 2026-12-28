//! Screenshot use case — capture, save, optionally copy to clipboard,
//! optionally add to history.
//!
//! Ordering: the file is written first (the one step that must succeed);
//! clipboard copy and history indexing afterwards are best-effort — a failure
//! there is logged but never turns a successful save into an error.

use crate::AppError;
use image::RgbaImage;
use serde::Deserialize;
use snapforge_capture::capture;
use snapforge_domain::{CaptureFormat, Rect};
use snapforge_encode::format;
use snapforge_storage::{clipboard, history::ScreenshotHistory};
use std::path::{Path, PathBuf};

/// The canonical screenshot-request schema. The FFI deserializes its JSON
/// request straight into this — there is no second hand-written parser, so the
/// field names, defaults, and enum spellings live in exactly one place.
/// `#[serde(default)]` makes every field optional in the JSON (a missing
/// `output_path` deserializes to the empty path and is rejected by
/// [`take_screenshot`], matching the old behaviour).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ScreenshotRequest {
    pub display: usize,
    /// None = fullscreen capture, Some = capture this rect.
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
    /// The file actually written. May differ from the requested
    /// `output_path` (a `-N` suffix is added if that name already exists).
    pub saved_path: PathBuf,
}

/// Encode `image` once, then write it to a freshly-claimed unique path
/// derived from `requested`. Returns the real path and, for PNG output, the
/// encoded bytes so the clipboard copy can reuse them instead of re-encoding.
fn save_unique(
    image: &RgbaImage,
    requested: &Path,
    fmt: CaptureFormat,
    quality: u8,
) -> Result<(PathBuf, Option<Vec<u8>>), AppError> {
    // Encode before claiming the name so an encode failure leaves no file.
    let bytes = format::encode_image(image, fmt, quality)?;
    let path = crate::claim_unique_path(requested)?;
    if let Err(e) = std::fs::write(&path, &bytes) {
        let _ = std::fs::remove_file(&path);
        return Err(format::FormatError::WriteFailed(e).into());
    }
    let png = (fmt == CaptureFormat::Png).then_some(bytes);
    Ok((path, png))
}

/// Clipboard copy after a successful save: a failure must not fail the save,
/// so it is logged and handed back as a message.
fn copy_after_save(image: &RgbaImage, png: Option<&[u8]>) -> Option<String> {
    let e = clipboard::copy_image_to_clipboard_with_png(image, png).err()?;
    tracing::warn!("[screenshot] saved, but clipboard copy failed: {}", e);
    Some(e.to_string())
}

/// History indexing is best-effort: the file is already on disk and the
/// caller cares about `saved_path`; a broken index must not fail the save.
pub(crate) fn index_best_effort(path: &Path) {
    if let Err(e) = ScreenshotHistory::add_entry(&path.to_string_lossy()) {
        tracing::warn!("[history] failed to index {}: {}", path.display(), e);
    }
}

/// Take a screenshot end-to-end: capture → (optional) clipboard → save →
/// (optional) history index. Returns the path that was written.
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

/// Request for [`save_prerendered`] — caller already has fully-composited RGBA
/// pixel bytes (e.g. Qt has rendered annotations on top of a captured
/// backdrop) and wants to save / copy / index that result. We do **not**
/// re-capture; the bytes are taken at face value.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SavePrerenderedRequest {
    /// RGBA8 byte buffer, length must equal `width * height * 4`. Supplied by
    /// the caller out-of-band (the FFI raw pointer), never from JSON — hence
    /// `#[serde(skip)]`.
    #[serde(skip)]
    pub rgba: Vec<u8>,
    #[serde(skip)]
    pub width: u32,
    #[serde(skip)]
    pub height: u32,
    /// `None` means clipboard-only — nothing is written to disk and
    /// `add_to_history` is ignored.
    pub output_path: Option<PathBuf>,
    /// Encoding format used when `output_path` is `Some`. Ignored otherwise.
    pub format: CaptureFormat,
    pub quality: u8,
    pub copy_to_clipboard: bool,
    /// Only honoured when a file was actually written.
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
    /// The file that was written, or `None` for a clipboard-only request.
    pub saved_path: Option<PathBuf>,
    /// Why the clipboard copy failed although the file was saved.
    pub clipboard_error: Option<String>,
}

/// Save / copy / index a caller-supplied RGBA bitmap. When a path is given,
/// the returned `saved_path` is the file actually written (a `-N` suffix is
/// appended if `output_path` already exists).
///
/// This is the use-case for callers that have already composited their final
/// image (Qt annotation flow) — re-capturing inside Rust would drop the
/// annotations, so we accept the bytes as-is. If `output_path` is `None` the
/// function is clipboard-only and no file is touched.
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
        // Clipboard-only: the copy IS the operation, so its failure is fatal.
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
        // The drift fix: the request path historically sent "jpg" while the
        // config path sends "Jpg". One serde schema must accept both and land
        // on the same variant.
        let lower: ScreenshotRequest =
            serde_json::from_str(r#"{"output_path":"/tmp/x.png","format":"jpg"}"#).unwrap();
        let pascal: ScreenshotRequest =
            serde_json::from_str(r#"{"output_path":"/tmp/x.png","format":"Jpg"}"#).unwrap();
        assert_eq!(lower.format, CaptureFormat::Jpg);
        assert_eq!(pascal.format, CaptureFormat::Jpg);
    }

    #[test]
    fn deserialize_defaults_missing_fields() {
        // A bare request fills the documented defaults (quality 90, png, etc.).
        let req: ScreenshotRequest = serde_json::from_str(r#"{"display":2}"#).unwrap();
        assert_eq!(req.display, 2);
        assert_eq!(req.quality, 90);
        assert_eq!(req.format, CaptureFormat::Png);
        assert!(req.region.is_none());
        assert!(!req.copy_to_clipboard);
    }

    #[test]
    fn deserialize_rejects_unknown_format() {
        // An unrecognised spelling is now a hard error surfaced to the caller,
        // not a silent fallback to Png.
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
        // Two saves with the same (timestamped) name in the same second must
        // both survive; the second reports the suffixed path it really used.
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
        // copy_to_clipboard is false so this never touches NSPasteboard; we
        // just verify the None path returns None and writes no file.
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
