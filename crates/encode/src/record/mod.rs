pub mod ffmpeg;

use snapforge_domain::Rect;
use snapforge_storage::config::{RecordingFormat, RecordingQuality};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RecordError {
    #[error("ffmpeg not found — rebuild the app (packaging/macos/bundle-ffmpeg.sh runs automatically) or install ffmpeg on PATH")]
    FfmpegNotFound,
    #[error("ffmpeg failed to start: {0}")]
    FfmpegSpawnFailed(String),
    #[error("recording write failed: {0}")]
    WriteFailed(String),
    #[error("capture failed: {0}")]
    CaptureFailed(String),
    #[error("recording not active")]
    NotActive,
}

#[derive(Debug, Clone)]
pub struct RecordConfig {
    pub display: usize,
    pub region: Option<Rect>,
    pub output_path: PathBuf,
    pub format: RecordingFormat,
    pub fps: u32,
    pub quality: RecordingQuality,
    /// Optional path to the FFmpeg binary (e.g., bundled resource path).
    /// If None, will search common locations and system PATH.
    pub ffmpeg_path: Option<PathBuf>,
    /// When true, mouse-click ripples are composited into the recorded frames.
    /// Requires Input Monitoring permission for the CGEventTap; if that's denied
    /// the tap silently no-ops and no ripples are drawn.
    pub show_clicks: bool,
}

/// Find the FFmpeg binary. Checks:
/// 1. Provided path
/// 2. `ffmpeg` beside the current executable (bundled in the app)
/// 3. System PATH
pub fn find_ffmpeg(provided_path: Option<&PathBuf>) -> Result<PathBuf, RecordError> {
    if let Some(path) = provided_path {
        if path.exists() {
            return Ok(path.clone());
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        let bundled = exe.with_file_name(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
        if bundled.exists() {
            return Ok(bundled);
        }
    }

    // Check system PATH (cross-platform)
    let check_cmd = if cfg!(target_os = "windows") {
        "where"
    } else {
        "which"
    };
    if let Ok(output) = std::process::Command::new(check_cmd).arg("ffmpeg").output() {
        if output.status.success() {
            let path_str = String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if !path_str.is_empty() {
                return Ok(PathBuf::from(path_str));
            }
        }
    }

    Err(RecordError::FfmpegNotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_config_defaults() {
        let config = RecordConfig {
            display: 0,
            region: None,
            output_path: std::path::PathBuf::from("/tmp/test.mp4"),
            format: snapforge_storage::config::RecordingFormat::Mp4,
            fps: 30,
            quality: snapforge_storage::config::RecordingQuality::Medium,
            ffmpeg_path: None,
            show_clicks: false,
        };
        assert_eq!(config.fps, 30);
        assert!(config.region.is_none());
    }

    #[test]
    fn test_record_config_with_region() {
        let config = RecordConfig {
            display: 0,
            region: Some(Rect {
                x: 100,
                y: 100,
                width: 800,
                height: 600,
            }),
            output_path: std::path::PathBuf::from("/tmp/test.mp4"),
            format: snapforge_storage::config::RecordingFormat::Mp4,
            fps: 30,
            quality: snapforge_storage::config::RecordingQuality::High,
            ffmpeg_path: None,
            show_clicks: false,
        };
        assert!(config.region.is_some());
        let r = config.region.unwrap();
        assert_eq!(r.width, 800);
        assert_eq!(r.height, 600);
    }

    #[test]
    fn find_ffmpeg_prefers_an_existing_provided_path() {
        let dir = tempfile::tempdir().unwrap();
        let provided = dir.path().join("my-ffmpeg");
        std::fs::write(&provided, b"").unwrap();
        assert_eq!(find_ffmpeg(Some(&provided)).unwrap(), provided);
    }

    #[test]
    fn find_ffmpeg_never_returns_a_missing_path() {
        let missing = PathBuf::from("/nonexistent/ffmpeg");
        match find_ffmpeg(Some(&missing)) {
            Ok(found) => assert!(found.exists(), "{}", found.display()),
            Err(e) => assert!(matches!(e, RecordError::FfmpegNotFound)),
        }
    }

    #[test]
    fn test_record_error_display() {
        let err = RecordError::FfmpegNotFound;
        let msg = format!("{}", err);
        assert!(msg.contains("ffmpeg"));

        let err = RecordError::NotActive;
        let msg = format!("{}", err);
        assert!(msg.contains("not active"));
    }
}
