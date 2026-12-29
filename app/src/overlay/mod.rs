mod bar;
mod drawing;
pub mod finish;
mod geometry;
pub mod message;
pub mod picture;
mod record_bar;
mod screen;
mod selftest;
mod session;
pub mod shortcuts;
#[cfg(test)]
mod tests;
mod timing;
mod tools;

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Global, PlatformDisplay, Task,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};
use snapforge_capture::capture;

use crate::platform;
use crate::windows::load_settings;
use message::{MessageView, Problem};
use screen::ScreenView;
use session::{Screen, Session};
use timing::ms;
use tools::Pen;

const FADE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Choose,
    Display,
    Record,
}

struct Overlay {
    opening: Task<()>,
    windows: Vec<AnyWindowHandle>,
}

impl Global for Overlay {}

pub fn init(cx: &mut App) {
    cx.set_global(Pen::default());
    cx.set_global(Overlay {
        opening: Task::ready(()),
        windows: Vec::new(),
    });
    cx.observe_displays(|_, cx| close(cx)).detach();
}

pub fn is_open(cx: &App) -> bool {
    let overlay = cx.global::<Overlay>();
    !overlay.opening.is_ready() || !overlay.windows.is_empty()
}

pub fn open_after_fade(area: Area, cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FADE).await;
        cx.update(|cx| open(Instant::now(), area, cx));
    })
    .detach();
}

pub fn open(triggered: Instant, area: Area, cx: &mut App) {
    if is_open(cx) {
        return;
    }
    let opening = cx.spawn(async move |cx| {
        if let Err(error) = capture_and_show(triggered, area, cx).await {
            tracing::error!("Could not open the overlay: {error:#}");
            cx.update(close);
        }
    });
    cx.global_mut::<Overlay>().opening = opening;
}

pub fn close(cx: &mut App) {
    let overlay = cx.global_mut::<Overlay>();
    overlay.opening = Task::ready(());
    let windows = std::mem::take(&mut overlay.windows);
    cx.defer(move |cx| {
        for window in windows {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    });
}

fn hide_from_capture(cx: &mut App) {
    for window in cx.global::<Overlay>().windows.clone() {
        let _ = window.update(cx, |_, window, _| platform::hide_from_capture(window));
    }
}

async fn capture_and_show(triggered: Instant, area: Area, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let displays: Vec<_> = cx.update(|cx| {
        let displays = cx.displays().into_iter();
        displays.filter(|d| !platform::is_mirror(d.id())).collect()
    });

    let captures: Vec<_> = (0..displays.len())
        .map(|index| {
            cx.background_spawn(async move {
                if !capture::has_permission() {
                    return Err(Problem::Permission);
                }
                capture::capture_fullscreen(index)
                    .map(picture::to_gpui)
                    .map_err(|error| {
                        tracing::error!("Could not capture display {index}: {error}");
                        Problem::Failed
                    })
            })
        })
        .collect();
    let config = cx.background_spawn(async { load_settings() });
    let mut contents = Vec::new();
    for capture in captures {
        contents.push(capture.await);
    }
    let config = config.await;
    eprintln!("[timing] captures done: {:.1} ms", ms(triggered));

    let session = {
        let config = config.clone();
        cx.new(|_| Session::new(config, area))
    };
    let mut windows = Vec::new();
    for (index, (display, content)) in displays.iter().zip(contents).enumerate() {
        let options = window_options(display, content.is_err());
        let size = display.bounds().size;
        let window: AnyWindowHandle = match content {
            Ok(image) => {
                let screen = Screen::new(image, size, index);
                let session = session.clone();
                cx.update(|cx| {
                    cx.open_window(options, move |window, cx| {
                        screen::log_first_frame(triggered, window);
                        cx.new(|cx| ScreenView::new(screen, session, window, cx))
                    })
                })
                .await?
                .into()
            }
            Err(problem) => {
                let config = config.clone();
                cx.update(|cx| {
                    cx.open_window(options, move |window, cx| {
                        cx.new(|cx| MessageView::new(problem, config, window, cx))
                    })
                })
                .await?
                .into()
            }
        };
        cx.update(|cx| cx.global_mut::<Overlay>().windows.push(window));
        platform::cover_display_outside_app_update(cx, window, size);
        windows.push(window);
    }

    cx.update(|cx| {
        windows.sort_by_key(|window| {
            window
                .update(cx, |_, window, _| {
                    Bounds::new(gpui::Point::default(), window.viewport_size())
                        .contains(&window.mouse_position())
                })
                .unwrap_or(false)
        });
        for window in &windows {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
        if let Some(screen) = windows
            .last()
            .and_then(AnyWindowHandle::downcast::<ScreenView>)
        {
            let _ = screen.update(cx, |screen, _, cx| match area {
                Area::Display => screen.select_all(cx),
                Area::Choose | Area::Record => screen.select_last(cx),
            });
        }
    });
    eprintln!("[timing] windows open: {:.1} ms", ms(triggered));
    cx.update(selftest::start);
    Ok(())
}

fn window_options(display: &Rc<dyn PlatformDisplay>, see_through: bool) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(display.bounds())),
        display_id: Some(display.id()),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        focus: false,
        show: false,
        inactive_frame_interval: None,
        window_background: if see_through {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        },
        ..Default::default()
    }
}
