use std::time::{Duration, Instant};

use gpui::{
    App, ClickEvent, Context, FocusHandle, FontWeight, KeyDownEvent, Render, Role, Window, black,
    div, prelude::*, px, rgb, white,
};
use snapforge_capture::capture;

#[derive(Debug, Clone, Copy)]
pub enum Problem {
    Permission,
    Failed,
}

pub struct MessageView {
    problem: Problem,
    focus: FocusHandle,
}

impl MessageView {
    pub fn new(problem: Problem, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { problem, focus }
    }

    fn fix(&self, cx: &mut App) {
        super::close(cx);
        match self.problem {
            Problem::Permission => {
                capture::request_permission();
                cx.open_url(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
                );
            }
            Problem::Failed => cx
                .spawn(async move |cx| {
                    let gone = Duration::from_millis(150);
                    cx.background_executor().timer(gone).await;
                    cx.update(|cx| super::open(Instant::now(), cx));
                })
                .detach(),
        }
    }
}

impl Render for MessageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, text, fix) = match self.problem {
            Problem::Permission => (
                "Snapforge can’t see your screen yet",
                "Turn on Snapforge in System Settings → Privacy & Security → Screen Recording, then try again.",
                "Open System Settings",
            ),
            Problem::Failed => (
                "The capture didn’t work",
                "Nothing was saved. Try again. If it keeps happening, the Logs tab shows the reason.",
                "Try again",
            ),
        };
        let button = |label: &'static str| {
            div()
                .id(label)
                .role(Role::Button)
                .aria_label(label)
                .cursor_pointer()
                .px(px(14.))
                .py(px(7.))
                .rounded(px(6.))
                .border_1()
                .child(label)
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.4))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => super::close(cx),
                    "enter" => view.fix(cx),
                    _ => {}
                }
            }))
            .child(
                div()
                    .w(px(400.))
                    .px(px(20.))
                    .py(px(18.))
                    .bg(rgb(0x0013_161c))
                    .border_1()
                    .border_color(rgb(0x003a_4460))
                    .rounded(px(10.))
                    .text_size(px(13.))
                    .text_color(rgb(0x00e8_ecf4))
                    .child(
                        div()
                            .mb(px(6.))
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(div().mb(px(14.)).text_color(rgb(0x008b_95ab)).child(text))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                button(fix)
                                    .bg(rgb(0x0025_63eb))
                                    .border_color(rgb(0x0025_63eb))
                                    .text_color(white())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .on_click(
                                        cx.listener(|view, _: &ClickEvent, _, cx| view.fix(cx)),
                                    ),
                            )
                            .child(
                                button("Close")
                                    .bg(rgb(0x0019_1d26))
                                    .border_color(rgb(0x0026_2d3d))
                                    .on_click(|_, _, cx| super::close(cx)),
                            ),
                    ),
            )
    }
}
