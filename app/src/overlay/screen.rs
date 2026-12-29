use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, BorderStyle, Bounds, ClipboardItem, ContentMask, Context, Corners, CursorStyle, Entity,
    FocusHandle, Hitbox, HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, RenderImage, Role, Size, TextRun, Window, black, canvas,
    div, fill, outline, point, prelude::*, px, quad, rgba, size, white,
};
use gpui_kit::base::input::{InputAccessibility, InputEditorStyle, Textarea, TextareaState};
use snapforge_core::{LastRegion, Rect};
use snapforge_draw::{Annotation, Shape};

use super::bar::{self, Bar};
use super::drawing::Drawing;
use super::finish::Goal;
use super::geometry::{self, Handle};
use super::message;
use super::picture::{Layer, color_at, layer};
use super::record_bar::{self, RecordBar};
use super::session::{Screen, Selection, Session, Writing, to_draw};
use super::shortcuts::Command;
use super::timing::{DragTimes, ms};
use super::tools::{self, Pen, TEXT_SIZE, Tool};
use crate::look::{Look, MONO};
use crate::windows::save_changes;
use crate::{notices, recorder};

const LABEL_OFFSET: Point<Pixels> = point(px(28.), px(-12.));
const TEXT_LINE: Pixels = px(TEXT_SIZE * 1.2);
const TEXT_PADDING: Point<Pixels> = point(px(6.), px(2.));
const CARET_ROOM: Pixels = px(14.);
const NARROWEST_TEXT: Pixels = px(130.);
const MOST_LINES: usize = 40;
const CLICK_SLACK: f32 = 4.;

enum Drag {
    Select {
        start: Point<Pixels>,
        region: Bounds<Pixels>,
    },
    Resize(Handle),
    Draw(Annotation),
    Bar {
        pressed: Point<Pixels>,
        before: Point<Pixels>,
        moved: bool,
    },
}

pub struct ScreenView {
    screen: Screen,
    session: Entity<Session>,
    focus: FocusHandle,
    drag: Option<Drag>,
    pointer: Option<Point<Pixels>>,
    cursor: CursorStyle,
    times: DragTimes,
    typing: bool,
}

pub fn log_first_frame(triggered: Instant, window: &Window) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |_, _| {
            eprintln!(
                "[timing] first frame handed to the system: {:.1} ms",
                ms(triggered)
            );
        });
    });
}

impl ScreenView {
    pub fn new(
        screen: Screen,
        session: Entity<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_in(&session, window, |view, session, window, cx| {
            if view.typing && session.read(cx).writing.is_none() {
                view.typing = false;
                view.focus.focus(window, cx);
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        Self {
            screen,
            session,
            focus,
            drag: None,
            pointer: None,
            cursor: CursorStyle::Crosshair,
            times: DragTimes::default(),
            typing: false,
        }
    }

    pub fn size(&self) -> Size<Pixels> {
        self.screen.size
    }

    fn selection<'a>(&self, cx: &'a App) -> Option<&'a Selection> {
        let selection = self.session.read(cx).selection.as_ref();
        selection.filter(|s| s.screen.image.id == self.screen.image.id)
    }

    fn change<R>(&self, cx: &mut App, change: impl FnOnce(&mut Session, &App) -> R) -> R {
        self.session.update(cx, |session, cx| {
            cx.notify();
            change(session, cx)
        })
    }

    fn select(&self, region: Bounds<Pixels>, cx: &mut App) {
        let screen = self.screen.clone();
        self.change(cx, |session, _| {
            session.selection = Some(Selection {
                screen,
                region,
                drawing: Drawing::default(),
            });
        });
    }

    pub fn select_all(&self, cx: &mut App) {
        self.select(Bounds::new(Point::default(), self.screen.size), cx);
    }

    pub fn press(&mut self, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        let session = self.session.read(cx);
        if session.busy.is_some() || session.failure.is_some() {
            return;
        }
        if session.style_open {
            return self.close_style(window, cx);
        }
        if session.writing.is_some() {
            return self.finish_text(cx);
        }
        self.focus.focus(window, cx);
        let session = self.session.read(cx);
        let at = geometry::on_screen(pointer, self.screen.size, self.screen.scale);
        let start_over = session.selection.is_none();
        let has_drawing = session
            .selection
            .as_ref()
            .is_some_and(|s| !s.drawing.items().is_empty());
        let region = self.selection(cx).map(|s| s.region);

        self.times = DragTimes::default();
        if start_over {
            self.drag = Some(Drag::Select {
                start: at,
                region: geometry::region_between(at, at),
            });
        } else if let Some(handle) = region.and_then(|r| geometry::handle_at(r, pointer)) {
            self.drag = Some(Drag::Resize(handle));
        } else if region.is_some_and(|r| r.contains(&at)) {
            if !session.records {
                self.use_tool(at, window, cx);
            }
        } else if !has_drawing {
            super::close(cx);
        }
        cx.notify();
    }

    fn use_tool(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let pen = *cx.global::<Pen>();
        let to = to_draw(at);
        let Some(selection) = self.selection(cx) else {
            return;
        };
        match pen.tool {
            Tool::Text => self.start_text(at, None, window, cx),
            Tool::Steps => {
                if let Some(index) = selection.drawing.step_at(to) {
                    let Shape::Step { at, .. } = selection.drawing.items()[index].annotation.shape
                    else {
                        return;
                    };
                    let at = point(px(at.x), px(at.y)) + LABEL_OFFSET;
                    return self.start_text(at, Some(index), window, cx);
                }
                let step = pen.annotation(Shape::Step {
                    at: to,
                    number: selection.drawing.next_step(),
                    label: String::new(),
                });
                self.add(step, cx);
            }
            Tool::ColorPicker => {
                if let Some(color) = color_at(&self.screen.image, at, self.screen.scale) {
                    cx.write_to_clipboard(ClipboardItem::new_string(tools::hex(color)));
                    self.run(Command::Color(color), window, cx);
                }
            }
            tool => {
                self.drag = tool
                    .start(to)
                    .map(|shape| Drag::Draw(pen.annotation(shape)));
            }
        }
    }

    fn add(&self, annotation: Annotation, cx: &mut App) {
        let scale = self.screen.scale;
        self.change(cx, |session, _| {
            if let Some(selection) = &mut session.selection {
                selection.drawing.add(annotation, scale);
            }
        });
    }

    fn start_text(
        &mut self,
        at: Point<Pixels>,
        step: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(selection) = self.selection(cx) else {
            return;
        };
        let label = step.map(|index| &selection.drawing.items()[index].annotation.shape);
        let label = match label {
            Some(Shape::Step { label, .. }) => label.clone(),
            _ => String::new(),
        };
        let (name, placeholder) = text_names(step);
        let room = selection.region;
        let edge = point(px(1.), px(1.)) + TEXT_PADDING;
        let least = room.origin + edge;
        let most = room.bottom_right() - edge - point(NARROWEST_TEXT, TEXT_LINE);
        let at = at.min(&most).max(&least);

        let text = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .submit_on_enter(true)
                .auto_grow(1, MOST_LINES)
                .soft_wrap(false)
                .placeholder(placeholder)
                .default_value(label);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::MultilineTextInput))
                    .with_label(Some(name.into())),
            );
            state.focus(window, cx);
            state.select_all(window, cx);
            state
        });
        cx.observe(&text, |_, _, cx| cx.notify()).detach();
        self.typing = true;
        self.change(cx, |session, _| {
            session.writing = Some(Writing { text, at, step });
        });
    }

    fn finish_text(&self, cx: &mut App) {
        let pen = *cx.global::<Pen>();
        self.change(cx, |session, cx| session.finish_text(pen, cx));
    }

    pub fn grab_bar(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.prevent_default();
        if event.button == MouseButton::Left {
            self.drag = Some(Drag::Bar {
                pressed: event.position,
                before: self.session.read(cx).bar_moved,
                moved: false,
            });
        }
    }

    pub fn move_to(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let at = geometry::on_screen(pointer, self.screen.size, self.screen.scale);
        match &mut self.drag {
            None => {
                let cursor = self.cursor_at(pointer, cx);
                if cursor != self.cursor {
                    self.cursor = cursor;
                    cx.notify();
                }
                return;
            }
            Some(Drag::Select { start, region }) => *region = geometry::region_between(*start, at),
            Some(Drag::Draw(annotation)) => tools::drag_to(&mut annotation.shape, to_draw(at)),
            Some(Drag::Bar {
                pressed,
                before,
                moved,
            }) => {
                let by = pointer - *pressed;
                *moved |= by.magnitude() > f64::from(CLICK_SLACK);
                if *moved {
                    let bar_moved = *before + by;
                    self.change(cx, |session, _| session.bar_moved = bar_moved);
                }
            }
            Some(Drag::Resize(handle)) => {
                let handle = *handle;
                self.change(cx, |session, _| {
                    if let Some(selection) = &mut session.selection {
                        selection.region = geometry::resize(selection.region, handle, at);
                    }
                });
            }
        }
        self.times.moved();
        cx.notify();
    }

    pub fn release(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag.is_none() {
            return;
        }
        self.move_to(pointer, cx);
        let what = match self.drag.take() {
            Some(Drag::Select { region, .. }) => {
                if geometry::is_selection(region) {
                    self.select(region, cx);
                }
                "selecting"
            }
            Some(Drag::Draw(annotation)) => {
                if tools::is_big_enough(&annotation.shape) {
                    self.add(annotation, cx);
                }
                "drawing"
            }
            Some(Drag::Bar { .. }) => "moving the bar",
            _ => "resizing",
        };
        std::mem::take(&mut self.times).report(what);
        self.cursor = self.cursor_at(pointer, cx);
        cx.notify();
    }

    fn cursor_at(&self, pointer: Point<Pixels>, cx: &App) -> CursorStyle {
        if self.session.read(cx).selection.is_none() {
            return CursorStyle::Crosshair;
        }
        let Some(selection) = self.selection(cx) else {
            return CursorStyle::Arrow;
        };
        match geometry::handle_at(selection.region, pointer) {
            Some(handle) => geometry::handle_cursor(handle),
            None if self.session.read(cx).records || !selection.region.contains(&pointer) => {
                CursorStyle::Arrow
            }
            None if cx.global::<Pen>().tool == Tool::Text => CursorStyle::IBeam,
            None => CursorStyle::Crosshair,
        }
    }

    fn hover(&mut self, pointer: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if self.pointer != pointer {
            self.pointer = pointer;
            if cx.global::<Pen>().tool == Tool::ColorPicker {
                cx.notify();
            }
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let session = self.session.read(cx);
        let typing = session.writing.as_ref();
        if typing.is_some_and(|writing| writing.text.read(cx).is_composing()) {
            return;
        }
        if key.key == "escape" && !key.modifiers.modified() {
            return self.step_back(window, cx);
        }
        if typing.is_some() && key.key == "enter" && !key.modifiers.shift {
            cx.stop_propagation();
            return self.finish_text(cx);
        }
        if let Some((goal, _)) = session.failure {
            let retry = retry(goal);
            match key.key.as_str() {
                "enter" if self.focus.is_focused(window) => self.finish(retry, window, cx),
                "tab" => message::next_control(event, window, cx),
                _ => {}
            }
            return;
        }
        let command = session.shortcuts.find(key);
        if session.records {
            let has_area = session.selection.is_some();
            match (key.key.as_str(), command) {
                ("enter", _) if self.focus.is_focused(window) && has_area => {
                    self.run(Command::Record, window, cx);
                }
                ("enter", _) if self.focus.is_focused(window) => {
                    self.run(Command::WholeScreen, window, cx);
                }
                ("tab", _) => message::next_control(event, window, cx),
                (_, Some(Command::Cancel)) => self.step_back(window, cx),
                (_, Some(Command::Quit)) => self.run(Command::Quit, window, cx),
                _ => {}
            }
            return;
        }
        if typing.is_some() {
            let is_chord = key.modifiers.platform || key.modifiers.control;
            let works = matches!(command, Some(Command::Save | Command::Copy | Command::Quit));
            if !is_chord || !works {
                return;
            }
        }
        match command {
            Some(Command::Cancel) => self.step_back(window, cx),
            Some(command) => self.run(command, window, cx),
            None if key.key == "tab" => message::next_control(event, window, cx),
            None => {}
        }
    }

    fn step_back(&self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if session.busy == Some(Goal::Record) {
            return;
        }
        if session.failure.is_some() {
            self.change(cx, |session, _| session.failure = None);
        } else if session.style_open {
            self.close_style(window, cx);
        } else if session.writing.is_some() {
            self.change(cx, |session, _| session.writing = None);
        } else {
            super::close(cx);
        }
    }

    fn close_style(&self, window: &mut Window, cx: &mut App) {
        let was_open = self.change(cx, |session, _| std::mem::take(&mut session.style_open));
        if was_open && self.session.read(cx).writing.is_none() {
            self.focus.focus(window, cx);
        }
    }

    pub fn click(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.drag, Some(Drag::Bar { moved: true, .. })) {
            return;
        }
        self.run(command, window, cx);
    }

    fn run(&self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let drawing = matches!(
            self.drag,
            Some(Drag::Select { .. } | Drag::Resize(_) | Drag::Draw(_))
        );
        if drawing && command != Command::Quit {
            return;
        }
        match command {
            Command::Color(color) => cx.global_mut::<Pen>().color = color,
            Command::Width(width) => cx.global_mut::<Pen>().width = width,
            Command::ToggleStyle => {
                return self.change(cx, |session, _| {
                    session.style_open = !session.style_open;
                });
            }
            Command::Tool(tool) => {
                self.finish_text(cx);
                cx.global_mut::<Pen>().tool = tool;
                self.close_style(window, cx);
            }
            Command::Undo | Command::Redo => {
                if self.session.read(cx).busy.is_some() {
                    return;
                }
                self.finish_text(cx);
                self.close_style(window, cx);
                self.change(cx, |session, _| {
                    if let Some(selection) = &mut session.selection {
                        match command {
                            Command::Undo => selection.drawing.undo(),
                            _ => selection.drawing.redo(),
                        }
                    }
                });
            }
            Command::Copy => self.finish(Goal::Copy, window, cx),
            Command::Save => self.finish(Goal::Save, window, cx),
            Command::Record => self.finish(Goal::Record, window, cx),
            Command::WholeScreen => {
                if self.session.read(cx).busy.is_none() {
                    self.select_all(cx);
                    self.finish(Goal::Record, window, cx);
                }
            }
            Command::Cancel => super::close(cx),
            Command::Quit => cx.quit(),
        }
        cx.notify();
    }

    pub fn select_last(&self, cx: &mut App) {
        let config = &self.session.read(cx).config;
        let Some(last) = config.last_region.filter(|_| config.remember_last_region) else {
            return;
        };
        let last = Bounds::new(
            point(px(last.x as f32), px(last.y as f32)),
            size(px(last.w as f32), px(last.h as f32)),
        );
        let region = last.intersect(&Bounds::new(Point::default(), self.screen.size));
        if region.size.width > px(5.) && region.size.height > px(5.) {
            self.select(region, cx);
        }
    }

    fn remember(&self, cx: &App) {
        let session = self.session.read(cx);
        let Some(region) = session.selection.as_ref().map(|s| s.region) else {
            return;
        };
        if !session.config.remember_last_region || region.size == self.screen.size {
            return;
        }
        let mut config = session.config.clone();
        config.last_region = Some(LastRegion {
            x: region.left().as_f32().round() as i32,
            y: region.top().as_f32().round() as i32,
            w: region.size.width.as_f32().round() as u32,
            h: region.size.height.as_f32().round() as u32,
        });
        let before = session.config.clone();
        cx.background_spawn(async move { save_changes(&before, &config) })
            .detach();
    }

    fn record(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(display) = window.display(cx) else {
            return;
        };
        let Some(region) = self.selection(cx).map(|selection| selection.region) else {
            return;
        };
        let session = self.session.read(cx);
        let screen = self.screen.size;
        let on_display = |bounds: Bounds<Pixels>| bounds + display.bounds().origin;
        let is_whole = region == Bounds::new(Point::default(), screen);
        let bar = if is_whole {
            let free = display.visible_bounds();
            bar::place(
                Bounds::new(Point::default(), free.size),
                free.size,
                session.bar_moved,
                recorder::WIDTH,
            ) + free.origin
        } else {
            on_display(bar::place(
                region,
                screen,
                session.bar_moved,
                recorder::WIDTH,
            ))
        };
        let pixels = geometry::to_pixels(region, self.screen.scale);
        let place = recorder::Place {
            display: self.screen.display,
            display_id: display.id(),
            region: (!is_whole).then_some(Rect {
                x: i32::try_from(pixels.origin.x).unwrap_or(0),
                y: i32::try_from(pixels.origin.y).unwrap_or(0),
                width: pixels.size.width as u32,
                height: pixels.size.height as u32,
            }),
            line: (!is_whole).then(|| on_display(region)),
            bar: Bounds::new(bar.origin, size(recorder::WIDTH, recorder::TALL)),
        };
        let config = session.config.clone();
        self.remember(cx);
        self.change(cx, |session, _| {
            session.busy = Some(Goal::Record);
            session.failure = None;
        });
        let session = self.session.clone();
        let focus = self.focus.clone();
        let here = window.window_handle();
        cx.defer(move |cx| {
            super::hide_from_capture(cx);
            recorder::start(place, &config, cx, move |reason, cx| {
                session.update(cx, |session, cx| {
                    session.busy = None;
                    session.failure = Some((Goal::Record, reason));
                    cx.notify();
                });
                let _ = here.update(cx, |_, window, cx| focus.focus(window, cx));
            });
        });
    }

    fn finish(&self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        let started = Instant::now();
        if self.session.read(cx).busy.is_some() {
            return;
        }
        if goal == Goal::Record {
            return self.record(window, cx);
        }
        self.finish_text(cx);
        self.close_style(window, cx);
        let job = self.change(cx, |session, _| {
            let picture = session.selection.as_ref()?.picture();
            session.busy = Some(goal);
            session.failure = None;
            let config = session.config.clone();
            Some(move || match picture() {
                Some(image) => goal.run(image, &config),
                None => Err("The selection is empty.".into()),
            })
        });
        let Some(job) = job else { return };
        self.remember(cx);
        let done = cx.background_spawn(async move { job() });
        cx.spawn_in(window, async move |view, cx| {
            let done = done.await;
            let _ = view.update_in(cx, |view, window, cx| match done {
                Ok(notice) => {
                    notices::show(&notice, cx);
                    eprintln!("[timing] {goal:?} finished: {:.1} ms", ms(started));
                    super::close(cx);
                }
                Err(reason) => {
                    view.focus.focus(window, cx);
                    view.change(cx, |session, _| {
                        session.busy = None;
                        session.failure = Some((goal, reason));
                    });
                }
            });
        })
        .detach();
    }

    fn bar(&self, look: Look, cx: &App) -> Option<Bar> {
        let selection = self.selection(cx)?;
        let session = self.session.read(cx);
        let hidden = matches!(self.drag, Some(Drag::Select { .. } | Drag::Resize(_)));
        if hidden || session.failure.is_some() || session.records {
            return None;
        }
        Some(Bar {
            bounds: bar::place(
                selection.region,
                self.screen.size,
                session.bar_moved,
                bar::WIDTH,
            ),
            screen: self.screen.size,
            look,
            pen: *cx.global::<Pen>(),
            shortcuts: session.shortcuts.clone(),
            can_undo: selection.drawing.can_undo(),
            can_redo: selection.drawing.can_redo(),
            busy: session.busy,
            style_open: session.style_open,
        })
    }

    pub fn record_bar(&self, look: Look, cx: &App) -> Option<RecordBar> {
        let session = self.session.read(cx);
        let hidden = matches!(self.drag, Some(Drag::Select { .. } | Drag::Resize(_)));
        if hidden || session.failure.is_some() || !session.records {
            return None;
        }
        let area = self.selection(cx).map(|selection| selection.region);
        if area.is_none() && session.selection.is_some() {
            return None;
        }
        let size = self.screen.size;
        Some(RecordBar {
            bounds: match area {
                Some(area) => bar::place(area, size, session.bar_moved, record_bar::WIDTH),
                None => record_bar::centered(size),
            },
            look,
            pixels: area.map(|area| geometry::to_pixels(area, self.screen.scale).size),
            starting: session.busy.is_some(),
        })
    }

    #[cfg(test)]
    pub fn bar_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let look = Look::light();
        self.bar(look, cx).map(|bar| bar.bounds)
    }

    fn text_box(&self, window: &Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
        let selection = self.selection(cx)?;
        let writing = self.session.read(cx).writing.as_ref()?;
        let color = match writing.step {
            Some(index) => {
                let [r, g, b, _] = selection.drawing.items()[index].annotation.color;
                [r, g, b]
            }
            None => cx.global::<Pen>().color,
        };
        let at = writing.at - TEXT_PADDING - point(px(1.), px(1.));
        let state = writing.text.clone();
        let value = state.read(cx).value();
        let shown = if value.is_empty() {
            text_names(writing.step).1
        } else {
            &value
        };
        let run = window.text_style().to_run(0);
        let width = shown.lines().map(|line| {
            let run = TextRun {
                len: line.len(),
                ..run.clone()
            };
            let text = line.to_string().into();
            let shaped = window
                .text_system()
                .shape_line(text, px(TEXT_SIZE), &[run], None);
            shaped.width()
        });
        let width = width.fold(px(0.), Pixels::max) + CARET_ROOM;
        let room = self.screen.size.width - writing.at.x - px(8.);
        let ink = bar::solid(color);
        state.update(cx, |state, _| {
            state.set_editor_style(InputEditorStyle {
                foreground: ink,
                caret: ink,
                muted_foreground: ink.opacity(0.6),
                selection: ink.opacity(0.25),
                ..Default::default()
            });
        });
        let paper = if color == [255; 3] { black() } else { white() };
        Some(
            div()
                .absolute()
                .left(at.x)
                .top(at.y)
                .occlude()
                .px(TEXT_PADDING.x)
                .py(TEXT_PADDING.y)
                .border_1()
                .border_dashed()
                .border_color(ink)
                .text_color(ink)
                .bg(paper.opacity(0.6))
                .text_size(px(TEXT_SIZE))
                .line_height(TEXT_LINE)
                .child(div().w(width.min(room)).child(Textarea::new(&state))),
        )
    }

    fn picker_box(&self, look: Look, cx: &App) -> Option<impl IntoElement + use<>> {
        let region = self.selection(cx)?.region;
        let session = self.session.read(cx);
        let picking = !session.records
            && cx.global::<Pen>().tool == Tool::ColorPicker
            && self.drag.is_none()
            && session.busy.is_none()
            && session.failure.is_none();
        let pointer = self
            .pointer
            .filter(|pointer| picking && region.contains(pointer))?;
        let color = color_at(&self.screen.image, pointer, self.screen.scale)?;
        Some(bar::picker_box(pointer, color, look))
    }

    fn failure(&self, look: Look, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.selection(cx)?;
        let (goal, reason) = self.session.read(cx).failure.clone()?;
        let (title, fix) = match goal {
            Goal::Save => ("The screenshot wasn’t saved", "Copy instead"),
            Goal::Copy => ("The screenshot wasn’t copied", "Try again"),
            Goal::Record => ("The recording didn’t start", "Try again"),
        };
        let records = goal == Goal::Record;
        let keep = if records { "Cancel" } else { "Keep editing" };
        let keep = message::button(keep, look).on_click(cx.listener(move |view, _, window, cx| {
            if records {
                super::close(cx);
            } else {
                view.step_back(window, cx);
            }
        }));
        let fix = message::solid_button(fix, look)
            .on_click(cx.listener(move |view, _, window, cx| view.finish(retry(goal), window, cx)));
        let text = if records {
            reason
        } else {
            format!("{reason} Your drawing is still here.")
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .child(message::card(look, title, text, keep, fix)),
        )
    }
}

impl Render for ScreenView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::new(&self.session.read(cx).config, window);
        let selection = self.selection(cx);
        let region = match &self.drag {
            Some(Drag::Select { region, .. }) => Some(*region),
            _ => selection.map(|s| s.region),
        };
        let mut layers: Vec<Layer> = selection.map_or_else(Vec::new, |s| {
            s.drawing.items().iter().map(|i| i.layer.clone()).collect()
        });
        if let Some(Drag::Draw(annotation)) = &self.drag {
            layers.extend(layer(annotation, self.screen.scale));
        }
        let show_handles = selection.is_some();
        let screen = self.screen.clone();
        let cursor = self.cursor;
        let dragging = self
            .drag
            .as_ref()
            .is_some_and(|drag| !matches!(drag, Drag::Bar { .. }));
        let bar = self.bar(look, cx);
        let bar_bounds = bar.as_ref().map(|bar| bar.bounds);
        let bar = bar.map(|bar| bar.render(window, cx));
        let record_bar = self.record_bar(look, cx).map(|bar| bar.render(cx));
        let records = self.session.read(cx).records;
        let sized = region.filter(|_| !records || record_bar.is_none());
        let text_box = self.text_box(window, cx);
        let failure = self.failure(look, cx);
        let view = cx.entity();

        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.press(event.position, window, cx);
                }),
            )
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, cx| {
                        paint(&screen, region, &layers, show_handles, window);
                        if dragging {
                            window.set_window_cursor_style(cursor);
                        } else {
                            window.set_cursor_style(cursor, &hitbox);
                        }
                        listen(&view, hitbox, window);
                        view.update(cx, |view, _| view.times.painted());
                    },
                )
                .size_full(),
            )
            .children(sized.map(|region| size_label(region, bar_bounds, &self.screen)))
            .children(text_box)
            .children(bar.into_iter().flatten())
            .children(record_bar)
            .children(self.picker_box(look, cx))
            .children(failure)
    }
}

fn retry(goal: Goal) -> Goal {
    match goal {
        Goal::Record => Goal::Record,
        Goal::Copy | Goal::Save => Goal::Copy,
    }
}

fn text_names(step: Option<usize>) -> (&'static str, &'static str) {
    match step {
        Some(_) => ("Step label", "Label (optional)"),
        None => ("Text", "Type text…"),
    }
}

fn listen(view: &Entity<ScreenView>, hitbox: Hitbox, window: &mut Window) {
    let moved = view.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase.bubble() {
            let on_canvas = hitbox.is_hovered(window).then_some(event.position);
            moved.update(cx, |view, cx| {
                let typing = view.session.read(cx).writing.is_some();
                if event.pressed_button.is_none() && !typing && !window.is_window_active() {
                    window.activate_window();
                }
                view.hover(on_canvas, cx);
                view.move_to(event.position, cx);
            });
        }
    });
    let released = view.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase.bubble() && event.button == MouseButton::Left {
            released.update(cx, |view, cx| view.release(event.position, cx));
        }
    });
}

fn paint(
    screen: &Screen,
    region: Option<Bounds<Pixels>>,
    layers: &[Layer],
    show_handles: bool,
    window: &mut Window,
) {
    let full = Bounds::new(Point::default(), screen.size);
    let image = |bounds, image: &Arc<RenderImage>, window: &mut Window| {
        let square = Corners::default();
        if let Err(error) = window.paint_image(bounds, bounds, square, image.clone(), 0, false) {
            tracing::error!("Could not show an image: {error:#}");
        }
    };
    image(full, &screen.image, window);

    let Some(region) = region else {
        window.paint_quad(fill(full, black().opacity(0.2)));
        return;
    };
    window.with_content_mask(Some(ContentMask { bounds: region }), |window| {
        for (bounds, layer) in layers {
            image(*bounds, layer, window);
        }
    });
    for strip in geometry::outside(region, screen.size) {
        window.paint_quad(fill(strip, black().opacity(0.4)));
    }
    window.paint_quad(outline(region.dilate(px(1.)), white(), BorderStyle::Dashed));
    if show_handles {
        for center in geometry::handle_points(region) {
            window.paint_quad(quad(
                Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.))),
                px(0.),
                white(),
                px(1.),
                rgba(0x0000_00cc),
                BorderStyle::Solid,
            ));
        }
    }
}

fn size_label(
    region: Bounds<Pixels>,
    bar: Option<Bounds<Pixels>>,
    screen: &Screen,
) -> impl IntoElement {
    const WIDTH: Pixels = px(120.);
    let pixels = geometry::to_pixels(region, screen.scale).size;
    let left = (region.center().x - WIDTH / 2.).clamp(px(2.), screen.size.width - WIDTH - px(2.));
    let above = region.top() - px(26.);
    let place = Bounds::new(point(left, above), size(WIDTH, px(20.)));
    let covered = bar.is_some_and(|bar| bar.intersects(&place));
    let top = if above < px(2.) || covered {
        region.top() + px(6.)
    } else {
        above
    };
    div()
        .absolute()
        .left(left)
        .top(top)
        .w(WIDTH)
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(6.))
                .py(px(2.))
                .bg(rgba(0x0000_00bb))
                .text_color(white())
                .text_size(px(11.))
                .line_height(px(16.))
                .font_family(MONO)
                .whitespace_nowrap()
                .child(format!("{} × {}", pixels.width, pixels.height)),
        )
}
