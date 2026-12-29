use super::{RecordConfig, RecordError};
use snapforge_capture::capture;
use snapforge_capture::clicks::{ClickEvent, ClickTracker};
use snapforge_domain::Rect;
use snapforge_storage::config::{RecordingFormat, RecordingQuality};
use std::io::{BufWriter, Read as _, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const STATE_RUNNING: u8 = 0;
const STATE_PAUSED: u8 = 1;
const STATE_STOPPED: u8 = 2;

const FFMPEG_EXIT_DEADLINE: Duration = Duration::from_secs(20);
const FFMPEG_WRITE_ERROR_EXIT_DEADLINE: Duration = Duration::from_secs(5);
const STOP_DEADLINE: Duration = Duration::from_secs(25);
const STOP_KILL_GRACE: Duration = Duration::from_secs(5);
const CAPTURE_FAILURE_LIMIT: Duration = Duration::from_secs(3);
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_OUTPUT_DIMENSION: u32 = 1920;
const PIXEL_FORMAT: &str = if cfg!(target_os = "macos") {
    "bgra"
} else {
    "rgba"
};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct RecordingHandle {
    stop_flag: Arc<AtomicBool>,
    state: Arc<AtomicU8>,
    thread: Option<JoinHandle<Result<(), RecordError>>>,
    child: Option<Arc<Mutex<Child>>>,
}

impl RecordingHandle {
    pub fn stop(mut self) -> Result<(), RecordError> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<(), RecordError> {
        self.stop_flag.store(true, Ordering::SeqCst);
        self.state.store(STATE_STOPPED, Ordering::SeqCst);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };

        let started = Instant::now();
        let mut killed_at: Option<Instant> = None;
        while !thread.is_finished() {
            match killed_at {
                None if started.elapsed() >= STOP_DEADLINE => {
                    tracing::error!(
                        "[record] worker did not finish within {}s of stop; killing ffmpeg",
                        STOP_DEADLINE.as_secs()
                    );
                    if let Some(child) = &self.child {
                        let _ = lock(child).kill();
                    }
                    killed_at = Some(Instant::now());
                }
                Some(t) if t.elapsed() >= STOP_KILL_GRACE => {
                    tracing::error!("[record] worker still stuck after killing ffmpeg; detaching");
                    return Err(RecordError::WriteFailed(
                        "recording did not stop in time; ffmpeg was killed".into(),
                    ));
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        let result = thread
            .join()
            .map_err(|_| RecordError::WriteFailed("thread panicked".into()))?;
        if killed_at.is_some() {
            return Err(RecordError::WriteFailed(
                "ffmpeg stopped responding; the recording was force-stopped and may be truncated"
                    .into(),
            ));
        }
        result
    }

    pub fn is_running(&self) -> bool {
        self.state.load(Ordering::SeqCst) == STATE_RUNNING
    }

    pub fn is_alive(&self) -> bool {
        self.state.load(Ordering::SeqCst) != STATE_STOPPED
            && self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    pub fn pause(&self) -> bool {
        transition(&self.state, STATE_RUNNING, STATE_PAUSED)
    }

    pub fn resume(&self) -> bool {
        transition(&self.state, STATE_PAUSED, STATE_RUNNING)
    }

    #[cfg(test)]
    pub fn is_paused(&self) -> bool {
        self.state.load(Ordering::SeqCst) == STATE_PAUSED
    }
}

fn transition(state: &AtomicU8, from: u8, to: u8) -> bool {
    match state.compare_exchange(from, to, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => true,
        Err(current) => current == to,
    }
}

impl Drop for RecordingHandle {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

fn clamp_fps(fps: u32, format: &RecordingFormat) -> u32 {
    let max = match format {
        RecordingFormat::Gif => 50,
        RecordingFormat::Mp4 => 240,
    };
    fps.clamp(1, max)
}

pub fn start_recording(mut config: RecordConfig) -> Result<RecordingHandle, RecordError> {
    config.fps = clamp_fps(config.fps, &config.format);

    let ffmpeg_path = resolve_ffmpeg(config.ffmpeg_path.as_ref())?;

    start_worker(config, &ffmpeg_path)
}

fn resolve_ffmpeg(provided: Option<&PathBuf>) -> Result<PathBuf, RecordError> {
    type Cache = Option<(Option<PathBuf>, PathBuf)>;
    static CACHE: Mutex<Cache> = Mutex::new(None);

    if let Some((key, path)) = lock(&CACHE).as_ref() {
        if key.as_ref() == provided && path.exists() {
            return Ok(path.clone());
        }
    }
    let path = super::find_ffmpeg(provided)?;
    validate_ffmpeg(&path)?;
    *lock(&CACHE) = Some((provided.cloned(), path.clone()));
    Ok(path)
}

fn validate_ffmpeg(ffmpeg_path: &Path) -> Result<(), RecordError> {
    let output = super::background_command(ffmpeg_path)
        .arg("-version")
        .output()
        .map_err(|e| {
            RecordError::FfmpegSpawnFailed(format!(
                "ffmpeg at {} could not be executed: {}",
                ffmpeg_path.display(),
                e
            ))
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stdout.contains("ffmpeg version") || stderr.contains("ffmpeg version") {
        Ok(())
    } else {
        Err(RecordError::FfmpegSpawnFailed(format!(
            "binary at {} does not look like ffmpeg (no 'ffmpeg version' in output)",
            ffmpeg_path.display()
        )))
    }
}

fn kill_and_reap(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(target_os = "macos")]
const F_SETNOSIGPIPE: libc::c_int = 73;
#[cfg(all(target_os = "macos", test))]
const F_GETNOSIGPIPE: libc::c_int = 74;

#[cfg(target_os = "macos")]
fn disable_sigpipe(stdin: &ChildStdin) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: plain fcntl on a valid, owned fd; no memory is passed.
    let rc = unsafe { libc::fcntl(stdin.as_raw_fd(), F_SETNOSIGPIPE, 1) };
    if rc == -1 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
fn disable_sigpipe(_stdin: &ChildStdin) -> std::io::Result<()> {
    Ok(())
}

const STDERR_RETAIN_BYTES: usize = 4096;

fn spawn_stderr_drain(
    stderr: Option<std::process::ChildStderr>,
) -> (Arc<Mutex<String>>, Option<JoinHandle<()>>) {
    let buf = Arc::new(Mutex::new(String::new()));
    let Some(mut err) = stderr else {
        return (buf, None);
    };
    let buf_clone = Arc::clone(&buf);
    let thread = std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match err.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut guard = lock(&buf_clone);
                    guard.push_str(&String::from_utf8_lossy(&chunk[..n]));
                    if guard.len() > STDERR_RETAIN_BYTES * 2 {
                        let mut cut = guard.len() - STDERR_RETAIN_BYTES;
                        while !guard.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        guard.drain(..cut);
                    }
                }
            }
        }
    });
    (buf, Some(thread))
}

fn ffmpeg_exit_error(status: ExitStatus, stderr_buf: &Mutex<String>) -> RecordError {
    let buf = lock(stderr_buf).clone();
    if buf.is_empty() {
        RecordError::WriteFailed(format!("ffmpeg exited with code: {:?}", status.code()))
    } else {
        let mut cut = buf.len().saturating_sub(500);
        while !buf.is_char_boundary(cut) {
            cut -= 1;
        }
        RecordError::WriteFailed(format!(
            "ffmpeg exited with code {:?}: {}",
            status.code(),
            buf[cut..].trim()
        ))
    }
}

fn wait_with_deadline(child: &Mutex<Child>, deadline: Duration) -> Result<ExitStatus, RecordError> {
    let started = Instant::now();
    loop {
        {
            let mut c = lock(child);
            match c.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => {}
                Err(e) => return Err(RecordError::WriteFailed(e.to_string())),
            }
            if started.elapsed() >= deadline {
                let _ = c.kill();
                let _ = c.wait();
                return Err(RecordError::WriteFailed(format!(
                    "ffmpeg did not finish within {}s; it was killed and the recording may be truncated",
                    deadline.as_secs()
                )));
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

struct FfmpegProcess {
    child: Arc<Mutex<Child>>,
    stderr_buf: Arc<Mutex<String>>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl FfmpegProcess {
    fn launch(
        ffmpeg_path: &Path,
        config: &RecordConfig,
        width: u32,
        height: u32,
        buf_capacity: usize,
    ) -> Result<(Self, BufWriter<ChildStdin>), RecordError> {
        let mut child = spawn_ffmpeg(ffmpeg_path, config, width, height)?;
        let Some(stdin) = child.stdin.take() else {
            kill_and_reap(child);
            return Err(RecordError::FfmpegSpawnFailed("no stdin".into()));
        };
        if let Err(e) = disable_sigpipe(&stdin) {
            drop(stdin);
            kill_and_reap(child);
            return Err(RecordError::FfmpegSpawnFailed(format!(
                "could not configure ffmpeg stdin pipe: {e}"
            )));
        }
        let (stderr_buf, stderr_thread) = spawn_stderr_drain(child.stderr.take());
        Ok((
            Self {
                child: Arc::new(Mutex::new(child)),
                stderr_buf,
                stderr_thread,
            },
            BufWriter::with_capacity(buf_capacity, stdin),
        ))
    }

    fn join_stderr(&mut self) {
        if let Some(t) = self.stderr_thread.take() {
            let _ = t.join();
        }
    }

    fn finish(mut self) -> Result<(), RecordError> {
        let status = wait_with_deadline(&self.child, FFMPEG_EXIT_DEADLINE);
        self.join_stderr();
        let status = status?;
        if status.success() {
            Ok(())
        } else {
            Err(ffmpeg_exit_error(status, &self.stderr_buf))
        }
    }

    fn write_error(mut self, e: &std::io::Error) -> RecordError {
        let status = wait_with_deadline(&self.child, FFMPEG_WRITE_ERROR_EXIT_DEADLINE);
        self.join_stderr();
        match status {
            Ok(s) if !s.success() => ffmpeg_exit_error(s, &self.stderr_buf),
            _ if e.kind() == std::io::ErrorKind::BrokenPipe => RecordError::WriteFailed(
                "ffmpeg stopped accepting frames mid-recording (broken pipe)".into(),
            ),
            _ => RecordError::WriteFailed(format!("writing frames to ffmpeg failed: {e}")),
        }
    }
}

impl Drop for FfmpegProcess {
    fn drop(&mut self) {
        {
            let mut c = lock(&self.child);
            if !matches!(c.try_wait(), Ok(Some(_))) {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        self.join_stderr();
    }
}

enum LoopError {
    Write(std::io::Error),
    Capture(RecordError),
    Fatal(RecordError),
}

fn finalize(
    writer: BufWriter<ChildStdin>,
    process: FfmpegProcess,
    outcome: Result<(), LoopError>,
) -> Result<(), RecordError> {
    let capture_error = match outcome {
        Ok(()) => None,
        Err(LoopError::Capture(e)) => Some(e),
        Err(LoopError::Write(e)) => {
            drop(writer.into_parts());
            return Err(process.write_error(&e));
        }
        Err(LoopError::Fatal(e)) => {
            drop(writer.into_parts());
            drop(process);
            return Err(e);
        }
    };
    let encoded = match writer.into_inner() {
        Ok(stdin) => {
            drop(stdin);
            process.finish()
        }
        Err(e) => {
            let (err, w) = e.into_parts();
            drop(w.into_parts());
            Err(process.write_error(&err))
        }
    };
    match capture_error {
        Some(e) => Err(e),
        None => encoded,
    }
}

fn write_repeated<W: Write>(w: &mut W, frame: &[u8], count: u64) -> std::io::Result<()> {
    for _ in 0..count {
        w.write_all(frame)?;
    }
    Ok(())
}

fn frames_due(effective_elapsed: Duration, frame_interval: Duration, frame_count: u64) -> u64 {
    let elapsed_frames = (effective_elapsed.as_secs_f64() / frame_interval.as_secs_f64()) as u64;
    elapsed_frames.saturating_sub(frame_count - 1).max(1)
}

struct FrameClock {
    start: Instant,
    interval: Duration,
    frame_count: u64,
    paused_accum: Duration,
    paused_since: Option<Instant>,
}

impl FrameClock {
    fn new(interval: Duration) -> Self {
        Self {
            start: Instant::now(),
            interval,
            frame_count: 1,
            paused_accum: Duration::ZERO,
            paused_since: None,
        }
    }

    fn pause_tick(&mut self) {
        if self.paused_since.is_none() {
            self.paused_since = Some(Instant::now());
        }
    }

    fn resume(&mut self) -> bool {
        match self.paused_since.take() {
            Some(p0) => {
                self.paused_accum += p0.elapsed();
                true
            }
            None => false,
        }
    }

    fn wait_next(&mut self) -> u64 {
        let target = self.start + self.paused_accum + self.interval * (self.frame_count + 1) as u32;
        let now = Instant::now();
        if now < target {
            std::thread::sleep(target - now);
        }
        let effective = self
            .start
            .elapsed()
            .checked_sub(self.paused_accum)
            .unwrap_or_default();
        frames_due(effective, self.interval, self.frame_count + 1)
    }

    fn advance(&mut self, written: u64) {
        self.frame_count += written;
    }
}

#[derive(Default)]
struct CaptureFailures {
    first: Option<Instant>,
    count: u64,
}

impl CaptureFailures {
    fn record_failure(&mut self, now: Instant, err: &capture::CaptureError) -> Option<RecordError> {
        if matches!(err, capture::CaptureError::NoDisplay(_)) {
            tracing::error!("[record] recording display disconnected: {err}");
            return Some(RecordError::CaptureFailed(format!(
                "the recorded display was disconnected ({err})"
            )));
        }
        let first = *self.first.get_or_insert(now);
        self.count += 1;
        if self.count.is_power_of_two() {
            tracing::warn!(
                "[record] frame capture failed ({} in a row): {err}",
                self.count
            );
        }
        let streak = now.saturating_duration_since(first);
        (streak >= CAPTURE_FAILURE_LIMIT).then(|| {
            RecordError::CaptureFailed(format!(
                "screen capture failed {} times in a row over {:.1}s: {err}",
                self.count,
                streak.as_secs_f64()
            ))
        })
    }

    fn record_success(&mut self) {
        if self.count > 0 {
            tracing::info!(
                "[record] frame capture recovered after {} failures",
                self.count
            );
        }
        self.reset();
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

fn frame_byte_len(width: u32, height: u32) -> Result<usize, RecordError> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .filter(|&n| n > 0)
        .ok_or_else(|| {
            RecordError::CaptureFailed(format!("invalid recording size {width}x{height}"))
        })
}

#[derive(Debug, PartialEq)]
struct CapturePlan {
    width: u32,
    height: u32,
    region: Option<Rect>,
    click_origin: (f64, f64),
    click_scale: (f64, f64),
}

struct Display {
    pixels: (u32, u32),
    origin: (f64, f64),
    pixels_per_point: f64,
}

fn capture_error(e: capture::CaptureError) -> RecordError {
    RecordError::CaptureFailed(e.to_string())
}

#[cfg(target_os = "macos")]
fn display_info(display: usize) -> Result<Display, RecordError> {
    let (width, height) =
        capture::macos::display_pixel_size_for_index(display).map_err(capture_error)?;
    Ok(Display {
        pixels: (
            u32::try_from(width).unwrap_or(u32::MAX),
            u32::try_from(height).unwrap_or(u32::MAX),
        ),
        origin: capture::macos::display_origin_points(display).map_err(capture_error)?,
        pixels_per_point: capture::macos::display_scale_factor_for(display)
            .map_err(capture_error)?,
    })
}

#[cfg(windows)]
fn display_info(display: usize) -> Result<Display, RecordError> {
    let bounds = capture::windows::display_bounds(display).map_err(capture_error)?;
    Ok(Display {
        pixels: (bounds.width, bounds.height),
        origin: (f64::from(bounds.x), f64::from(bounds.y)),
        pixels_per_point: 1.0,
    })
}

#[allow(clippy::cast_possible_wrap)]
fn even_region(region: Rect, display: (u32, u32)) -> Result<Rect, RecordError> {
    let (x, y, width, height) = capture::clip_region_to_frame(region, display.0, display.1)
        .ok_or_else(|| {
            RecordError::CaptureFailed("recording region lies outside the display".into())
        })?;
    let region = Rect {
        x: (x & !1) as i32,
        y: (y & !1) as i32,
        width: width & !1,
        height: height & !1,
    };
    if region.width == 0 || region.height == 0 {
        return Err(RecordError::CaptureFailed(
            "recording region is too small".into(),
        ));
    }
    Ok(region)
}

fn plan_capture(
    region: Option<Rect>,
    display: &Display,
    max_dimension: Option<u32>,
) -> Result<CapturePlan, RecordError> {
    let region = region.map(|r| even_region(r, display.pixels)).transpose()?;
    let (left, top) = region.map_or((0, 0), |r| (r.x, r.y));
    let (area_w, area_h) = region.map_or(display.pixels, |r| (r.width, r.height));
    if area_w < 2 || area_h < 2 {
        return Err(RecordError::CaptureFailed("display has zero size".into()));
    }
    let (width, height) =
        capture::scaled_even_size(area_w as usize, area_h as usize, max_dimension);
    let (width, height) = (width.max(2), height.max(2));
    let per_point = display.pixels_per_point;
    Ok(CapturePlan {
        width,
        height,
        region,
        click_origin: (
            display.origin.0 + f64::from(left) / per_point,
            display.origin.1 + f64::from(top) / per_point,
        ),
        click_scale: (
            per_point * f64::from(width) / f64::from(area_w),
            per_point * f64::from(height) / f64::from(area_h),
        ),
    })
}

fn start_worker(config: RecordConfig, ffmpeg_path: &Path) -> Result<RecordingHandle, RecordError> {
    let max_dimension = cfg!(target_os = "macos").then_some(MAX_OUTPUT_DIMENSION);
    let plan = plan_capture(config.region, &display_info(config.display)?, max_dimension)?;
    let (width, height) = (plan.width, plan.height);
    let frame_bytes = frame_byte_len(width, height)?;

    let buf_capacity = frame_bytes.clamp(1 << 20, 8 << 20);
    let (process, mut writer) =
        FfmpegProcess::launch(ffmpeg_path, &config, width, height, buf_capacity)?;
    let child = Arc::clone(&process.child);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = stop_flag.clone();
    let state = Arc::new(AtomicU8::new(STATE_RUNNING));
    let state_clone = state.clone();
    let frame_interval = Duration::from_secs_f64(1.0 / config.fps as f64);
    let display = config.display;
    #[cfg(target_os = "macos")]
    let fps = config.fps;

    let click_tracker = config.show_clicks.then(ClickTracker::new);
    let click_tap_handle = click_tracker.as_ref().and_then(ClickTracker::start);

    let thread = std::thread::spawn(move || -> Result<(), RecordError> {
        let _click_tap_handle = click_tap_handle;
        let outcome = (|| -> Result<(), LoopError> {
            #[cfg(target_os = "macos")]
            let source =
                capture::RecordingSource::start(display, plan.region, (width, height), fps);
            #[cfg(windows)]
            let source = capture::RecordingSource::start(
                display,
                plan.region.unwrap_or(Rect {
                    x: 0,
                    y: 0,
                    width,
                    height,
                }),
            );
            let mut source = source.map_err(|e| LoopError::Fatal(capture_error(e)))?;
            tracing::info!("[record] capturing via {}", source.name());

            let mut captured: Vec<u8> = vec![0u8; frame_bytes];
            let mut composed: Vec<u8> = vec![0u8; frame_bytes];
            let mut prev_is_composed = false;
            let mut click_snapshot: Vec<ClickEvent> = Vec::with_capacity(32);

            let first = source.first_frame(FIRST_FRAME_TIMEOUT, |f| {
                copy_padded(f, width, height, &mut captured);
            });
            match first {
                Ok(true) => {}
                Ok(false) => {
                    tracing::warn!(
                        "[record] no frame from the stream within {FIRST_FRAME_TIMEOUT:?}; recording starts with a black frame"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        "[record] initial frame capture failed ({e}); recording starts with a black frame"
                    );
                }
            }
            writer.write_all(&captured).map_err(LoopError::Write)?;

            let mut clock = FrameClock::new(frame_interval);
            let mut failures = CaptureFailures::default();

            loop {
                if stop_clone.load(Ordering::SeqCst) {
                    break;
                }

                if state_clone.load(Ordering::SeqCst) == STATE_PAUSED {
                    clock.pause_tick();
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                if clock.resume() {
                    failures.reset();
                }

                let due = clock.wait_next();
                let prev: &[u8] = if prev_is_composed {
                    &composed
                } else {
                    &captured
                };
                write_repeated(&mut writer, prev, due - 1).map_err(LoopError::Write)?;

                let frame = source.next_frame(|raw| {
                    copy_padded(raw, width, height, &mut captured);
                });
                match frame {
                    Ok(_) => failures.record_success(),
                    Err(e) => {
                        if let Some(err) = failures.record_failure(Instant::now(), &e) {
                            return Err(LoopError::Capture(err));
                        }
                    }
                }

                if let Some(tracker) = click_tracker.as_ref() {
                    tracker.recent_into(CLICK_LIFETIME_MS, &mut click_snapshot);
                }
                prev_is_composed = cfg!(windows) || !click_snapshot.is_empty();
                let to_write: &[u8] = if prev_is_composed {
                    composed.copy_from_slice(&captured);
                    #[cfg(windows)]
                    capture::windows::draw_cursor(
                        &mut composed,
                        width,
                        height,
                        (plan.click_origin.0 as i32, plan.click_origin.1 as i32),
                    );
                    draw_clicks(
                        &mut composed,
                        width,
                        height,
                        &click_snapshot,
                        plan.click_origin,
                        plan.click_scale,
                    );
                    &composed
                } else {
                    &captured
                };
                writer.write_all(to_write).map_err(LoopError::Write)?;
                clock.advance(due);
            }
            Ok(())
        })();

        let result = finalize(writer, process, outcome);
        state_clone.store(STATE_STOPPED, Ordering::SeqCst);
        result
    });

    Ok(RecordingHandle {
        stop_flag,
        state,
        thread: Some(thread),
        child: Some(child),
    })
}

fn copy_padded(src: &capture::RawFrame, dst_w: u32, dst_h: u32, dst: &mut [u8]) {
    let src_stride = src.width as usize * 4;
    let dst_stride = dst_w as usize * 4;
    if src.width < dst_w || src.height < dst_h {
        dst.fill(0);
    }
    if src_stride == 0 {
        return;
    }
    let row = src_stride.min(dst_stride);
    for (from, to) in src
        .bytes
        .chunks_exact(src_stride)
        .zip(dst.chunks_exact_mut(dst_stride))
    {
        to[..row].copy_from_slice(&from[..row]);
    }
}

const CLICK_LIFETIME_MS: u64 = 700;

#[allow(
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]
fn draw_clicks(
    buf: &mut [u8],
    width: u32,
    height: u32,
    clicks: &[ClickEvent],
    origin: (f64, f64),
    scale: (f64, f64),
) {
    const DOT_RADIUS: f64 = 8.0;
    const DOT_HIGHLIGHT_RADIUS: f64 = 2.5;
    const RING_START_RADIUS: f64 = 12.0;
    const RING_END_RADIUS: f64 = 44.0;
    const RING_THICKNESS: f64 = 2.0;
    const RING_PEAK_ALPHA: f64 = 153.0;

    if clicks.is_empty() {
        return;
    }

    let now = Instant::now();

    let red = if cfg!(target_os = "macos") {
        (60u8, 60u8, 255u8)
    } else {
        (255u8, 60u8, 60u8)
    };
    let white = (255u8, 255u8, 255u8);

    for click in clicks {
        let age_ms = now.duration_since(click.timestamp).as_millis() as f64;
        let t = (age_ms / CLICK_LIFETIME_MS as f64).clamp(0.0, 1.0);

        let px = (click.x - origin.0) * scale.0;
        let py = (click.y - origin.1) * scale.1;

        let dot_alpha = ((1.0 - t).powf(0.6) * 230.0) as u8;
        if dot_alpha > 0 {
            fill_circle(buf, width, height, px, py, DOT_RADIUS, red, dot_alpha);
            fill_circle(
                buf,
                width,
                height,
                px,
                py,
                DOT_HIGHLIGHT_RADIUS,
                white,
                dot_alpha,
            );
        }

        let eased = 1.0 - (1.0 - t).powi(3);
        let radius = RING_START_RADIUS + eased * (RING_END_RADIUS - RING_START_RADIUS);
        let ring_alpha = ((1.0 - t) * RING_PEAK_ALPHA) as u8;
        if ring_alpha > 0 {
            draw_ring(
                buf,
                width,
                height,
                px,
                py,
                radius,
                RING_THICKNESS,
                red,
                ring_alpha,
            );
        }
    }
}

#[allow(clippy::inline_always)]
#[inline(always)]
fn blend_u8(src: u8, dst: u8, alpha: u8) -> u8 {
    let s = u16::from(src);
    let d = u16::from(dst);
    let a = u16::from(alpha);
    let v = s * a + d * (255 - a);
    (((v + 128) + ((v + 128) >> 8)) >> 8) as u8
}

#[allow(
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]
fn fill_circle(
    buf: &mut [u8],
    width: u32,
    height: u32,
    cx: f64,
    cy: f64,
    radius: f64,
    color: (u8, u8, u8),
    alpha: u8,
) {
    if alpha == 0 || radius <= 0.0 {
        return;
    }
    let stride = (width as usize) * 4;

    let min_x = (cx - radius).floor().max(0.0) as u32;
    let max_x = ((cx + radius).ceil() as u32).min(width.saturating_sub(1));
    let min_y = (cy - radius).floor().max(0.0) as u32;
    let max_y = ((cy + radius).ceil() as u32).min(height.saturating_sub(1));

    if min_x > max_x || min_y > max_y {
        return;
    }

    let cx_q8 = (cx * 256.0) as i32;
    let cy_q8 = (cy * 256.0) as i32;
    let r_q8 = (radius * 256.0) as i32;
    let r_sq_q8 = (r_q8 as i64) * (r_q8 as i64);

    let (first, green, third) = color;

    for y in min_y..=max_y {
        let dy_q8 = (y as i32 * 256) - cy_q8;
        let dy_sq = (dy_q8 as i64) * (dy_q8 as i64);
        if dy_sq > r_sq_q8 {
            continue;
        }
        let row_off = (y as usize) * stride;
        for x in min_x..=max_x {
            let dx_q8 = (x as i32 * 256) - cx_q8;
            let dist_sq = dy_sq + (dx_q8 as i64) * (dx_q8 as i64);
            if dist_sq <= r_sq_q8 {
                let off = row_off + (x as usize) * 4;
                buf[off] = blend_u8(first, buf[off], alpha);
                buf[off + 1] = blend_u8(green, buf[off + 1], alpha);
                buf[off + 2] = blend_u8(third, buf[off + 2], alpha);
                buf[off + 3] = 255;
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]
fn draw_ring(
    buf: &mut [u8],
    width: u32,
    height: u32,
    cx: f64,
    cy: f64,
    outer_radius: f64,
    thickness: f64,
    color: (u8, u8, u8),
    alpha: u8,
) {
    if alpha == 0 || outer_radius <= 0.0 || thickness <= 0.0 {
        return;
    }
    let stride = (width as usize) * 4;
    let inner = (outer_radius - thickness).max(0.0);

    let min_x = (cx - outer_radius).floor().max(0.0) as u32;
    let max_x = ((cx + outer_radius).ceil() as u32).min(width.saturating_sub(1));
    let min_y = (cy - outer_radius).floor().max(0.0) as u32;
    let max_y = ((cy + outer_radius).ceil() as u32).min(height.saturating_sub(1));

    if min_x > max_x || min_y > max_y {
        return;
    }

    let cx_q8 = (cx * 256.0) as i32;
    let cy_q8 = (cy * 256.0) as i32;
    let outer_q8 = (outer_radius * 256.0) as i32;
    let inner_q8 = (inner * 256.0) as i32;
    let outer_sq = (outer_q8 as i64) * (outer_q8 as i64);
    let inner_sq = (inner_q8 as i64) * (inner_q8 as i64);

    let (first, green, third) = color;

    for y in min_y..=max_y {
        let dy_q8 = (y as i32 * 256) - cy_q8;
        let dy_sq = (dy_q8 as i64) * (dy_q8 as i64);
        if dy_sq > outer_sq {
            continue;
        }
        let row_off = (y as usize) * stride;
        for x in min_x..=max_x {
            let dx_q8 = (x as i32 * 256) - cx_q8;
            let dist_sq = dy_sq + (dx_q8 as i64) * (dx_q8 as i64);
            if dist_sq <= outer_sq && dist_sq >= inner_sq {
                let off = row_off + (x as usize) * 4;
                buf[off] = blend_u8(first, buf[off], alpha);
                buf[off + 1] = blend_u8(green, buf[off + 1], alpha);
                buf[off + 2] = blend_u8(third, buf[off + 2], alpha);
                buf[off + 3] = 255;
            }
        }
    }
}

fn ffmpeg_args(config: &RecordConfig, width: u32, height: u32) -> Vec<String> {
    let crf = match config.quality {
        RecordingQuality::Low => "28",
        RecordingQuality::Medium => "23",
        RecordingQuality::High => "18",
    };

    let (out_w, out_h) =
        capture::scaled_even_size(width as usize, height as usize, Some(MAX_OUTPUT_DIMENSION));
    let shrink = (out_w.max(2), out_h.max(2));
    let shrink = (shrink != (width, height)).then(|| format!("scale={}:{}", shrink.0, shrink.1));

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-nostats".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        PIXEL_FORMAT.into(),
        "-s".into(),
        format!("{}x{}", width, height),
        "-r".into(),
        config.fps.to_string(),
        "-i".into(),
        "-".into(),
        "-an".into(),
    ];

    match config.format {
        RecordingFormat::Mp4 => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "fast".into(),
                "-crf".into(),
                crf.into(),
                "-vf".into(),
                format!(
                    "{}out_color_matrix=bt709:out_range=tv,format=yuv420p,\
                     setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv",
                    shrink.map_or("scale=".into(), |s| s + ":")
                ),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-colorspace".into(),
                "bt709".into(),
                "-color_primaries".into(),
                "bt709".into(),
                "-color_trc".into(),
                "bt709".into(),
                "-color_range".into(),
                "tv".into(),
                "-g".into(),
                (config.fps * 2).to_string(),
                "-movflags".into(),
                "+frag_keyframe+empty_moov+default_base_moof".into(),
            ]);
        }
        RecordingFormat::Gif => {
            args.extend([
                "-vf".into(),
                format!(
                    "{}split[s0][s1];[s0]palettegen=stats_mode=single[p];[s1][p]paletteuse=new=1",
                    shrink.map_or(String::new(), |s| s + ",")
                ),
                "-loop".into(),
                "0".into(),
            ]);
        }
    }

    args.push("--".into());
    args.push(config.output_path.to_string_lossy().to_string());
    args
}

fn spawn_ffmpeg(
    ffmpeg_path: &Path,
    config: &RecordConfig,
    width: u32,
    height: u32,
) -> Result<Child, RecordError> {
    if let Some(parent) = config.output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| RecordError::WriteFailed(format!("failed to create output dir: {}", e)))?;
    }

    super::background_command(ffmpeg_path)
        .args(ffmpeg_args(config, width, height))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RecordError::FfmpegSpawnFailed(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapforge_storage::config::{RecordingFormat, RecordingQuality};
    use std::path::PathBuf;
    #[cfg(unix)]
    use std::process::Command;

    fn test_config(path: &Path) -> super::super::RecordConfig {
        super::super::RecordConfig {
            display: 0,
            region: None,
            output_path: path.to_path_buf(),
            format: RecordingFormat::Mp4,
            fps: 10,
            quality: RecordingQuality::Low,
            ffmpeg_path: None,
            show_clicks: false,
        }
    }

    #[test]
    fn test_recording_handle_stop_flag() {
        let flag = Arc::new(AtomicBool::new(false));
        assert!(!flag.load(Ordering::SeqCst));
        flag.store(true, Ordering::SeqCst);
        assert!(flag.load(Ordering::SeqCst));
    }

    fn detached_handle() -> RecordingHandle {
        RecordingHandle {
            stop_flag: Arc::new(AtomicBool::new(false)),
            state: Arc::new(AtomicU8::new(STATE_RUNNING)),
            thread: None,
            child: None,
        }
    }

    #[test]
    fn pause_resume_are_idempotent() {
        let h = detached_handle();
        assert!(h.pause());
        assert!(h.pause(), "pausing a paused recording is still paused");
        assert!(h.is_paused());
        assert!(h.resume());
        assert!(h.resume(), "resuming a running recording is still running");
        assert!(h.is_running());
    }

    #[test]
    fn pause_resume_never_overwrite_stopped() {
        let h = detached_handle();
        h.state.store(STATE_STOPPED, Ordering::SeqCst);
        assert!(!h.pause());
        assert_eq!(h.state.load(Ordering::SeqCst), STATE_STOPPED);
        assert!(!h.resume());
        assert_eq!(h.state.load(Ordering::SeqCst), STATE_STOPPED);
        assert!(!h.is_alive());
    }

    #[test]
    fn is_alive_tracks_worker_thread() {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let state = Arc::new(AtomicU8::new(STATE_RUNNING));
        let (flag, st) = (stop_flag.clone(), state.clone());
        let thread = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            st.store(STATE_STOPPED, Ordering::SeqCst);
            Err(RecordError::CaptureFailed("boom".into()))
        });
        let h = RecordingHandle {
            stop_flag: stop_flag.clone(),
            state,
            thread: Some(thread),
            child: None,
        };
        assert!(h.is_alive());
        assert!(h.pause());
        assert!(h.is_alive(), "paused is still alive");
        stop_flag.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(5);
        while h.is_alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!h.is_alive());
        assert!(matches!(h.stop(), Err(RecordError::CaptureFailed(_))));
    }

    #[test]
    fn frames_due_on_time_is_one() {
        let iv = Duration::from_millis(100);
        assert_eq!(frames_due(Duration::from_millis(200), iv, 2), 1);
        assert_eq!(frames_due(Duration::from_millis(50), iv, 2), 1);
    }

    #[test]
    fn frames_due_after_stall_counts_missed_slots() {
        let iv = Duration::from_millis(100);
        assert_eq!(frames_due(Duration::from_millis(500), iv, 2), 4);
    }

    #[test]
    fn catch_up_repeats_previous_frame_before_new_one() {
        let prev = [1u8, 1];
        let new = [2u8, 2];
        let mut out = Vec::new();
        let due = 3;
        write_repeated(&mut out, &prev, due - 1).unwrap();
        out.write_all(&new).unwrap();
        assert_eq!(out, vec![1, 1, 1, 1, 2, 2]);

        let mut none = Vec::new();
        write_repeated(&mut none, &prev, 0).unwrap();
        assert_eq!(none, Vec::<u8>::new());
    }

    #[test]
    fn capture_failures_end_recording_only_after_limit() {
        let mut f = CaptureFailures::default();
        let t0 = Instant::now();
        let e = capture::CaptureError::CaptureFailed;
        assert!(f.record_failure(t0, &e).is_none());
        assert!(f
            .record_failure(t0 + Duration::from_millis(2900), &e)
            .is_none());
        let err = f.record_failure(t0 + CAPTURE_FAILURE_LIMIT, &e);
        assert!(
            matches!(err, Some(RecordError::CaptureFailed(ref m)) if m.contains("screen capture failed"))
        );
    }

    #[test]
    fn capture_no_display_ends_recording_immediately() {
        let mut f = CaptureFailures::default();
        let err = f.record_failure(Instant::now(), &capture::CaptureError::NoDisplay(1));
        assert!(
            matches!(err, Some(RecordError::CaptureFailed(ref m)) if m.contains("disconnected"))
        );
    }

    #[test]
    fn capture_success_resets_failure_streak() {
        let mut f = CaptureFailures::default();
        let t0 = Instant::now();
        let e = capture::CaptureError::CaptureFailed;
        assert!(f.record_failure(t0, &e).is_none());
        f.record_success();
        assert!(f.record_failure(t0 + Duration::from_secs(10), &e).is_none());
    }

    #[test]
    fn frame_byte_len_rejects_overflow_and_empty() {
        assert_eq!(frame_byte_len(2, 3).unwrap(), 24);
        assert!(matches!(
            frame_byte_len(0, 10),
            Err(RecordError::CaptureFailed(_))
        ));
        #[cfg(target_pointer_width = "32")]
        assert!(frame_byte_len(u32::MAX, u32::MAX).is_err());
        #[cfg(target_pointer_width = "64")]
        assert_eq!(
            frame_byte_len(u32::MAX, u32::MAX).ok(),
            (u32::MAX as usize)
                .checked_mul(u32::MAX as usize)
                .and_then(|n| n.checked_mul(4))
        );
    }

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn retina() -> Display {
        Display {
            pixels: (3420, 2224),
            origin: (-1710.0, 100.0),
            pixels_per_point: 2.0,
        }
    }

    #[test]
    fn small_region_is_recorded_at_its_own_size() {
        let plan = plan_capture(Some(rect(100, 60, 800, 240)), &retina(), Some(1920)).unwrap();
        assert_eq!(
            plan,
            CapturePlan {
                width: 800,
                height: 240,
                region: Some(rect(100, 60, 800, 240)),
                click_origin: (-1660.0, 130.0),
                click_scale: (2.0, 2.0),
            }
        );
    }

    #[test]
    fn large_region_and_whole_display_are_capped_at_1920() {
        let plan = plan_capture(Some(rect(0, 200, 2400, 1000)), &retina(), Some(1920)).unwrap();
        assert_eq!((plan.width, plan.height), (1920, 800));
        assert_eq!(plan.click_origin, (-1710.0, 200.0));
        assert_eq!(plan.click_scale, (1.6, 1.6));

        let plan = plan_capture(None, &retina(), Some(1920)).unwrap();
        assert_eq!((plan.width, plan.height, plan.region), (1920, 1248, None));
        assert_eq!(plan.click_origin, (-1710.0, 100.0));

        let plan = plan_capture(None, &retina(), None).unwrap();
        assert_eq!((plan.width, plan.height), (3420, 2224));

        let plan = plan_capture(Some(rect(0, 0, 3420, 2)), &retina(), Some(1920)).unwrap();
        assert_eq!((plan.width, plan.height), (1920, 2));
    }

    #[test]
    fn region_is_clipped_to_display_and_rounded_even() {
        let out = |r| even_region(r, (1920, 1080)).unwrap();
        assert_eq!(out(rect(101, 201, 801, 601)), rect(100, 200, 800, 600));
        assert_eq!(out(rect(-100, -50, 5000, 5000)), rect(0, 0, 1920, 1080));
        assert_eq!(out(rect(1800, 1000, 400, 400)), rect(1800, 1000, 120, 80));
    }

    #[test]
    fn region_outside_or_degenerate_errors() {
        for region in [
            rect(5000, 0, 10, 10),
            rect(-500, 0, 100, 100),
            rect(10, 10, 1, 1),
            rect(i32::MAX, i32::MAX, u32::MAX, u32::MAX),
        ] {
            assert!(matches!(
                even_region(region, (1920, 1080)),
                Err(RecordError::CaptureFailed(_))
            ));
        }
        assert!(even_region(rect(0, 0, 10, 10), (0, 0)).is_err());
        let nothing = Display {
            pixels: (0, 0),
            ..retina()
        };
        assert!(plan_capture(None, &nothing, Some(1920)).is_err());
    }

    #[test]
    fn fps_is_clamped_per_format() {
        assert_eq!(clamp_fps(60, &RecordingFormat::Gif), 50);
        assert_eq!(clamp_fps(30, &RecordingFormat::Gif), 30);
        assert_eq!(clamp_fps(60, &RecordingFormat::Mp4), 60);
        assert_eq!(clamp_fps(0, &RecordingFormat::Mp4), 1);
    }

    #[test]
    fn mp4_args_tag_bt709_and_fragment() {
        let cfg = test_config(Path::new("/tmp/x.mp4"));
        let args = ffmpeg_args(&cfg, 64, 48);
        let joined = args.join(" ");
        assert!(joined.contains("out_color_matrix=bt709"));
        assert!(joined.contains("-colorspace bt709"));
        assert!(joined.contains("-color_primaries bt709"));
        assert!(joined.contains("-color_trc bt709"));
        assert!(joined.contains("+frag_keyframe+empty_moov+default_base_moof"));
        assert_eq!(args.iter().filter(|a| *a == "-vf").count(), 1);
        assert_eq!(args.last().map(String::as_str), Some("/tmp/x.mp4"));

        let mut gif = cfg.clone();
        gif.format = RecordingFormat::Gif;
        let joined = ffmpeg_args(&gif, 64, 48).join(" ");
        assert!(!joined.contains("movflags"));
        assert!(!joined.contains("bt709"));
    }

    #[test]
    fn only_frames_over_1920_are_shrunk_by_ffmpeg() {
        let mut cfg = test_config(Path::new("/tmp/x.mp4"));
        let filter = |cfg: &RecordConfig, w, h| {
            let args = ffmpeg_args(cfg, w, h);
            args[args.iter().position(|a| a == "-vf").unwrap() + 1].clone()
        };
        assert!(filter(&cfg, 1920, 1080).starts_with("scale=out_color_matrix=bt709:"));
        assert!(filter(&cfg, 3840, 2160).starts_with("scale=1920:1080:out_color_matrix=bt709:"));
        assert!(filter(&cfg, 1440, 2560).starts_with("scale=1080:1920:out_color_matrix"));
        assert!(filter(&cfg, 3840, 2).starts_with("scale=1920:2:"));
        cfg.format = RecordingFormat::Gif;
        assert!(filter(&cfg, 1920, 1080).starts_with("split[s0][s1];"));
        assert!(filter(&cfg, 3840, 2160).starts_with("scale=1920:1080,split[s0][s1];"));
    }

    #[test]
    fn click_lands_on_its_pixel_in_a_region() {
        let plan = plan_capture(Some(rect(100, 60, 40, 40)), &retina(), Some(1920)).unwrap();
        let mut buf = solid(40, 40, 0x00);
        let click = ClickEvent {
            x: -1650.0,
            y: 140.0,
            right_click: false,
            timestamp: Instant::now(),
        };
        draw_clicks(
            &mut buf,
            40,
            40,
            &[click],
            plan.click_origin,
            plan.click_scale,
        );
        let center = (20 * 40 + 20) * 4;
        assert!(buf[center..center + 3].iter().all(|&b| b > 150));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ffmpeg_stdin_has_sigpipe_disabled() {
        use std::os::fd::AsRawFd;
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        disable_sigpipe(&stdin).unwrap();
        let flag = unsafe { libc::fcntl(stdin.as_raw_fd(), F_GETNOSIGPIPE) };
        assert_eq!(flag, 1);
        drop(stdin);
        let _ = child.wait();
    }

    #[cfg(unix)]
    #[test]
    fn write_after_child_exit_reports_ffmpeg_error() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "echo 'No space left on device' >&2; exit 1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        disable_sigpipe(&stdin).unwrap();
        let (stderr_buf, stderr_thread) = spawn_stderr_drain(child.stderr.take());
        let process = FfmpegProcess {
            child: Arc::new(Mutex::new(child)),
            stderr_buf,
            stderr_thread,
        };
        let chunk = vec![0u8; 64 * 1024];
        let err = loop {
            if let Err(e) = stdin.write_all(&chunk) {
                break e;
            }
        };
        drop(stdin);
        let msg = process.write_error(&err).to_string();
        assert!(msg.contains("No space left on device"), "got: {msg}");
    }

    #[test]
    fn handle_starts_running_not_paused() {
        let h = detached_handle();
        assert!(h.is_running());
        assert!(!h.is_paused());
    }

    #[test]
    fn handle_pause_then_resume_round_trips_state() {
        let h = detached_handle();
        assert!(h.pause());
        assert!(h.is_paused());
        assert!(!h.is_running());
        assert!(h.resume());
        assert!(h.is_running());
        assert!(!h.is_paused());
    }

    #[test]
    fn handle_stop_sets_flag_and_clears_running() {
        let h = detached_handle();
        let flag = h.stop_flag.clone();
        let state = h.state.clone();
        assert!(h.stop().is_ok());
        assert!(flag.load(Ordering::SeqCst), "stop must raise the stop flag");
        assert_eq!(
            state.load(Ordering::SeqCst),
            STATE_STOPPED,
            "stop must move state to STOPPED"
        );
    }

    #[test]
    fn handle_drop_raises_stop_flag() {
        let h = detached_handle();
        let flag = h.stop_flag.clone();
        drop(h);
        assert!(flag.load(Ordering::SeqCst));
    }

    #[test]
    fn validate_ffmpeg_rejects_non_ffmpeg_binary() {
        let echo = Path::new("/bin/echo");
        if !echo.exists() {
            return;
        }
        let result = validate_ffmpeg(echo);
        assert!(matches!(result, Err(RecordError::FfmpegSpawnFailed(_))));
    }

    #[test]
    fn validate_ffmpeg_unexecutable_path_errors() {
        let result = validate_ffmpeg(Path::new("/nonexistent/definitely/not/ffmpeg"));
        assert!(matches!(result, Err(RecordError::FfmpegSpawnFailed(_))));
    }

    #[test]
    fn test_start_recording_no_ffmpeg() {
        let tmp = tempfile::tempdir().unwrap();
        let config = super::super::RecordConfig {
            display: 0,
            region: None,
            output_path: tmp.path().join("test.mp4"),
            format: RecordingFormat::Mp4,
            fps: 10,
            quality: RecordingQuality::Low,
            ffmpeg_path: Some(PathBuf::from("/nonexistent/ffmpeg")),
            show_clicks: false,
        };
        let _ = start_recording(config);
    }

    #[test]
    fn test_start_and_stop_recording() {
        if super::super::find_ffmpeg(None).is_err() {
            return;
        }
        if snapforge_capture::capture::capture_fullscreen(0).is_err() {
            return;
        }

        let tmp = tempfile::tempdir().unwrap();
        let config = test_config(&tmp.path().join("recording.mp4"));

        if let Ok(handle) = start_recording(config) {
            assert!(handle.is_running());
            std::thread::sleep(Duration::from_millis(500));
            match handle.stop() {
                Ok(()) => {}
                Err(RecordError::CaptureFailed(e)) => {
                    eprintln!("skipping: capture unavailable in this environment: {e}");
                }
                Err(e) => panic!("stop failed: {e:?}"),
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs Screen Recording permission, a display, ffmpeg and ffprobe"]
    fn e2e_record_two_seconds() {
        assert!(
            snapforge_capture::capture::has_permission(),
            "the test binary lacks Screen Recording permission (System Settings > Privacy & Security > Screen Recording)"
        );
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("e2e.mp4");
        let mut config = test_config(&out);
        config.fps = 30;
        let handle = start_recording(config).expect("recording should start");
        std::thread::sleep(Duration::from_secs(2));
        handle.stop().expect("recording should stop cleanly");

        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-count_frames",
                "-show_entries",
                "stream=width,height,pix_fmt,nb_read_frames,color_space,color_primaries,color_transfer,color_range",
                "-of",
                "default=noprint_wrappers=1",
            ])
            .arg(&out)
            .output()
            .expect("ffprobe should run");
        let text = String::from_utf8_lossy(&probe.stdout).to_string();
        eprintln!("ffprobe:\n{text}");
        assert!(
            probe.status.success(),
            "ffprobe failed: {}",
            String::from_utf8_lossy(&probe.stderr)
        );
        let field = |k: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(&format!("{k}=")))
                .unwrap_or_default()
                .to_string()
        };
        let frames: u64 = field("nb_read_frames").parse().unwrap_or(0);
        assert!(
            (45..=75).contains(&frames),
            "expected ~60 frames at 30 fps, got {frames}"
        );
        assert_eq!(field("pix_fmt"), "yuv420p");
        assert_eq!(field("color_primaries"), "bt709");
        assert_eq!(field("color_transfer"), "bt709");
        assert_eq!(field("color_space"), "bt709");
        assert_eq!(field("color_range"), "tv");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs Screen Recording permission, a display, ffmpeg and ffprobe"]
    fn e2e_region_is_not_scaled() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("region.mp4");
        let mut config = test_config(&out);
        config.region = Some(rect(100, 60, 800, 240));
        let handle = start_recording(config).expect("recording should start");
        std::thread::sleep(Duration::from_secs(1));
        handle.stop().expect("recording should stop cleanly");
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "stream=width,height"])
            .args(["-of", "csv=p=0"])
            .arg(&out)
            .output()
            .expect("ffprobe should run");
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "800,240");
    }

    #[test]
    fn blend_u8_alpha_zero_keeps_destination() {
        assert_eq!(blend_u8(255, 17, 0), 17);
        assert_eq!(blend_u8(0, 200, 0), 200);
    }

    #[test]
    fn blend_u8_alpha_full_takes_source() {
        assert_eq!(blend_u8(200, 0, 255), 200);
        assert_eq!(blend_u8(0, 255, 255), 0);
    }

    #[test]
    fn blend_u8_half_alpha_is_midpoint_within_one_ulp() {
        let out = blend_u8(255, 0, 128);
        assert!(
            (127..=128).contains(&out),
            "expected ~128, got {} (drifted >1 ULP)",
            out
        );
    }

    #[test]
    fn blend_u8_never_drifts_more_than_one_from_exact() {
        for src in 0u16..=255 {
            for dst in 0u16..=255 {
                for alpha in 0u16..=255 {
                    let exact = ((src * alpha + dst * (255 - alpha)) + 127) / 255;
                    let got = blend_u8(src as u8, dst as u8, alpha as u8) as u16;
                    let diff = exact.abs_diff(got);
                    assert!(
                        diff <= 1,
                        "blend_u8({src},{dst},{alpha}) = {got}, exact {exact}, diff {diff}"
                    );
                }
            }
        }
    }

    fn solid(w: u32, h: u32, byte: u8) -> Vec<u8> {
        vec![byte; (w as usize) * (h as usize) * 4]
    }

    #[test]
    fn frames_of_another_size_are_cut_or_padded() {
        let frame = |width, height| capture::RawFrame {
            bytes: (1..=width * height)
                .flat_map(|pixel| [pixel as u8; 4])
                .collect(),
            width,
            height,
        };
        let copied = |width, height| {
            let mut dst = vec![0x55u8; 3 * 2 * 4];
            copy_padded(&frame(width, height), 3, 2, &mut dst);
            dst.iter().step_by(4).copied().collect::<Vec<_>>()
        };
        assert_eq!(copied(3, 2), [1, 2, 3, 4, 5, 6]);
        assert_eq!(copied(4, 3), [1, 2, 3, 5, 6, 7]);
        assert_eq!(copied(2, 1), [1, 2, 0, 0, 0, 0]);
        assert_eq!(copied(2, 3), [1, 2, 0, 3, 4, 0]);
        assert_eq!(copied(0, 0), [0; 6]);
    }

    #[test]
    fn fill_circle_zero_alpha_is_noop() {
        let mut buf = solid(8, 8, 0x10);
        let before = buf.clone();
        fill_circle(&mut buf, 8, 8, 4.0, 4.0, 3.0, (255, 255, 255), 0);
        assert_eq!(buf, before, "alpha=0 should not modify the buffer");
    }

    #[test]
    fn fill_circle_offscreen_center_does_not_panic_or_write() {
        let mut buf = solid(8, 8, 0x10);
        let before = buf.clone();
        fill_circle(&mut buf, 8, 8, 1000.0, 1000.0, 3.0, (255, 0, 0), 200);
        assert_eq!(buf, before, "off-screen circle should be a no-op");
    }

    #[test]
    fn fill_circle_center_pixel_is_blended() {
        let mut buf = solid(8, 8, 0x00);
        fill_circle(&mut buf, 8, 8, 4.0, 4.0, 2.0, (255, 255, 255), 255);
        let stride = 8 * 4;
        let center = 4 * stride + 4 * 4;
        assert_eq!(&buf[center..center + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn draw_ring_zero_thickness_is_noop() {
        let mut buf = solid(8, 8, 0x10);
        let before = buf.clone();
        draw_ring(&mut buf, 8, 8, 4.0, 4.0, 3.0, 0.0, (255, 0, 0), 200);
        assert_eq!(buf, before, "zero-thickness ring should be a no-op");
    }

    #[test]
    fn draw_clicks_empty_slice_is_noop() {
        let mut buf = solid(8, 8, 0x10);
        let before = buf.clone();
        draw_clicks(&mut buf, 8, 8, &[], (0.0, 0.0), (1.0, 1.0));
        assert_eq!(buf, before, "no clicks should leave the frame untouched");
    }

    #[test]
    fn draw_clicks_fresh_click_draws_dot_and_ring() {
        let mut buf = solid(40, 40, 0x00);
        let click = ClickEvent {
            x: 20.0,
            y: 20.0,
            right_click: false,
            timestamp: Instant::now(),
        };
        draw_clicks(&mut buf, 40, 40, &[click], (0.0, 0.0), (1.0, 1.0));

        let stride = 40 * 4;
        let center = 20 * stride + 20 * 4;
        assert!(
            buf[center] > 150 && buf[center + 1] > 150 && buf[center + 2] > 150,
            "expected a bright center highlight"
        );

        let ring = 20 * stride + 32 * 4;
        assert!(
            buf[ring + if cfg!(target_os = "macos") { 2 } else { 0 }] > 40,
            "expected a red-tinted ring pixel at the starting radius"
        );
    }
}
