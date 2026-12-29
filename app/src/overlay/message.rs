use std::time::{Duration, Instant};

use gpui::{
    App, ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, Render, Role,
    SharedString, Stateful, Window, black, div, prelude::*, px,
};
use snapforge_capture::capture;
use snapforge_storage::config::AppConfig;

use super::Area;
use crate::look::{FONT, HEIGHT, Look, RADIUS};

#[derive(Debug, Clone, Copy)]
pub enum Problem {
    Permission,
    Failed,
}

pub struct MessageView {
    problem: Problem,
    config: AppConfig,
    focus: FocusHandle,
}

impl MessageView {
    pub fn new(
        problem: Problem,
        config: AppConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        Self {
            problem,
            config,
            focus,
        }
    }

    fn fix(&self, cx: &mut App) {
        super::close(cx);
        match self.problem {
            Problem::Permission => {
                capture::request_permission();
                cx.open_url(if cfg!(windows) {
                    "ms-settings:privacy-graphicscaptureprogrammatic"
                } else {
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
                });
            }
            Problem::Failed => cx
                .spawn(async move |cx| {
                    let gone = Duration::from_millis(150);
                    cx.background_executor().timer(gone).await;
                    cx.update(|cx| super::open(Instant::now(), Area::Choose, cx));
                })
                .detach(),
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => super::close(cx),
            "enter" if self.focus.is_focused(window) => self.fix(cx),
            "tab" => next_control(event, window, cx),
            _ => {}
        }
    }
}

impl Render for MessageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::new(&self.config, window);
        let (title, text, fix) = match self.problem {
            Problem::Permission if cfg!(windows) => (
                "Windows blocked the capture",
                "Screen capture is turned off for apps on this PC. Turn it on in Settings, then try again.",
                "Open Settings",
            ),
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
        let shade = black().opacity(0.4);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(shade)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(card(
                look,
                title,
                text,
                button("Close", look).on_click(|_, _, cx| super::close(cx)),
                solid_button(fix, look)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.fix(cx))),
            ))
    }
}

pub fn next_control(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    if event.keystroke.modifiers.shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
}

pub fn card(
    look: Look,
    title: &'static str,
    text: impl Into<SharedString>,
    left: Stateful<Div>,
    right: Stateful<Div>,
) -> Stateful<Div> {
    let text = text.into();
    div()
        .id("message")
        .role(Role::AlertDialog)
        .aria_label(title)
        .aria_description(text.clone())
        .occlude()
        .w(px(400.))
        .rounded(RADIUS)
        .bg(look.surface)
        .shadow(look.window_shadow())
        .font_family(FONT)
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(look.text)
        .child(
            div()
                .px(px(20.))
                .py(px(16.))
                .child(
                    div()
                        .mb(px(4.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(title),
                )
                .child(div().text_color(look.muted).child(text)),
        )
        .child(
            div()
                .flex()
                .border_t_1()
                .border_color(look.line)
                .child(left.rounded_bl(RADIUS))
                .child(right.rounded_br(RADIUS)),
        )
}

pub fn button(label: &'static str, look: Look) -> Stateful<Div> {
    plain_button(label, look).hover(|style| style.bg(look.hover))
}

pub fn solid_button(label: &'static str, look: Look) -> Stateful<Div> {
    plain_button(label, look)
        .bg(look.solid)
        .text_color(look.on_solid)
        .font_weight(FontWeight::MEDIUM)
        .hover(|style| style.opacity(0.9))
}

fn plain_button(label: &'static str, look: Look) -> Stateful<Div> {
    div()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .focus_visible(|style| style.shadow(look.focus_ring()))
        .flex_1()
        .h(HEIGHT)
        .flex()
        .items_center()
        .justify_center()
        .child(label)
}
