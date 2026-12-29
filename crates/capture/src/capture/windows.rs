use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use snapforge_domain::Rect;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetObjectW,
    SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetIconInfo, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, HICON, ICONINFO,
};
use xcap::{
    CaptureRegion, FrameBufferPool, FrameReceiver, Monitor, VideoRecorder, VideoRecorderOptions,
    XCapError, XCapResult,
};

use super::overlap::for_each_overlapping_pixel;
use super::xcap_impl::monitor;
use super::{clip_region_to_frame, CaptureError, RawFrame};

const RESTART_INTERVAL: Duration = Duration::from_millis(200);

pub fn display_bounds(display: usize) -> Result<Rect, CaptureError> {
    let monitor = monitor(display)?;
    let bounds = || {
        Ok::<_, XCapError>(Rect {
            x: monitor.x()?,
            y: monitor.y()?,
            width: monitor.width()?,
            height: monitor.height()?,
        })
    };
    bounds().map_err(|_| CaptureError::CaptureFailed)
}

enum Capture {
    Stream {
        _recorder: VideoRecorder,
        frames: FrameReceiver,
    },
    Interrupted,
    Screenshots,
}

pub struct RecordingSource {
    display: usize,
    monitor_name: String,
    region: Rect,
    pool: FrameBufferPool,
    capture: Capture,
}

impl RecordingSource {
    pub fn start(display: usize, region: Rect) -> Result<Self, CaptureError> {
        let monitor = monitor(display)?;
        let mut source = Self {
            display,
            monitor_name: monitor.name().map_err(|_| CaptureError::CaptureFailed)?,
            region,
            pool: FrameBufferPool::new(3),
            capture: Capture::Screenshots,
        };
        match source.open_stream(&monitor) {
            Ok(stream) => source.capture = stream,
            Err(e) => tracing::warn!(
                "[capture] desktop duplication unavailable ({e}); recording falls back to one screenshot per frame"
            ),
        }
        Ok(source)
    }

    pub fn name(&self) -> &'static str {
        match self.capture {
            Capture::Stream { .. } | Capture::Interrupted => "desktop duplication",
            Capture::Screenshots => "per-frame screenshots (fallback)",
        }
    }

    pub fn first_frame(
        &mut self,
        _timeout: Duration,
        f: impl FnOnce(&RawFrame),
    ) -> Result<bool, CaptureError> {
        self.screenshot(f)
    }

    pub fn next_frame(&mut self, f: impl FnOnce(&RawFrame)) -> Result<bool, CaptureError> {
        match &self.capture {
            Capture::Stream { frames, .. } => match frames.try_recv() {
                Ok(frame) => {
                    let frame = RawFrame {
                        bytes: frame.raw,
                        width: frame.width,
                        height: frame.height,
                    };
                    f(&frame);
                    self.pool.recycle(frame.bytes);
                    return Ok(true);
                }
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Disconnected) => {
                    tracing::warn!("[capture] desktop duplication was interrupted; restarting it");
                }
            },
            Capture::Interrupted => {}
            Capture::Screenshots => return self.screenshot(f),
        }
        self.restart_stream(f)
    }

    fn restart_stream(&mut self, f: impl FnOnce(&RawFrame)) -> Result<bool, CaptureError> {
        self.capture = Capture::Interrupted;
        let monitor = self.find_monitor()?;
        match self.open_stream(&monitor) {
            Ok(stream) => {
                self.capture = stream;
                tracing::info!("[capture] desktop duplication restarted");
                Ok(self.screenshot(f).unwrap_or(false))
            }
            Err(e) => {
                std::thread::sleep(RESTART_INTERVAL);
                if matches!(&e, XCapError::WindowsCoreError(e) if e.code() == E_ACCESSDENIED) {
                    return Ok(false);
                }
                tracing::warn!("[capture] could not restart desktop duplication: {e}");
                Err(CaptureError::CaptureFailed)
            }
        }
    }

    fn open_stream(&self, monitor: &Monitor) -> XCapResult<Capture> {
        let options = VideoRecorderOptions::default()
            .region(CaptureRegion {
                x: self.region.x.unsigned_abs(),
                y: self.region.y.unsigned_abs(),
                width: self.region.width,
                height: self.region.height,
            })
            .buffer_pool(self.pool.clone());
        let (recorder, frames) = monitor.video_recorder_with_native_fps(options)?;
        recorder.start()?;
        Ok(Capture::Stream {
            _recorder: recorder,
            frames,
        })
    }

    fn find_monitor(&self) -> Result<Monitor, CaptureError> {
        Monitor::all()
            .map_err(|_| CaptureError::CaptureFailed)?
            .into_iter()
            .find(|m| m.name().is_ok_and(|name| name == self.monitor_name))
            .ok_or(CaptureError::NoDisplay(self.display))
    }

    fn screenshot(&self, on_frame: impl FnOnce(&RawFrame)) -> Result<bool, CaptureError> {
        let monitor = self.find_monitor()?;
        let (Ok(width), Ok(height)) = (monitor.width(), monitor.height()) else {
            return Err(CaptureError::CaptureFailed);
        };
        let (x, y, w, h) =
            clip_region_to_frame(self.region, width, height).ok_or(CaptureError::CaptureFailed)?;
        let image = monitor
            .capture_region(x, y, w, h)
            .map_err(|_| CaptureError::CaptureFailed)?;
        on_frame(&RawFrame {
            width: image.width(),
            height: image.height(),
            bytes: image.into_raw(),
        });
        Ok(true)
    }
}

pub fn draw_cursor(frame: &mut [u8], width: u32, height: u32, origin: (i32, i32)) {
    let mut cursor = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cursor` is a valid CURSORINFO with its size set.
    if unsafe { GetCursorInfo(&raw mut cursor) }.is_err() || cursor.flags != CURSOR_SHOWING {
        return;
    }
    let icon = HICON(cursor.hCursor.0);
    let Some((size, hotspot)) = cursor_shape(icon) else {
        return;
    };
    let left = cursor.ptScreenPos.x - hotspot.0 - origin.0;
    let top = cursor.ptScreenPos.y - hotspot.1 - origin.1;
    draw_icon(frame, (width, height), icon, size, left, top);
}

fn cursor_shape(icon: HICON) -> Option<((u32, u32), (i32, i32))> {
    let mut info = ICONINFO::default();
    // SAFETY: `info` is a valid ICONINFO. A handle that has gone away makes the call fail.
    unsafe { GetIconInfo(icon, &raw mut info) }.ok()?;
    let mut mask = BITMAP::default();
    // SAFETY: `mask` has room for the BITMAP asked for. Both bitmaps belong to us after
    // GetIconInfo and are not used again; a null one only makes DeleteObject fail.
    let read = unsafe {
        let read = GetObjectW(
            info.hbmMask.into(),
            size_of::<BITMAP>().try_into().unwrap_or(0),
            Some((&raw mut mask).cast()),
        );
        let _ = DeleteObject(info.hbmMask.into());
        let _ = DeleteObject(info.hbmColor.into());
        read
    };
    let two_masks_in_one = info.hbmColor.is_invalid();
    let width = u32::try_from(mask.bmWidth).ok()?;
    let height = u32::try_from(mask.bmHeight).ok()? / if two_masks_in_one { 2 } else { 1 };
    let hotspot = (info.xHotspot.cast_signed(), info.yHotspot.cast_signed());
    (read != 0 && width > 0 && height > 0).then_some(((width, height), hotspot))
}

fn draw_icon(
    frame: &mut [u8],
    frame_size: (u32, u32),
    icon: HICON,
    size: (u32, u32),
    left: i32,
    top: i32,
) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.0.cast_signed(),
            biHeight: -size.1.cast_signed(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: `info` describes a 32-bit top-down bitmap, and `bits` receives its address.
    let Ok(bitmap) = (unsafe {
        CreateDIBSection(
            None,
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            None,
            0,
        )
    }) else {
        return;
    };
    // SAFETY: no arguments; a null result is checked below.
    let dc = unsafe { CreateCompatibleDC(None) };
    if !dc.is_invalid() {
        // SAFETY: the bitmap holds width * height 32-bit pixels at `bits` until DeleteObject
        // below. GDI only touches them in DrawIconEx, which GdiFlush completes before they are
        // read again.
        unsafe {
            let len = size.0 as usize * size.1 as usize * 4;
            let previous = SelectObject(dc, bitmap.into());
            let under = std::slice::from_raw_parts_mut(bits.cast::<u8>(), len);
            for_each_overlapping_pixel(frame_size, size, left, top, |at, from| {
                let [r, g, b] = [frame[at], frame[at + 1], frame[at + 2]];
                under[from..from + 4].copy_from_slice(&[b, g, r, 255]);
            });
            let drawn = DrawIconEx(dc, 0, 0, icon, 0, 0, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            if drawn.is_ok() {
                let done = std::slice::from_raw_parts(bits.cast::<u8>(), len);
                for_each_overlapping_pixel(frame_size, size, left, top, |at, from| {
                    let [b, g, r] = [done[from], done[from + 1], done[from + 2]];
                    frame[at..at + 4].copy_from_slice(&[r, g, b, 255]);
                });
            }
            SelectObject(dc, previous);
            let _ = DeleteDC(dc);
        }
    }
    // SAFETY: the bitmap is ours and is no longer selected into a device context.
    let _ = unsafe { DeleteObject(bitmap.into()) };
}
