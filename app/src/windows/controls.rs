use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Render, Role,
    SharedString, Stateful, Window, deferred, div, prelude::*, px, relative,
};
use gpui_kit::base::A11yDisabledExt;
use gpui_kit::base::input::{Input, InputAccessibility, InputEditorStyle, InputState};

use super::look;
use crate::look::{HEIGHT, Look, RADIUS, icon};

const CHEVRON: &[u8] = include_bytes!("../../assets/icons/chevron-down.svg");

pub fn cell(id: impl Into<SharedString>, look: Look) -> Stateful<Div> {
    let id = id.into();
    div()
        .id(id.clone())
        .role(Role::Button)
        .aria_label(id)
        .min_h(HEIGHT)
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .whitespace_nowrap()
        .text_color(look.muted)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    Plain,
    Selected,
    Solid,
}

pub fn enabled(cell: Stateful<Div>, fill: Fill, look: Look) -> Stateful<Div> {
    let cell = cell
        .tab_index(0)
        .focus_visible(|style| style.shadow(look.focus_ring()));
    match fill {
        Fill::Plain => cell.hover(|style| style.bg(look.hover).text_color(look.text)),
        Fill::Selected => cell.bg(look.selected).text_color(look.text),
        Fill::Solid => cell
            .bg(look.solid)
            .text_color(look.on_solid)
            .font_weight(FontWeight::MEDIUM)
            .hover(|style| style.opacity(0.9)),
    }
}

pub fn fill(selected: bool) -> Fill {
    if selected {
        Fill::Selected
    } else {
        Fill::Plain
    }
}

pub fn disabled(cell: Stateful<Div>) -> impl IntoElement {
    cell.opacity(0.4).a11y_disabled(true)
}

pub fn field(state: &Entity<InputState>, label: &'static str, look: Look, cx: &mut App) -> Div {
    state.update(cx, |state, _| {
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label.into())),
        );
        state.set_editor_style(InputEditorStyle {
            foreground: look.text,
            caret: look.text,
            muted_foreground: look.muted,
            selection: look.focus.opacity(0.25),
            ..Default::default()
        });
    });
    div()
        .flex_1()
        .min_w_0()
        .h(HEIGHT)
        .px(px(12.))
        .flex()
        .items_center()
        .child(Input::new(state))
}

pub struct Dropdown {
    label: &'static str,
    options: &'static [&'static str],
    selected: usize,
    marked: usize,
    open: bool,
    focus: FocusHandle,
}

pub struct Picked(pub usize);

impl EventEmitter<Picked> for Dropdown {}

impl Dropdown {
    pub fn new(
        label: &'static str,
        options: &'static [&'static str],
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            label,
            options,
            selected: 0,
            marked: 0,
            open: false,
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    pub fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        self.open = false;
        if self.selected != index {
            self.selected = index;
            cx.emit(Picked(index));
        }
        cx.notify();
    }

    fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        self.marked = self.selected;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.options.len() - 1;
        match event.keystroke.key.as_str() {
            "enter" | "space" if self.open => self.pick(self.marked, cx),
            "enter" | "space" | "down" | "up" if !self.open => self.set_open(true, cx),
            "down" => self.marked = (self.marked + 1).min(last),
            "up" => self.marked = self.marked.saturating_sub(1),
            "home" if self.open => self.marked = 0,
            "end" if self.open => self.marked = last,
            "escape" if self.open => self.set_open(false, cx),
            "tab" => return self.set_open(false, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for Dropdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(window, cx);
        let list = self.open.then(|| {
            let options = self.options.iter().enumerate().map(|(index, name)| {
                enabled(cell(*name, look), fill(index == self.marked), look)
                    .role(Role::ListBoxOption)
                    .aria_selected(index == self.selected)
                    .tab_stop(false)
                    .justify_start()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.focus.focus(window, cx);
                        view.pick(index, cx);
                    }))
                    .child(*name)
            });
            deferred(
                div()
                    .id("options")
                    .role(Role::ListBox)
                    .absolute()
                    .top(relative(1.))
                    .right_0()
                    .min_w_full()
                    .occlude()
                    .rounded(RADIUS)
                    .overflow_hidden()
                    .bg(look.surface)
                    .shadow(look.window_shadow())
                    .children(options)
                    .on_mouse_down_out(cx.listener(|view, _, _, cx| view.set_open(false, cx))),
            )
        });
        let button = enabled(cell(self.label, look), fill(self.open), look)
            .role(Role::ComboBox)
            .aria_expanded(self.open)
            .aria_value(self.options[self.selected])
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_click(cx.listener(|view, _, _, cx| view.set_open(!view.open, cx)))
            .child(self.options[self.selected])
            .child(icon(CHEVRON).text_color(look.muted));
        div().relative().flex_none().child(button).children(list)
    }
}
