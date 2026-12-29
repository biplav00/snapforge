use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, Bounds, Context, Div, FontWeight, Hsla, Pixels,
    Point, Role, SharedString, Size, Stateful, Toggled, Transformation, Window, anchored, div,
    percentage, point, prelude::*, px, rgb, rgba, size,
};
use gpui_kit::base::A11yDisabledExt;

use super::finish::Goal;
use super::screen::ScreenView;
use super::shortcuts::{Command, Shortcuts};
use super::tools::{COLORS, Pen, SIZES, TOOLS};
use crate::look::{FONT, HEIGHT, Look, RADIUS, icon};

const GAP: Pixels = px(8.);
const EDGE: Pixels = px(8.);
const TOOLTIP_GAP: Pixels = px(10.);
const CELL: Pixels = px(32.);
const LINE: Pixels = px(1.);
const STYLE_WIDTH: Pixels = px(52.);
const SAVE_WIDTH: Pixels = px(54.);
const POPUP: Size<Pixels> = size(px(128.), px(156.));

const CHEVRON: &[u8] = include_bytes!("../../assets/icons/chevron-down.svg");
const UNDO: &[u8] = include_bytes!("../../assets/icons/undo-2.svg");
const REDO: &[u8] = include_bytes!("../../assets/icons/redo-2.svg");
const COPY: &[u8] = include_bytes!("../../assets/icons/copy.svg");
const CANCEL: &[u8] = include_bytes!("../../assets/icons/x.svg");
const SPINNER: &[u8] = include_bytes!("../../assets/icons/loader-circle.svg");

pub fn place(region: Bounds<Pixels>, screen: Size<Pixels>, moved: Point<Pixels>) -> Bounds<Pixels> {
    let width = CELL * 16. + STYLE_WIDTH + SAVE_WIDTH + LINE * 3.;
    let below = region.bottom() + GAP;
    let above = region.top() - GAP - HEIGHT;
    let top = if below + HEIGHT + EDGE <= screen.height {
        below
    } else if above >= EDGE {
        above
    } else {
        region.bottom() - GAP - HEIGHT
    };
    let keep = |start: Pixels, length: Pixels, end: Pixels| {
        start.min(end - EDGE - length).max(EDGE.min(end - length))
    };
    let left = region.center().x - width / 2.;
    Bounds {
        origin: point(
            keep(left + moved.x, width, screen.width),
            keep(top + moved.y, HEIGHT, screen.height),
        ),
        size: size(width, HEIGHT),
    }
}

fn place_popup(bar: Bounds<Pixels>, screen: Size<Pixels>) -> Point<Pixels> {
    let center = bar.left() + CELL * 12. + LINE + STYLE_WIDTH / 2.;
    let left = center - POPUP.width / 2.;
    let below = bar.bottom() + GAP;
    let top = if below + POPUP.height + EDGE <= screen.height {
        below
    } else {
        bar.top() - GAP - POPUP.height
    };
    point(
        left.min(screen.width - EDGE - POPUP.width).max(EDGE),
        top.max(EDGE),
    )
}

pub struct Bar {
    pub bounds: Bounds<Pixels>,
    pub screen: Size<Pixels>,
    pub look: Look,
    pub pen: Pen,
    pub shortcuts: Rc<Shortcuts>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub busy: Option<Goal>,
    pub style_open: bool,
}

impl Bar {
    pub fn render(&self, window: &mut Window, cx: &mut Context<ScreenView>) -> Vec<AnyElement> {
        let mut center = self.bounds.left();
        let mut next = |width: Pixels| {
            center += width;
            center - width / 2.
        };
        let idle = self.busy.is_none();
        let look = self.look;
        let mut cells = Vec::new();

        for tool in TOOLS {
            let command = Command::Tool(tool.tool);
            let pressed = self.pen.tool == tool.tool;
            let cell = self
                .cell(tool.name, command, true, next(CELL), window, cx)
                .aria_toggled(toggled(pressed))
                .when(pressed, |cell| cell.bg(look.selected).text_color(look.text))
                .child(self.icon(tool.name, tool.icon, pressed));
            cells.push(cell.into_any_element());
        }
        cells.push(self.separator(&mut next));

        let label = format!(
            "Colour and size: {}, {}",
            self.pen.color_name(),
            self.pen.width
        );
        let style = self
            .cell(
                "Colour and size",
                Command::ToggleStyle,
                true,
                next(STYLE_WIDTH),
                window,
                cx,
            )
            .w(STYLE_WIDTH)
            .gap(px(6.))
            .aria_label(label)
            .aria_expanded(self.style_open)
            .when(self.style_open, |cell| {
                cell.bg(look.selected).text_color(look.text)
            })
            .child(self.dot(self.pen.color))
            .child(
                self.icon("Colour and size", CHEVRON, self.style_open)
                    .size_3(),
            );
        cells.push(style.into_any_element());
        cells.push(self.separator(&mut next));

        for (name, command, data, enabled) in [
            ("Undo", Command::Undo, UNDO, idle && self.can_undo),
            ("Redo", Command::Redo, REDO, idle && self.can_redo),
        ] {
            let cell = self.cell(name, command, enabled, next(CELL), window, cx);
            let cell = cell.child(self.icon(name, data, false));
            cells.push(cell.a11y_disabled(!enabled).into_any_element());
        }
        cells.push(self.separator(&mut next));

        let copy = self.cell("Copy", Command::Copy, idle, next(CELL), window, cx);
        let copy = copy.child(self.icon("Copy", COPY, false));
        cells.push(copy.a11y_disabled(!idle).into_any_element());
        cells.push(self.save(&mut next, window, cx));
        let cancel = self
            .cell("Cancel", Command::Cancel, true, next(CELL), window, cx)
            .rounded_r(RADIUS)
            .child(self.icon("Cancel", CANCEL, false));
        cells.push(cancel.into_any_element());

        let bar = panel("bar", self.bounds.origin, look)
            .role(Role::Toolbar)
            .aria_label("Drawing tools")
            .flex()
            .children(cells)
            .capture_any_mouse_down(cx.listener(ScreenView::grab_bar));
        let mut parts = vec![bar.into_any_element()];
        if self.style_open {
            parts.push(self.popup(cx));
        }
        parts
    }

    fn save(
        &self,
        next: &mut impl FnMut(Pixels) -> Pixels,
        window: &mut Window,
        cx: &mut Context<ScreenView>,
    ) -> AnyElement {
        let look = self.look;
        let idle = self.busy.is_none();
        let saving = self.busy == Some(Goal::Save);
        let spinner = || {
            icon(SPINNER).text_color(look.on_solid).with_animation(
                "spinner",
                Animation::new(Duration::from_secs(1)).repeat(),
                |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
            )
        };
        self.cell("Save", Command::Save, idle, next(SAVE_WIDTH), window, cx)
            .w(SAVE_WIDTH)
            .when(saving, |cell| cell.aria_label("Saving"))
            .bg(look.solid.opacity(if idle { 1. } else { 0.6 }))
            .text_color(look.on_solid)
            .font_weight(FontWeight::MEDIUM)
            .map(|cell| {
                if saving {
                    cell.child(spinner())
                } else {
                    cell.child("Save")
                }
            })
            .a11y_disabled(!idle)
            .into_any_element()
    }

    fn cell(
        &self,
        name: &'static str,
        command: Command,
        enabled: bool,
        center: Pixels,
        window: &mut Window,
        cx: &mut Context<ScreenView>,
    ) -> Stateful<Div> {
        let look = self.look;
        let focus = window.use_keyed_state(name, cx, |_, cx| cx.focus_handle());
        let focus = focus.read(cx).clone();
        let key = self.shortcuts.label(command);
        let is_open = command == Command::ToggleStyle && self.style_open;
        let is_saving = command == Command::Save && !enabled;
        let has_focus = focus.is_focused(window) && window.last_input_was_keyboard();
        let tooltip = (!is_open && !is_saving).then(|| {
            div()
                .absolute()
                .invisible()
                .when(has_focus, Styled::visible)
                .group_hover(name, Styled::visible)
                .child(self.tooltip(name, key.clone(), center))
        });

        div()
            .id(name)
            .group(name)
            .role(Role::Button)
            .aria_label(name)
            .when(!key.is_empty(), |cell| cell.aria_keyshortcuts(key))
            .w(CELL)
            .h(HEIGHT)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .text_color(look.muted)
            .when(name == TOOLS[0].name, |cell| cell.rounded_l(RADIUS))
            .map(|cell| {
                let cell = cell.track_focus(&focus);
                if !enabled {
                    return cell.when(command != Command::Save, |cell| cell.opacity(0.4));
                }
                cell.tab_index(0)
                    .focus_visible(|style| style.shadow(look.focus_ring()))
                    .hover(|style| match command {
                        Command::Save => style.opacity(0.9),
                        _ => style.bg(look.hover).text_color(look.text),
                    })
                    .on_click(
                        cx.listener(move |view, _, window, cx| view.click(command, window, cx)),
                    )
            })
            .children(tooltip)
    }

    fn tooltip(&self, name: &'static str, key: String, center: Pixels) -> impl IntoElement {
        let look = self.look;
        let above = self.bounds.top() - TOOLTIP_GAP;
        let (anchor, y) = if above > HEIGHT {
            (Anchor::BottomCenter, above)
        } else {
            (Anchor::TopCenter, self.bounds.bottom() + TOOLTIP_GAP)
        };
        let name = match name {
            "Save" => "Save and copy",
            name => name,
        };
        anchored()
            .anchor(anchor)
            .position(point(center, y))
            .snap_to_window_with_margin(px(4.))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(RADIUS)
                    .bg(look.text)
                    .text_color(look.surface)
                    .text_size(px(12.))
                    .font_weight(FontWeight::NORMAL)
                    .whitespace_nowrap()
                    .child(name)
                    .child(div().opacity(0.7).child(key)),
            )
    }

    fn icon(&self, group: &'static str, data: &'static [u8], pressed: bool) -> gpui::Svg {
        let look = self.look;
        let color = if pressed { look.text } else { look.muted };
        icon(data)
            .text_color(color)
            .group_hover(group, |style| style.text_color(look.text))
    }

    fn separator(&self, next: &mut impl FnMut(Pixels) -> Pixels) -> AnyElement {
        next(LINE);
        div()
            .w(LINE)
            .h(HEIGHT)
            .flex_none()
            .bg(self.look.line)
            .into_any_element()
    }

    fn dot(&self, color: [u8; 3]) -> Div {
        div()
            .size(px(16.))
            .m(px(-1.))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(self.look.line)
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .bg(solid(color))
                    .border_1()
                    .border_color(rgba(0x0000_0033)),
            )
    }

    fn popup(&self, cx: &mut Context<ScreenView>) -> AnyElement {
        let look = self.look;
        let title = |text: &'static str| {
            div()
                .px(px(12.))
                .pt(px(8.))
                .pb(px(4.))
                .text_size(px(12.))
                .line_height(px(17.4))
                .text_color(look.muted)
                .child(text)
        };
        let choice = |name: &'static str, command: Command, pressed: bool| {
            div()
                .id(name)
                .group(name)
                .role(Role::Button)
                .aria_label(name)
                .aria_toggled(toggled(pressed))
                .tab_index(0)
                .focus_visible(|style| style.shadow(look.focus_ring()))
                .h(CELL)
                .flex()
                .items_center()
                .justify_center()
                .when(pressed, |cell| cell.bg(look.selected))
                .when(!pressed, |cell| cell.hover(|style| style.bg(look.hover)))
                .on_click(cx.listener(move |view, _, window, cx| view.click(command, window, cx)))
        };
        let colors = COLORS.map(|(name, color)| {
            choice(name, Command::Color(color), color == self.pen.color)
                .w(CELL)
                .child(self.dot(color))
        });
        let sizes = SIZES.map(|(name, width)| {
            let pressed = width == self.pen.width;
            let thickness = px(width.into());
            choice(name, Command::Width(width), pressed)
                .flex_1()
                .when(width == 1, |cell| cell.rounded_bl(RADIUS))
                .when(width == 4, |cell| cell.rounded_br(RADIUS))
                .child(
                    div()
                        .w(px(10.7) + thickness)
                        .h(thickness)
                        .rounded_full()
                        .bg(if pressed { look.text } else { look.muted })
                        .group_hover(name, |style| style.bg(look.text)),
                )
        });
        panel("style", place_popup(self.bounds, self.screen), look)
            .role(Role::Group)
            .aria_label("Colour and size")
            .w(POPUP.width)
            .child(title("Colour"))
            .child(div().flex().flex_wrap().children(colors))
            .child(title("Size").border_t_1().border_color(look.line))
            .child(div().flex().children(sizes))
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .into_any_element()
    }
}

pub fn panel(id: &'static str, at: Point<Pixels>, look: Look) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .left(at.x)
        .top(at.y)
        .occlude()
        .rounded(RADIUS)
        .bg(look.surface)
        .shadow(look.bar_shadow())
        .font_family(FONT)
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(look.text)
}

pub fn picker_box(pointer: Point<Pixels>, color: [u8; 3], look: Look) -> impl IntoElement {
    let cell = |text: SharedString| {
        div()
            .h_full()
            .flex()
            .items_center()
            .px(px(12.))
            .border_l_1()
            .border_color(look.line)
            .child(text)
    };
    anchored()
        .position(pointer)
        .offset(point(px(16.), px(16.)))
        .snap_to_window_with_margin(EDGE)
        .child(
            div()
                .flex()
                .h(HEIGHT)
                .rounded(RADIUS)
                .bg(look.surface)
                .shadow(look.window_shadow())
                .font_family(FONT)
                .text_size(px(13.))
                .text_color(look.text)
                .whitespace_nowrap()
                .child(div().size(CELL).rounded_l(RADIUS).bg(solid(color)))
                .child(
                    cell(super::tools::hex(color).into())
                        .font_family(crate::look::MONO)
                        .text_size(px(12.)),
                )
                .child(cell("Click to copy and draw with it".into()).text_color(look.muted)),
        )
}

pub fn solid([r, g, b]: [u8; 3]) -> Hsla {
    rgb(u32::from_be_bytes([0, r, g, b])).into()
}

fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size<Pixels> = size(px(1400.), px(900.));

    fn region(l: f32, t: f32, r: f32, b: f32) -> Bounds<Pixels> {
        Bounds::from_corners(point(px(l), px(t)), point(px(r), px(b)))
    }

    fn placed(region: Bounds<Pixels>) -> Bounds<Pixels> {
        place(region, SCREEN, Point::default())
    }

    #[test]
    fn the_bar_goes_below_then_above_then_inside() {
        let below = placed(region(200., 100., 1200., 500.));
        assert_eq!(below.top(), px(508.));
        assert_eq!(below.center().x, px(700.));
        let above = placed(region(200., 300., 1200., 860.));
        assert_eq!(above.bottom(), px(292.));
        let inside = placed(region(0., 0., 1400., 900.));
        assert_eq!(inside.bottom(), px(892.));
    }

    #[test]
    fn the_bar_is_always_fully_on_the_screen() {
        let screen = region(0., 0., 1400., 900.);
        for x in [0., 5., 700., 1394.] {
            for y in [0., 5., 450., 894.] {
                let tiny = region(x, y, x + 6., y + 6.);
                for moved in [0., -5000., 5000.] {
                    let bar = place(tiny, SCREEN, point(px(moved), px(moved)));
                    assert!(screen.contains(&bar.origin), "{bar:?}");
                    assert!(screen.contains(&bar.bottom_right()), "{bar:?}");
                    let popup = Bounds::new(place_popup(bar, SCREEN), POPUP);
                    assert!(screen.contains(&popup.origin), "{popup:?}");
                    assert!(screen.contains(&popup.bottom_right()), "{popup:?}");
                    assert!(!popup.intersects(&bar), "{popup:?} covers {bar:?}");
                }
            }
        }
    }
}
