mod view;

pub use view::{TALL, WIDTH};

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, App, AppContext, Bounds, Context, DisplayId, Entity, Global, Pixels};
use snapforge_capture::clicks;
use snapforge_core::recording::{
    RecordingHandle, RecordingRequest, start_recording, stop_recording,
};
use snapforge_core::{AppError, RecordError, RecordingFormat, Rect};
use snapforge_storage::clipboard::copy_file_to_clipboard;
use snapforge_storage::config::AppConfig;
use snapforge_storage::history::is_incomplete_mp4;

use crate::notices::{self, Notice};
use crate::overlay;
use crate::overlay::finish::{file_name, reason};

const TICK: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Recording(u64),
    Paused(u64),
    Saving,
}

#[derive(Debug, Clone, Copy)]
pub struct Place {
    pub display: usize,
    pub display_id: DisplayId,
    pub region: Option<Rect>,
    pub line: Option<Bounds<Pixels>>,
    pub bar: Bounds<Pixels>,
}

#[derive(Default)]
struct Clock {
    banked: Duration,
    running_since: Option<Instant>,
}

impl Clock {
    fn start(&mut self, now: Instant) {
        self.running_since.get_or_insert(now);
    }

    fn pause(&mut self, now: Instant) {
        self.banked = self.elapsed(now);
        self.running_since = None;
    }

    fn elapsed(&self, now: Instant) -> Duration {
        let lap = self.running_since.map(|since| now.duration_since(since));
        self.banked + lap.unwrap_or_default()
    }
}

struct Live {
    handle: RecordingHandle,
    clock: Clock,
    paused_by_sleep: bool,
}

enum State {
    Idle,
    Live(Live),
    Saving,
}

pub struct Recorder {
    state: State,
    shown: Status,
    windows: Vec<AnyWindowHandle>,
    then_quit: bool,
}

struct Current(Entity<Recorder>);

impl Global for Current {}

pub fn init(cx: &mut App) {
    let recorder = cx.new(|_| Recorder {
        state: State::Idle,
        shown: Status::Idle,
        windows: Vec::new(),
        then_quit: false,
    });
    cx.set_global(Current(recorder.clone()));
    let sleeping = recorder.clone();
    cx.on_system_sleep(move |cx| {
        sleeping.update(cx, |recorder, cx| {
            if matches!(recorder.shown, Status::Recording(_)) {
                recorder.toggle_pause(cx);
                if let State::Live(live) = &mut recorder.state {
                    live.paused_by_sleep = live.clock.running_since.is_none();
                }
            }
        });
    })
    .detach();
    cx.on_system_wake(move |cx| {
        recorder.update(cx, |recorder, cx| {
            if matches!(&recorder.state, State::Live(live) if live.paused_by_sleep) {
                recorder.toggle_pause(cx);
            }
        });
    })
    .detach();
}

pub fn current(cx: &App) -> Entity<Recorder> {
    cx.global::<Current>().0.clone()
}

pub fn status(cx: &App) -> Status {
    cx.global::<Current>().0.read(cx).shown
}

pub fn stop(cx: &mut App) {
    current(cx).update(cx, Recorder::stop);
}

pub fn toggle_pause(cx: &mut App) {
    current(cx).update(cx, Recorder::toggle_pause);
}

pub fn quit_after_saving(cx: &mut App) -> bool {
    current(cx).update(cx, |recorder, cx| {
        recorder.then_quit = recorder.shown != Status::Idle;
        recorder.stop(cx);
        recorder.then_quit
    })
}

pub fn start(
    place: Place,
    config: &AppConfig,
    chooser: AnyWindowHandle,
    cx: &mut App,
    failed: impl FnOnce(String, &mut App) + 'static,
) {
    let request = request(place, config, jiff::ZonedDateTime::now().datetime());
    let show_clicks = request.show_clicks;
    let started = cx.background_spawn(async move { start_recording(request) });
    cx.spawn(async move |cx| {
        let handle = match started.await {
            Ok(handle) => handle,
            Err(error) => {
                tracing::error!("Could not start recording: {error}");
                return cx.update(|cx| failed(explain(&error), cx));
            }
        };
        if chooser.update(cx, |_, _, _| ()).is_err() {
            return cx.background_spawn(async move { discard(handle) }).await;
        }
        cx.update(|cx| {
            overlay::close(cx);
            current(cx).update(cx, |recorder, cx| recorder.begin(handle, cx));
            if show_clicks && !clicks::has_permission() {
                clicks::request_permission();
                notices::show(&Notice::ClicksHidden, cx);
            }
        });
        view::open(place, cx).await;
    })
    .detach();
}

impl Recorder {
    fn begin(&mut self, handle: RecordingHandle, cx: &mut Context<Self>) {
        let mut clock = Clock::default();
        clock.start(Instant::now());
        self.state = State::Live(Live {
            handle,
            clock,
            paused_by_sleep: false,
        });
        self.refresh(cx);
        cx.spawn(async move |recorder, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let goes_on = recorder.update(cx, |recorder, cx| {
                    let State::Live(live) = &recorder.state else {
                        return false;
                    };
                    if !live.handle.is_alive() {
                        tracing::warn!("The recording ended by itself");
                        recorder.stop(cx);
                        return false;
                    }
                    recorder.refresh(cx);
                    true
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let now = match &self.state {
            State::Idle => Status::Idle,
            State::Saving => Status::Saving,
            State::Live(live) => {
                let seconds = live.clock.elapsed(Instant::now()).as_secs();
                if live.clock.running_since.is_some() {
                    Status::Recording(seconds)
                } else {
                    Status::Paused(seconds)
                }
            }
        };
        if self.shown != now {
            self.shown = now;
            cx.notify();
        }
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        let State::Live(live) = &mut self.state else {
            return;
        };
        let was_running = live.clock.running_since.is_some();
        let done = if was_running {
            live.handle.pause()
        } else {
            live.handle.resume()
        };
        if let Err(error) = done {
            tracing::error!("Could not pause or resume: {error}");
            return;
        }
        if was_running {
            live.clock.pause(Instant::now());
        } else {
            live.clock.start(Instant::now());
        }
        live.paused_by_sleep = false;
        self.refresh(cx);
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Live(_)) {
            return;
        }
        let State::Live(live) = std::mem::replace(&mut self.state, State::Saving) else {
            return;
        };
        self.refresh(cx);
        let path = live.handle.output_path().to_path_buf();
        let copy = crate::windows::load_settings().auto_copy_clipboard;
        let saved = cx.background_spawn(async move {
            let stopped = stop_recording(live.handle);
            finished(&path, stopped, copy)
        });
        cx.spawn(async move |recorder, cx| {
            let notice = saved.await;
            let _ = recorder.update(cx, |recorder, cx| {
                recorder.state = State::Idle;
                recorder.refresh(cx);
                let windows = std::mem::take(&mut recorder.windows);
                let then_quit = recorder.then_quit;
                cx.defer(move |cx| {
                    for window in windows {
                        let _ = window.update(cx, |_, window, _| window.remove_window());
                    }
                    notices::show(&notice, cx);
                    if then_quit {
                        cx.quit();
                    }
                });
            });
        })
        .detach();
    }
}

fn discard(handle: RecordingHandle) {
    let path = handle.output_path().to_path_buf();
    drop(handle);
    if let Err(error) = std::fs::remove_file(&path) {
        tracing::warn!("Could not remove a cancelled recording: {error}");
    }
}

fn finished(path: &Path, stopped: Result<(), AppError>, copy: bool) -> Notice {
    let has_video = std::fs::metadata(path).is_ok_and(|file| file.len() > 0)
        && !is_incomplete_mp4(&path.to_string_lossy());
    match stopped {
        Ok(()) if has_video => {
            let copied = copy
                && copy_file_to_clipboard(path)
                    .inspect_err(|error| tracing::warn!("Could not copy the recording: {error}"))
                    .is_ok();
            let file = path.file_name().unwrap_or_default().display().to_string();
            tracing::info!("Saved {file}");
            Notice::RecordingSaved { file, copied }
        }
        Ok(()) => Notice::RecordingLost("The recording is empty.".into()),
        Err(error) => {
            tracing::error!("The recording ended with an error: {error}");
            if has_video {
                Notice::RecordingCut
            } else {
                Notice::RecordingLost(explain(&error))
            }
        }
    }
}

fn request(place: Place, config: &AppConfig, now: jiff::civil::DateTime) -> RecordingRequest {
    let recording = &config.recording;
    let extension = match recording.format {
        RecordingFormat::Mp4 => "mp4",
        RecordingFormat::Gif => "gif",
    };
    let name = file_name("recording_{date}_{time}", extension, now);
    let output_path: PathBuf = config.save_directory.join(name);
    RecordingRequest {
        display: place.display,
        region: place.region,
        output_path,
        format: recording.format.clone(),
        fps: recording.fps,
        quality: recording.quality.clone(),
        ffmpeg_path: None,
        add_to_history_on_stop: true,
        show_clicks: recording.show_clicks,
    }
}

fn explain(error: &AppError) -> String {
    match error {
        AppError::Recording(RecordError::FfmpegNotFound | RecordError::FfmpegSpawnFailed(_)) => {
            "The part that makes videos is missing. Install Snapforge again.".into()
        }
        AppError::Recording(RecordError::CaptureFailed(_)) => {
            "The screen couldn’t be recorded.".into()
        }
        AppError::Recording(RecordError::WriteFailed(why)) if why.contains("No space left") => {
            "The disk is full.".into()
        }
        AppError::Recording(_) => "The video couldn’t be written.".into(),
        error => reason(error),
    }
}

pub fn time(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_time_is_not_counted() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut clock = Clock::default();
        clock.start(at(0));
        assert_eq!(clock.elapsed(at(10)).as_secs(), 10);
        clock.pause(at(10));
        assert_eq!(clock.elapsed(at(50)).as_secs(), 10);
        clock.start(at(50));
        clock.start(at(52));
        assert_eq!(clock.elapsed(at(55)).as_secs(), 15);
    }

    #[test]
    fn times_read_like_a_clock() {
        assert_eq!(
            [0, 42, 60, 3599, 3723].map(time),
            ["0:00", "0:42", "1:00", "59:59", "1:02:03"]
        );
    }

    #[test]
    fn the_end_of_a_recording_is_told_honestly() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("clip.gif");
        let failed = || Err(AppError::Recording(RecordError::WriteFailed("x".into())));
        std::fs::write(&path, "").unwrap();
        assert!(matches!(
            finished(&path, Ok(()), false),
            Notice::RecordingLost(_)
        ));
        assert!(matches!(
            finished(&path, failed(), false),
            Notice::RecordingLost(_)
        ));
        std::fs::write(&path, "GIF89a").unwrap();
        assert_eq!(finished(&path, failed(), false), Notice::RecordingCut);
        let saved = Notice::RecordingSaved {
            file: "clip.gif".into(),
            copied: false,
        };
        assert_eq!(finished(&path, Ok(()), false), saved);
    }
}
