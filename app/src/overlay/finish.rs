use std::error::Error;
use std::io;
use std::path::Path;

use image::RgbaImage;
use jiff::civil::DateTime;
use snapforge_core::screenshot::{SavePrerenderedRequest, save_prerendered};
use snapforge_storage::clipboard::copy_image_to_clipboard;
use snapforge_storage::config::AppConfig;

use crate::notices::Notice;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Copy,
    Save,
    Record,
}

impl Goal {
    pub fn run(self, image: RgbaImage, config: &AppConfig) -> Result<Notice, String> {
        match self {
            Goal::Copy => match copy_image_to_clipboard(&image) {
                Ok(()) => Ok(Notice::Copied),
                Err(error) => {
                    tracing::error!("Could not copy: {error}");
                    Err("Another app may be using the clipboard.".into())
                }
            },
            Goal::Save | Goal::Record => {
                let request = request(image, config, jiff::ZonedDateTime::now().datetime());
                let saved = save_prerendered(request).map_err(|error| {
                    tracing::error!("Could not save: {error}");
                    reason(&error)
                })?;
                let file = saved.saved_path.as_deref().and_then(Path::file_name);
                let file = file.unwrap_or_default().display().to_string();
                tracing::info!("Saved {file}");
                Ok(match saved.clipboard_error {
                    Some(_) => Notice::SavedNotCopied,
                    None => Notice::Saved {
                        file,
                        copied: config.auto_copy_clipboard,
                    },
                })
            }
        }
    }
}

fn request(image: RgbaImage, config: &AppConfig, now: DateTime) -> SavePrerenderedRequest {
    let format = config.screenshot_format;
    let name = file_name(&config.filename_pattern, format.extension(), now);
    SavePrerenderedRequest {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
        output_path: Some(config.save_directory.join(name)),
        format,
        quality: config.jpg_quality,
        copy_to_clipboard: config.auto_copy_clipboard,
        add_to_history: true,
    }
}

pub fn file_name(pattern: &str, extension: &str, now: DateTime) -> String {
    let (date, time) = (now.strftime("%Y-%m-%d"), now.strftime("%H-%M-%S"));
    let name = pattern
        .replace("{date}", &date.to_string())
        .replace("{time}", &time.to_string())
        .replace("{datetime}", &format!("{date}_{time}"));
    let base = match name.rsplit_once('.') {
        Some((base, old))
            if !base.is_empty()
                && ["png", "jpg", "jpeg", "webp"].contains(&old.to_lowercase().as_str()) =>
        {
            base
        }
        _ => &name,
    };
    format!("{base}.{extension}")
}

pub fn reason(error: &(dyn Error + 'static)) -> String {
    let mut cause = Some(error);
    let mut kind = None;
    while let Some(error) = cause {
        kind = error.downcast_ref().map(io::Error::kind).or(kind);
        cause = error.source();
    }
    match kind {
        Some(io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => "The disk is full.",
        Some(io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem) => {
            "Snapforge can’t write to the save folder."
        }
        Some(io::ErrorKind::InvalidFilename) => "The file name in Preferences can’t be used.",
        Some(_) => "The save folder isn’t available.",
        None => "The picture couldn’t be turned into a file.",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use image::Rgba;
    use jiff::civil::date;
    use snapforge_core::CaptureFormat;

    use super::*;

    fn now() -> DateTime {
        date(2026, 1, 2).at(3, 4, 5, 0)
    }

    #[test]
    fn file_names_follow_the_pattern() {
        for (pattern, expected) in [
            ("s-{date}-{time}", "s-2026-01-02-03-04-05.jpg"),
            ("{datetime}", "2026-01-02_03-04-05.jpg"),
            ("v1.2 {date}", "v1.2 2026-01-02.jpg"),
            ("app v1.2", "app v1.2.jpg"),
            ("shot.PNG", "shot.jpg"),
            ("shot.jpeg", "shot.jpg"),
            ("shot.jpg", "shot.jpg"),
            (".png", ".png.jpg"),
        ] {
            assert_eq!(file_name(pattern, "jpg", now()), expected, "{pattern}");
        }
    }

    #[test]
    fn a_save_uses_the_settings_and_never_overwrites() {
        let folder = tempfile::tempdir().unwrap();
        let config = AppConfig {
            save_directory: folder.path().join("new"),
            screenshot_format: CaptureFormat::Jpg,
            jpg_quality: 42,
            filename_pattern: "shot".into(),
            auto_copy_clipboard: false,
            ..AppConfig::default()
        };
        let image = RgbaImage::from_pixel(8, 6, Rgba([9, 8, 7, 255]));
        for expected in ["shot.jpg", "shot-1.jpg"] {
            let mut request = request(image.clone(), &config, now());
            assert!(request.add_to_history);
            assert!(!request.copy_to_clipboard);
            assert_eq!(request.quality, 42);
            request.add_to_history = false;
            let path = save_prerendered(request).unwrap().saved_path.unwrap();
            assert_eq!(path, config.save_directory.join(expected));
            let bytes = std::fs::read(path).unwrap();
            assert_eq!(bytes[..2], [0xff, 0xd8], "not a JPG file");
        }
    }

    #[test]
    fn failures_are_explained_in_plain_words() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        std::fs::write(&file, "").unwrap();
        let config = AppConfig {
            save_directory: file.join("folder"),
            auto_copy_clipboard: false,
            ..AppConfig::default()
        };
        let failed = Goal::Save.run(RgbaImage::new(4, 4), &config);
        assert_eq!(failed.unwrap_err(), "The save folder isn’t available.");
        let full = io::Error::from(io::ErrorKind::StorageFull);
        assert_eq!(reason(&full), "The disk is full.");
    }
}
