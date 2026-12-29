use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Context, Entity, FocusHandle, FollowMode, KeyDownEvent, ListAlignment, ListState, Render, Role,
    Task, Window, div, list, prelude::*, px,
};
use gpui_kit::base::input::{InputEvent, InputState};
use tracing::Level;

use super::form::frame;
use crate::logs::{Line, Log, Logs};
use crate::look::{HEIGHT, MONO};
use crate::windows::controls::{Dropdown, Fill, Picked, cell, enabled, field};
use crate::windows::look;

const LEVELS: &[&str] = &["All", "Info and up", "Warnings and up", "Errors"];
const DETAIL: [Level; 4] = [Level::TRACE, Level::INFO, Level::WARN, Level::ERROR];
const REVEAL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else {
    "Show in Explorer"
};
const AT_MOST_EVERY: Duration = Duration::from_millis(100);

pub struct LogView {
    log: Arc<Log>,
    filter: Entity<InputState>,
    levels: Entity<Dropdown>,
    level: Level,
    lines: Vec<Arc<Line>>,
    list: ListState,
    focus: FocusHandle,
    _watch: Task<()>,
}

impl LogView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let log = cx.global::<Logs>().0.clone();
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        cx.subscribe(&filter, |view, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.filter_again(cx);
            }
        })
        .detach();
        let levels = cx.new(|cx| Dropdown::new("Level", LEVELS, cx));
        cx.subscribe(&levels, |view, _, Picked(index), cx| {
            view.level = DETAIL[*index];
            view.filter_again(cx);
        })
        .detach();
        let changes = log.changes.clone();
        let watch = cx.spawn(async move |view, cx| {
            while changes.recv().await.is_ok() {
                if view.update(cx, Self::refresh).is_err() {
                    return;
                }
                cx.background_executor().timer(AT_MOST_EVERY).await;
            }
        });
        let mut view = Self {
            log,
            filter,
            levels,
            level: DETAIL[0],
            lines: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            focus: cx.focus_handle().tab_stop(true),
            _watch: watch,
        };
        view.filter_again(cx);
        view
    }

    fn filter_again(&mut self, cx: &mut Context<Self>) {
        self.lines.clear();
        self.list.reset(0);
        self.refresh(cx);
        self.list.set_follow_mode(FollowMode::Tail);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let wanted = self.filter.read(cx).value().trim().to_lowercase();
        let mut lines = self.log.recent();
        lines.retain(|line| line.level <= self.level && line.text.to_lowercase().contains(&wanted));
        let old = self.lines.len();
        let gone = lines.first().map_or(old, |first| {
            let kept = self.lines.iter().position(|line| Arc::ptr_eq(line, first));
            kept.unwrap_or(old)
        });
        self.list.splice(0..gone, 0);
        let kept = old - gone;
        self.list.splice(kept..kept, lines.len() - kept);
        self.lines = lines;
        cx.notify();
    }

    #[cfg(test)]
    pub fn shown(&self) -> usize {
        assert_eq!(self.lines.len(), self.list.item_count());
        self.lines.len()
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let page = self.list.viewport_bounds().size.height;
        match event.keystroke.key.as_str() {
            "up" => self.list.scroll_by(px(-20.)),
            "down" => self.list.scroll_by(px(20.)),
            "pageup" => self.list.scroll_by(-page),
            "pagedown" => self.list.scroll_by(page),
            "home" => self.list.scroll_by(-self.list.max_offset_for_scrollbar().y),
            "end" => self.list.scroll_to_end(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for LogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(window, cx);
        let lines = self.lines.clone();
        let list = list(self.list.clone(), move |index, _, _| {
            let line = &lines[index];
            let color = match line.level {
                Level::ERROR => look.bad,
                Level::WARN => look.warn,
                Level::INFO => look.text,
                _ => look.muted,
            };
            div()
                .px(px(12.))
                .text_color(color)
                .child(line.text.clone())
                .into_any_element()
        });
        let line = |cell: gpui::Stateful<gpui::Div>| cell.border_l_1().border_color(look.border);
        frame(look)
            .child(
                div()
                    .flex()
                    .h(HEIGHT)
                    .border_b_1()
                    .border_color(look.border)
                    .child(field(&self.filter, "Filter", look, cx))
                    .child(
                        div()
                            .border_l_1()
                            .border_color(look.border)
                            .child(self.levels.clone()),
                    )
                    .child(
                        line(enabled(cell(REVEAL, look), Fill::Plain, look))
                            .on_click(cx.listener(|view, _, _, cx| cx.reveal_path(&view.log.path)))
                            .child(REVEAL),
                    )
                    .child(
                        line(enabled(cell("Clear", look), Fill::Plain, look))
                            .rounded_tr(px(3.))
                            .on_click(cx.listener(|view, _, _, _| view.log.clear()))
                            .child("Clear"),
                    ),
            )
            .child(
                div()
                    .id("lines")
                    .role(Role::Log)
                    .aria_label("Log")
                    .h(px(340.))
                    .py(px(10.))
                    .rounded_b(px(3.))
                    .bg(look.under)
                    .font_family(MONO)
                    .text_size(px(12.))
                    .track_focus(&self.focus)
                    .focus_visible(|style| style.shadow(look.focus_ring()))
                    .on_key_down(cx.listener(Self::key))
                    .child(list.size_full()),
            )
    }
}
