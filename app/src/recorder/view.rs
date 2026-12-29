use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, Context, Div, Entity, MouseButton, Pixels, Render, Role,
    Stateful, Window, WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowKind,
    WindowOptions, div, prelude::*, px, rgba,
};

use super::{Place, Recorder, Status, current, time};
use crate::look::{FONT, HEIGHT, Look, RADIUS, icon, spinner};
use crate::platform;
use crate::windows::controls::{Fill, cell, enabled};
use crate::windows::look;

const TIME: Pixels = px(96.);
const PAUSE_CELL: Pixels = px(98.);
const STOP_CELL: Pixels = px(74.);
pub const WIDTH: Pixels = px(96. + 98. + 74. + 2.);
pub const TALL: Pixels = px(34.);
const AROUND: Pixels = px(2.);

const PAUSE: &[u8] = include_bytes!("../../assets/icons/pause.svg");
const RESUME: &[u8] = include_bytes!("../../assets/icons/resume.svg");

pub async fn open(place: Place, cx: &mut AsyncApp) {
    let recorder = cx.update(|cx| current(cx));
    let watched = recorder.clone();
    let bar = cx.update(|cx| {
        cx.open_window(options(place, place.bar), move |_, cx| {
            cx.new(|cx| BarView::new(watched, cx))
        })
    });
    keep(bar.await.map(Into::into), place.bar, false, &recorder, cx);
    let Some(area) = place.line else { return };
    let around = area.dilate(AROUND);
    let watched = recorder.clone();
    let line = cx.update(|cx| {
        cx.open_window(options(place, around), move |_, cx| {
            cx.new(|cx| LineView::new(watched, cx))
        })
    });
    keep(line.await.map(Into::into), around, true, &recorder, cx);
}

fn keep(
    opened: anyhow::Result<AnyWindowHandle>,
    bounds: Bounds<Pixels>,
    clicks_pass: bool,
    recorder: &Entity<Recorder>,
    cx: &mut AsyncApp,
) {
    let window = match opened {
        Ok(window) => window,
        Err(error) => return tracing::error!("Could not show the recording bar: {error:#}"),
    };
    let is_over = recorder.update(cx, |recorder, _| {
        recorder.windows.push(window);
        recorder.shown == Status::Idle
    });
    if is_over {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    } else {
        platform::float_outside_app_update(cx, window, bounds, clicks_pass);
    }
}

fn options(place: Place, bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: Some(place.display_id),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        focus: false,
        show: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

struct BarView {
    recorder: Entity<Recorder>,
}

impl BarView {
    fn new(recorder: Entity<Recorder>, cx: &mut Context<Self>) -> Self {
        cx.observe(&recorder, |_, _, cx| cx.notify()).detach();
        Self { recorder }
    }

    fn button(
        &self,
        name: &'static str,
        width: Pixels,
        look: Look,
        act: fn(&mut Recorder, &mut Context<Recorder>),
    ) -> Stateful<Div> {
        let recorder = self.recorder.clone();
        enabled(cell(name, look), Fill::Plain, look)
            .w(width)
            .border_l_1()
            .border_color(look.line)
            .text_color(look.text)
            .on_click(move |_, _, cx| recorder.update(cx, act))
    }
}

impl Render for BarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(window, cx);
        let status = self.recorder.read(cx).shown;
        let (seconds, paused) = match status {
            Status::Recording(seconds) => (Some(seconds), false),
            Status::Paused(seconds) => (Some(seconds), true),
            Status::Saving | Status::Idle => (None, false),
        };
        let bar = div()
            .id("recording")
            .role(Role::Toolbar)
            .aria_label("Recording")
            .size_full()
            .flex()
            .rounded(RADIUS)
            .border_1()
            .border_color(look.edge)
            .bg(look.surface)
            .font_family(FONT)
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(look.text);
        let Some(seconds) = seconds else {
            return bar
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .text_color(look.muted)
                .child(spinner(look.muted))
                .child("Saving the recording");
        };
        let dot = div().size(px(8.)).flex_none().rounded_full().map(|dot| {
            if paused {
                dot.border_2().border_color(look.warn)
            } else {
                dot.bg(look.bad)
            }
        });
        let (name, picture) = if paused {
            ("Resume", RESUME)
        } else {
            ("Pause", PAUSE)
        };
        let square = div()
            .size(px(10.))
            .flex_none()
            .rounded(px(2.))
            .bg(look.text);
        bar.child(
            div()
                .id("time")
                .w(TIME)
                .h(HEIGHT)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .cursor_grab()
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                .child(dot)
                .child(time(seconds)),
        )
        .child(
            self.button(name, PAUSE_CELL, look, Recorder::toggle_pause)
                .child(icon(picture).text_color(look.text))
                .child(name),
        )
        .child(
            self.button("Stop", STOP_CELL, look, Recorder::stop)
                .child(square)
                .child("Stop"),
        )
    }
}

struct LineView {
    recorder: Entity<Recorder>,
}

impl LineView {
    fn new(recorder: Entity<Recorder>, cx: &mut Context<Self>) -> Self {
        cx.observe(&recorder, |_, _, cx| cx.notify()).detach();
        Self { recorder }
    }
}

impl Render for LineView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = div().size_full().rounded(px(2.)).border_1();
        match self.recorder.read(cx).shown {
            Status::Recording(_) => line.border_color(rgba(0xff46_46cc)),
            Status::Paused(_) => line.border_dashed().border_color(rgba(0xa352_00ff)),
            Status::Saving | Status::Idle => div(),
        }
    }
}
