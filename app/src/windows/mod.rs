pub mod controls;
mod history;
mod preferences;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyView, AnyWindowHandle, App, AppContext, Context, Entity, FocusHandle, FontWeight, Global,
    KeyDownEvent, Pixels, Render, Size, TitlebarOptions, Window, WindowBounds, WindowControlArea,
    WindowOptions, div, point, prelude::*, px, size,
};
use snapforge_storage::config::AppConfig;

use crate::look::{FONT, HEIGHT, Look};
use crate::overlay::message::next_control;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    History,
    Preferences,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Kind::History => "History",
            Kind::Preferences => "Preferences",
        }
    }

    fn size(self) -> Size<Pixels> {
        match self {
            Kind::History => size(px(960.), px(640.)),
            Kind::Preferences => size(px(620.), px(580.)),
        }
    }

    fn frame(self, window: &mut Window, cx: &mut Context<Frame>) -> Frame {
        match self {
            Kind::History => {
                let content = cx.new(|cx| history::History::new(window, cx));
                Frame::new(self, content, window, cx)
            }
            Kind::Preferences => {
                let content = cx.new(|cx| preferences::Preferences::new(window, cx));
                Frame::new(self, content, window, cx)
            }
        }
    }
}

pub trait Content: Render {
    fn may_close(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        true
    }
}

pub struct Theme(pub AppConfig);

impl Global for Theme {}

#[derive(Default)]
struct Open(HashMap<Kind, Option<AnyWindowHandle>>);

impl Global for Open {}

pub fn init(cx: &mut App) {
    cx.set_global(Open::default());
    cx.set_global(Theme(load_settings()));
}

pub fn look(window: &Window, cx: &App) -> Look {
    Look::new(&cx.global::<Theme>().0, window)
}

pub fn load_settings() -> AppConfig {
    AppConfig::load().unwrap_or_else(|error| {
        tracing::error!("Could not read the settings: {error}");
        AppConfig::default()
    })
}

pub fn save_changes(before: &AppConfig, after: &AppConfig) {
    if let Err(error) = preferences::write(&AppConfig::config_path(), before, after) {
        tracing::warn!("Could not save the settings: {error}");
    }
}

pub fn may_quit(cx: &mut App) -> bool {
    let open: Vec<_> = cx.global::<Open>().0.values().flatten().copied().collect();
    let frames = open.iter().filter_map(AnyWindowHandle::downcast::<Frame>);
    let mut may_quit = true;
    for frame in frames {
        let closes = frame.update(cx, |frame, window, cx| {
            let closes = (frame.may_close)(window, cx);
            if !closes {
                cx.activate(true);
                window.activate_window();
            }
            closes
        });
        may_quit &= closes.unwrap_or(true);
    }
    may_quit
}

pub fn show(kind: Kind, cx: &mut App) {
    cx.activate(true);
    match cx.global::<Open>().0.get(&kind).copied() {
        Some(None) => return,
        Some(Some(open)) => {
            let shown = open.update(cx, |_, window, _| window.activate_window());
            if shown.is_ok() {
                return;
            }
        }
        None => {}
    }
    cx.global_mut::<Open>().0.insert(kind, None);
    cx.set_global(Theme(load_settings()));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, kind.size(), cx)),
        window_min_size: Some(size(px(560.), px(400.))),
        titlebar: Some(TitlebarOptions {
            title: Some(kind.title().into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(point(px(12.), px(10.))),
        }),
        ..WindowOptions::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        cx.new(|cx| kind.frame(window, cx))
    });
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            let open = &mut cx.global_mut::<Open>().0;
            match opened {
                Ok(window) => {
                    open.insert(kind, Some(window.into()));
                }
                Err(error) => {
                    open.remove(&kind);
                    tracing::error!("Could not open {}: {error:#}", kind.title());
                }
            }
        });
    })
    .detach();
}

type MayClose = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

struct Frame {
    kind: Kind,
    content: AnyView,
    may_close: MayClose,
    focus: FocusHandle,
}

impl Frame {
    fn new<C: Content>(
        kind: Kind,
        content: Entity<C>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let asked = content.clone();
        let may_close: MayClose = Rc::new(move |window, cx| {
            asked.update(cx, |content, cx| content.may_close(window, cx))
        });
        let ask = may_close.clone();
        window.on_window_should_close(cx, move |window, cx| ask(window, cx));
        cx.observe_window_appearance(window, |_, window, _| window.refresh())
            .detach();
        cx.observe_global_in::<Theme>(window, |_, window, _| window.refresh())
            .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.on_focus_lost(window, |view, window, cx| view.focus.focus(window, cx))
            .detach();
        Self {
            kind,
            content: content.into(),
            may_close,
            focus,
        }
    }
}

impl Render for Frame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(window, cx);
        let may_close = self.may_close.clone();
        let title = cfg!(target_os = "macos").then(|| {
            div()
                .h(HEIGHT)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .border_b_1()
                .border_color(look.line)
                .font_weight(FontWeight::MEDIUM)
                .window_control_area(WindowControlArea::Drag)
                .child(self.kind.title())
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(look.surface)
            .text_color(look.text)
            .font_family(FONT)
            .text_size(px(13.))
            .line_height(px(20.))
            .track_focus(&self.focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "tab" {
                    next_control(event, window, cx);
                } else if key.key == "w" && key.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    if may_close(window, cx) {
                        window.remove_window();
                    }
                }
            })
            .children(title)
            .child(div().flex_1().min_h_0().child(self.content.clone()))
    }
}
