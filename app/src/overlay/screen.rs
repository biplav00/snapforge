use std::sync::Arc;
use std::time::Instant;

use gpui::{
    BorderStyle, Bounds, ContentMask, Context, Corners, CursorStyle, Entity, FocusHandle,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render,
    RenderImage, Size, Window, black, canvas, div, fill, outline, point, prelude::*, px, quad,
    rgba, size, white,
};
use snapforge_storage::clipboard::copy_image_to_clipboard;

use super::geometry::{self, Handle};
use super::picture::{Arrow, compose};
use super::timing::{DragTimes, ms};

type Layer = (Bounds<Pixels>, Arc<RenderImage>);

#[derive(Clone)]
pub struct Screen {
    image: Arc<RenderImage>,
    size: Size<Pixels>,
    scale: f32,
}

impl Screen {
    pub fn new(image: Arc<RenderImage>, size: Size<Pixels>) -> Self {
        let scale = image.size(0).width.0 as f32 / size.width.as_f32();
        Self { image, size, scale }
    }
}

#[derive(Default)]
pub struct Session {
    selection: Option<Selection>,
    copying: bool,
}

struct Selection {
    screen: Screen,
    region: Bounds<Pixels>,
    arrows: Vec<(Arrow, Layer)>,
}

enum Drag {
    Select {
        start: Point<Pixels>,
        region: Bounds<Pixels>,
    },
    Resize(Handle),
    Draw(Arrow),
}

pub struct ScreenView {
    screen: Screen,
    session: Entity<Session>,
    focus: FocusHandle,
    drag: Option<Drag>,
    cursor: CursorStyle,
    times: DragTimes,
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
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        Self {
            screen,
            session,
            focus,
            drag: None,
            cursor: CursorStyle::Crosshair,
            times: DragTimes::default(),
        }
    }

    pub fn size(&self) -> Size<Pixels> {
        self.screen.size
    }

    fn selection<'a>(&self, cx: &'a gpui::App) -> Option<&'a Selection> {
        let selection = self.session.read(cx).selection.as_ref();
        selection.filter(|s| s.screen.image.id == self.screen.image.id)
    }

    pub fn press(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if session.copying {
            return;
        }
        let at = geometry::on_screen(pointer, self.screen.size, self.screen.scale);
        let start_over = session.selection.is_none();
        let has_arrows = session
            .selection
            .as_ref()
            .is_some_and(|s| !s.arrows.is_empty());
        let region = self.selection(cx).map(|s| s.region);

        self.drag = if start_over {
            Some(Drag::Select {
                start: at,
                region: geometry::region_between(at, at),
            })
        } else if let Some(handle) = region.and_then(|r| geometry::handle_at(r, pointer)) {
            Some(Drag::Resize(handle))
        } else if region.is_some_and(|r| r.contains(&at)) {
            Some(Drag::Draw(Arrow { from: at, to: at }))
        } else {
            if !has_arrows {
                super::close(cx);
            }
            None
        };
        self.times = DragTimes::default();
        cx.notify();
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
            Some(Drag::Draw(arrow)) => arrow.to = at,
            Some(Drag::Resize(handle)) => {
                let handle = *handle;
                self.session.update(cx, |session, _| {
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
                    let screen = self.screen.clone();
                    self.session.update(cx, |session, cx| {
                        session.selection = Some(Selection {
                            screen,
                            region,
                            arrows: Vec::new(),
                        });
                        cx.notify();
                    });
                }
                "selecting"
            }
            Some(Drag::Draw(arrow)) => {
                if arrow.from != arrow.to
                    && let Some(layer) = arrow.layer(self.screen.scale)
                {
                    self.session.update(cx, |session, _| {
                        if let Some(selection) = &mut session.selection {
                            selection.arrows.push((arrow, layer));
                        }
                    });
                }
                "drawing"
            }
            _ => "resizing",
        };
        std::mem::take(&mut self.times).report(what);
        self.cursor = self.cursor_at(pointer, cx);
        cx.notify();
    }

    fn cursor_at(&self, pointer: Point<Pixels>, cx: &gpui::App) -> CursorStyle {
        if self.session.read(cx).selection.is_none() {
            return CursorStyle::Crosshair;
        }
        let Some(selection) = self.selection(cx) else {
            return CursorStyle::Arrow;
        };
        match geometry::handle_at(selection.region, pointer) {
            Some(handle) => geometry::handle_cursor(handle),
            None if selection.region.contains(&pointer) => CursorStyle::Crosshair,
            None => CursorStyle::Arrow,
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.secondary(cx) && !key.modifiers.shift && !key.modifiers.alt;
        match key.key.as_str() {
            "escape" => super::close(cx),
            "c" if command => self.copy(cx),
            "z" if command => self.session.update(cx, |session, cx| {
                if let Some(selection) = &mut session.selection
                    && !session.copying
                {
                    selection.arrows.pop();
                    cx.notify();
                }
            }),
            _ => {}
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let started = Instant::now();
        let job = self.session.update(cx, |session, _| {
            let selection = session.selection.as_ref().filter(|_| !session.copying)?;
            let screen = selection.screen.clone();
            let region = selection.region;
            let arrows: Vec<_> = selection.arrows.iter().map(|(arrow, _)| *arrow).collect();
            session.copying = true;
            Some(move || {
                let image = compose(&screen.image, region, &arrows, screen.scale)
                    .ok_or_else(|| "the selection is empty".to_string())?;
                copy_image_to_clipboard(&image).map_err(|error| error.to_string())
            })
        });
        let Some(job) = job else { return };
        let copied = cx.background_spawn(async move { job() });
        cx.spawn(async move |view, cx| {
            let copied = copied.await;
            let _ = view.update(cx, |view, cx| match copied {
                Ok(()) => {
                    eprintln!("[timing] copied: {:.1} ms", ms(started));
                    super::close(cx);
                }
                Err(error) => {
                    eprintln!("Could not copy: {error}");
                    view.session
                        .update(cx, |session, _| session.copying = false);
                }
            });
        })
        .detach();
    }
}

impl Render for ScreenView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selection = self.selection(cx);
        let region = match &self.drag {
            Some(Drag::Select { region, .. }) => Some(*region),
            _ => selection.map(|s| s.region),
        };
        let mut layers: Vec<Layer> = selection.map_or_else(Vec::new, |s| {
            s.arrows.iter().map(|(_, layer)| layer.clone()).collect()
        });
        if let Some(Drag::Draw(arrow)) = &self.drag {
            layers.extend(arrow.layer(self.screen.scale));
        }
        let show_handles = selection.is_some();
        let screen = self.screen.clone();
        let cursor = self.cursor;
        let view = cx.entity();

        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| view.press(event.position, cx)),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, (), window, cx| {
                        paint(&screen, region, &layers, show_handles, window);
                        window.set_window_cursor_style(cursor);
                        listen(&view, window);
                        view.update(cx, |view, _| view.times.painted());
                    },
                )
                .size_full(),
            )
            .children(region.map(|region| size_label(region, &self.screen)))
    }
}

fn listen(view: &Entity<ScreenView>, window: &mut Window) {
    let moved = view.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase.bubble() {
            if event.pressed_button.is_none() && !window.is_window_active() {
                window.activate_window();
            }
            moved.update(cx, |view, cx| view.move_to(event.position, cx));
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
            eprintln!("Could not show an image: {error:#}");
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

fn size_label(region: Bounds<Pixels>, screen: &Screen) -> impl IntoElement {
    const WIDTH: Pixels = px(120.);
    let pixels = geometry::to_pixels(region, screen.scale).size;
    let left = (region.center().x - WIDTH / 2.).clamp(px(2.), screen.size.width - WIDTH - px(2.));
    let above = region.top() - px(26.);
    let top = if above < px(2.) {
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
                .font_family(if cfg!(target_os = "macos") {
                    "Menlo"
                } else {
                    "Consolas"
                })
                .whitespace_nowrap()
                .child(format!("{} × {}", pixels.width, pixels.height)),
        )
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use image::RgbaImage;

    use super::*;
    use crate::overlay::{self, Overlay, picture::to_gpui};

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn open(cx: &mut TestAppContext) -> (Entity<ScreenView>, &mut VisualTestContext) {
        cx.update(overlay::init);
        let screen = Screen::new(
            to_gpui(RgbaImage::new(1600, 1200)),
            size(px(800.), px(600.)),
        );
        let session = cx.new(|_| Session::default());
        let (view, cx) =
            cx.add_window_view(|window, cx| ScreenView::new(screen, session, window, cx));
        cx.update(|window, cx| {
            let handle = window.window_handle();
            cx.global_mut::<Overlay>().windows.push(handle);
        });
        cx.run_until_parked();
        (view, cx)
    }

    fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    }

    fn region(view: &Entity<ScreenView>, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        view.read_with(cx, |view, cx| view.selection(cx).map(|s| s.region))
    }

    fn arrow_count(view: &Entity<ScreenView>, cx: &mut VisualTestContext) -> usize {
        view.read_with(cx, |view, cx| {
            view.selection(cx).map_or(0, |s| s.arrows.len())
        })
    }

    fn is_open(cx: &mut VisualTestContext) -> bool {
        cx.run_until_parked();
        !cx.windows().is_empty()
    }

    #[gpui::test]
    fn select_past_the_edge_then_resize(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        drag(at(100., 100.), at(103., 103.), cx);
        assert_eq!(region(&view, cx), None);
        drag(at(100., 100.), at(900., 300.), cx);
        assert_eq!(
            region(&view, cx),
            Some(Bounds::from_corners(at(100., 100.), at(800., 300.)))
        );
        drag(at(100., 100.), at(50., 60.), cx);
        assert_eq!(
            region(&view, cx),
            Some(Bounds::from_corners(at(50., 60.), at(800., 300.)))
        );
    }

    #[gpui::test]
    fn draw_undo_and_click_outside(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        drag(at(100., 100.), at(500., 400.), cx);
        drag(at(200., 200.), at(200., 200.), cx);
        assert_eq!(arrow_count(&view, cx), 0);
        drag(at(200., 200.), at(300., 300.), cx);
        assert_eq!(arrow_count(&view, cx), 1);

        drag(at(700., 500.), at(700., 500.), cx);
        assert!(is_open(cx), "a stray click threw the arrow away");

        cx.simulate_keystrokes("secondary-z");
        assert_eq!(arrow_count(&view, cx), 0);
        cx.simulate_mouse_down(at(700., 500.), MouseButton::Left, Modifiers::default());
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn escape_closes(cx: &mut TestAppContext) {
        let (_, cx) = open(cx);
        cx.simulate_keystrokes("escape");
        assert!(!is_open(cx));
    }
}
