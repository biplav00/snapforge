use std::time::Duration;

use gpui::{App, point, px};

use super::screen::ScreenView;

pub fn start(cx: &mut App) {
    if let Some(ms) = std::env::var("SNAPFORGE_TEST_CLOSE_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
    {
        cx.spawn(async move |cx| {
            let timer = cx.background_executor().timer(Duration::from_millis(ms));
            timer.await;
            cx.update(super::close);
        })
        .detach();
    }
    if std::env::var_os("SNAPFORGE_TEST_DRAG").is_some()
        && let Some(window) = cx.global::<super::Overlay>().windows.last()
        && let Some(window) = window.downcast::<ScreenView>()
    {
        let drags = [
            ((0.1, 0.1), (0.9, 0.9)),
            ((0.3, 0.3), (0.4, 0.35)),
            ((0.12, 0.12), (0.88, 0.88)),
        ];
        let _ = window.update(cx, |_, window, cx| {
            step(cx.entity(), drags.into(), 0, window)
        });
    }
}

type Drags = std::collections::VecDeque<((f32, f32), (f32, f32))>;

fn step(view: gpui::Entity<ScreenView>, mut drags: Drags, frame: u16, window: &gpui::Window) {
    const FRAMES: u16 = 90;
    window.on_next_frame(move |window, cx| {
        let Some(&(from, to)) = drags.front() else {
            return;
        };
        let next = view.update(cx, |view, cx| {
            let share = f32::from(frame) / f32::from(FRAMES);
            let size = view.size();
            let at = point(
                px(size.width.as_f32() * (from.0 + (to.0 - from.0) * share)),
                px(size.height.as_f32() * (from.1 + (to.1 - from.1) * share)),
            );
            match frame {
                0 => view.press(at, window, cx),
                FRAMES => view.release(at, cx),
                _ => view.move_to(at, cx),
            }
            if frame == FRAMES {
                drags.pop_front();
                0
            } else {
                frame + 1
            }
        });
        step(view, drags, next, window);
    });
}
