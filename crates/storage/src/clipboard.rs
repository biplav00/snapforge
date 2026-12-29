use image::RgbaImage;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ClipboardError {
    #[error("failed to access clipboard: {0}")]
    AccessFailed(String),
    #[error("failed to set clipboard image: {0}")]
    SetFailed(String),
}

#[cfg(target_os = "windows")]
pub fn copy_file_to_clipboard(path: &std::path::Path) -> Result<(), ClipboardError> {
    arboard::Clipboard::new()
        .map_err(|e| ClipboardError::AccessFailed(e.to_string()))?
        .set()
        .file_list(&[path])
        .map_err(|e| ClipboardError::SetFailed(e.to_string()))
}

#[cfg(target_os = "macos")]
pub fn copy_file_to_clipboard(path: &std::path::Path) -> Result<(), ClipboardError> {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::{NSString, NSURL};

    objc2::rc::autoreleasepool(|_| {
        let class = AnyClass::get(c"NSPasteboard")
            .ok_or_else(|| ClipboardError::AccessFailed("NSPasteboard is missing".into()))?;
        let text = NSString::from_str(&path.to_string_lossy());
        let link = NSURL::fileURLWithPath(&text)
            .absoluteString()
            .ok_or_else(|| ClipboardError::SetFailed("the file has no link".into()))?;
        // SAFETY: NSPasteboard's documented selectors with matching argument
        // and return types; every object outlives its call.
        let copied: bool = unsafe {
            let board: Retained<AnyObject> = msg_send![class, generalPasteboard];
            let _: isize = msg_send![&board, clearContents];
            let link_type = NSString::from_str("public.file-url");
            let text_type = NSString::from_str("public.utf8-plain-text");
            let linked: bool = msg_send![&board, setString: &*link, forType: &*link_type];
            let _: bool = msg_send![&board, setString: &*text, forType: &*text_type];
            linked
        };
        if copied {
            Ok(())
        } else {
            Err(ClipboardError::SetFailed("the file was refused".into()))
        }
    })
}

#[cfg(target_os = "linux")]
pub fn copy_file_to_clipboard(_: &std::path::Path) -> Result<(), ClipboardError> {
    Err(ClipboardError::SetFailed(
        "copying files is not supported on Linux yet".into(),
    ))
}

pub fn copy_image_to_clipboard(image: &RgbaImage) -> Result<(), ClipboardError> {
    copy_image_to_clipboard_with_png(image, None)
}

pub fn copy_image_to_clipboard_with_png(
    image: &RgbaImage,
    png: Option<&[u8]>,
) -> Result<(), ClipboardError> {
    #[cfg(target_os = "windows")]
    {
        let _ = png;
        return copy_png_to_clipboard_win(image);
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Some(bytes) = png {
            #[cfg(target_os = "macos")]
            copy_png_to_pasteboard(bytes)?;
            #[cfg(target_os = "linux")]
            copy_png_via_tool(bytes)?;
            return Ok(());
        }
        let mut png_bytes: Vec<u8> = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        image::ImageEncoder::write_image(
            encoder,
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| ClipboardError::SetFailed(format!("PNG encode failed: {}", e)))?;

        #[cfg(target_os = "macos")]
        {
            copy_png_to_pasteboard(&png_bytes)?;
        }

        #[cfg(target_os = "linux")]
        {
            copy_png_via_tool(&png_bytes)?;
        }

        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn copy_png_to_pasteboard(png_bytes: &[u8]) -> Result<(), ClipboardError> {
    objc2::rc::autoreleasepool(|_| copy_png_to_pasteboard_inner(png_bytes))
}

#[cfg(target_os = "macos")]
fn copy_png_to_pasteboard_inner(png_bytes: &[u8]) -> Result<(), ClipboardError> {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::NSData;

    unsafe {
        let cls = AnyClass::get(c"NSPasteboard").ok_or_else(|| {
            ClipboardError::AccessFailed("NSPasteboard class not available".to_string())
        })?;

        let pasteboard: Retained<AnyObject> = msg_send![cls, generalPasteboard];
        let _: i64 = msg_send![&pasteboard, clearContents];

        let data = NSData::with_bytes(png_bytes);
        let png_type = objc2_foundation::NSString::from_str("public.png");
        let success: bool = msg_send![&pasteboard, setData: &*data, forType: &*png_type];

        if !success {
            return Err(ClipboardError::SetFailed(
                "NSPasteboard setData:forType: returned NO".to_string(),
            ));
        }
    }

    Ok(())
}

#[cfg(target_os = "windows")]
fn copy_png_to_clipboard_win(image: &RgbaImage) -> Result<(), ClipboardError> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| ClipboardError::AccessFailed(e.to_string()))?;

    let img_data = arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: std::borrow::Cow::Borrowed(image.as_raw()),
    };

    clipboard
        .set_image(img_data)
        .map_err(|e| ClipboardError::SetFailed(e.to_string()))
}

#[cfg(target_os = "linux")]
fn copy_png_via_tool(png_bytes: &[u8]) -> Result<(), ClipboardError> {
    let wl_err = match pipe_to_clipboard_tool("wl-copy", &["--type", "image/png"], png_bytes) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    pipe_to_clipboard_tool(
        "xclip",
        &["-selection", "clipboard", "-t", "image/png"],
        png_bytes,
    )
    .map_err(|xclip_err| ClipboardError::SetFailed(format!("{}; fallback: {}", wl_err, xclip_err)))
}

#[cfg(target_os = "linux")]
fn pipe_to_clipboard_tool(cmd: &str, args: &[&str], bytes: &[u8]) -> Result<(), ClipboardError> {
    use std::io::Write;

    let mut child = std::process::Command::new(cmd)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| ClipboardError::SetFailed(format!("failed to spawn {}: {}", cmd, e)))?;

    let write_result = match child.stdin.take() {
        Some(mut stdin) => stdin.write_all(bytes),
        None => Ok(()),
    };

    let status = child
        .wait()
        .map_err(|e| ClipboardError::SetFailed(format!("waiting for {} failed: {}", cmd, e)))?;

    write_result
        .map_err(|e| ClipboardError::SetFailed(format!("write to {} failed: {}", cmd, e)))?;
    if !status.success() {
        return Err(ClipboardError::SetFailed(format!(
            "{} exited with {}",
            cmd, status
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[ignore = "overwrites the developer's real system clipboard; run manually"]
    #[test]
    fn test_copy_small_image() {
        let img = RgbaImage::from_pixel(10, 10, image::Rgba([255, 0, 0, 255]));
        let _ = copy_image_to_clipboard(&img);
    }

    #[ignore = "overwrites the developer's real system clipboard; run manually"]
    #[test]
    fn test_copy_large_image() {
        let img = RgbaImage::from_pixel(1920, 1080, image::Rgba([0, 128, 255, 255]));
        let _ = copy_image_to_clipboard(&img);
    }

    #[ignore = "overwrites the developer's real system clipboard; run manually"]
    #[test]
    fn test_copy_transparent_image() {
        let img = RgbaImage::from_pixel(50, 50, image::Rgba([0, 0, 0, 0]));
        let _ = copy_image_to_clipboard(&img);
    }

    #[test]
    fn test_png_encoding() {
        let img = RgbaImage::from_pixel(100, 100, image::Rgba([255, 0, 0, 255]));
        let mut png_bytes: Vec<u8> = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        image::ImageEncoder::write_image(
            encoder,
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        assert_eq!(png_bytes.get(0..4), Some(&[0x89, b'P', b'N', b'G'][..]));
    }

    #[test]
    fn test_clipboard_error_display() {
        let err = ClipboardError::AccessFailed("test".to_string());
        assert!(format!("{}", err).contains("test"));

        let err = ClipboardError::SetFailed("fail".to_string());
        assert!(format!("{}", err).contains("fail"));
    }
}
