use gpui::{
    AnyElement, Bounds, Context, Div, Pixels, Role, Size, Stateful, div, point, prelude::*, px,
    size,
};
use gpui_kit::base::A11yDisabledExt;

use super::bar::panel;
use super::screen::ScreenView;
use super::shortcuts::Command;
use crate::look::{HEIGHT, Look, MONO, RADIUS, icon, spinner};
use crate::windows::controls::{Fill, cell, enabled};

const HINT: Pixels = px(162.);
const SIZE: Pixels = px(110.);
const WHOLE: Pixels = px(106.);
const RECORD: Pixels = px(88.);
const CLOSE: Pixels = px(32.);

const CANCEL: &[u8] = include_bytes!("../../assets/icons/x.svg");

pub const WIDTH: Pixels = px(110. + 106. + 88. + 32.);

pub fn centered(screen: Size<Pixels>) -> Bounds<Pixels> {
    let size = size(HINT + WHOLE + CLOSE, HEIGHT);
    let at = point(
        (screen.width - size.width) / 2.,
        (screen.height - size.height) / 2.,
    );
    Bounds::new(at, size)
}

pub struct RecordBar {
    pub bounds: Bounds<Pixels>,
    pub look: Look,
    pub pixels: Option<Size<usize>>,
    pub starting: bool,
}

impl RecordBar {
    pub fn render(&self, cx: &mut Context<ScreenView>) -> AnyElement {
        let look = self.look;
        let label = |width: Pixels| {
            div()
                .w(width)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .text_color(look.muted)
                .whitespace_nowrap()
        };
        let first = match self.pixels {
            None => label(HINT).child("Drag to choose an area"),
            Some(size) => label(SIZE)
                .font_family(MONO)
                .text_size(px(12.))
                .child(format!("{} × {}", size.width, size.height)),
        };
        let whole = self
            .button("Whole screen", Command::WholeScreen, Fill::Plain, cx)
            .w(WHOLE)
            .border_l_1()
            .border_color(look.line)
            .child("Whole screen");
        let whole = self.ready(whole);
        let record = self.pixels.map(|_| {
            let dot = div().size(px(8.)).flex_none().rounded_full().bg(look.bad);
            let cell = self
                .button("Record", Command::Record, Fill::Solid, cx)
                .w(RECORD)
                .map(|cell| {
                    if self.starting {
                        cell.aria_label("Starting").child(spinner(look.on_solid))
                    } else {
                        cell.child(dot)
                    }
                })
                .child("Record");
            self.ready(cell)
        });
        let close = self
            .button("Cancel", Command::Cancel, Fill::Plain, cx)
            .w(CLOSE)
            .px(px(0.))
            .rounded_r(RADIUS)
            .child(icon(CANCEL).text_color(look.text));
        let close = self.ready(close);
        let can_move = self.pixels.is_some();
        panel("record-bar", self.bounds.origin, look)
            .role(Role::Toolbar)
            .aria_label("Record the screen")
            .flex()
            .h(HEIGHT)
            .child(first)
            .child(whole)
            .children(record)
            .child(close)
            .capture_any_mouse_down(cx.listener(move |view, event, window, cx| {
                if can_move {
                    view.grab_bar(event, window, cx);
                } else {
                    window.prevent_default();
                }
            }))
            .into_any_element()
    }

    fn button(
        &self,
        name: &'static str,
        command: Command,
        fill: Fill,
        cx: &mut Context<ScreenView>,
    ) -> Stateful<Div> {
        let look = self.look;
        let cell = cell(name, look).text_color(look.text);
        if !self.starting {
            return enabled(cell, fill, look)
                .on_click(cx.listener(move |view, _, window, cx| view.click(command, window, cx)));
        }
        if fill == Fill::Solid {
            cell.bg(look.solid).text_color(look.on_solid)
        } else {
            cell.opacity(0.4)
        }
    }

    fn ready(&self, cell: Stateful<Div>) -> AnyElement {
        if self.starting {
            cell.a11y_disabled(true).into_any_element()
        } else {
            cell.into_any_element()
        }
    }
}
