use gpui::{
    AppContext, Bounds, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};
use image::{Rgba, RgbaImage};
use snapforge_draw::Shape;
use snapforge_storage::config::AppConfig;

use super::picture::to_gpui;
use super::screen::ScreenView;
use super::session::{Screen, Session};
use super::tools::{Pen, TOOLS, Tool};
use super::{Area, Overlay};

struct Test<'a> {
    session: Entity<Session>,
    view: Entity<ScreenView>,
    cx: &'a mut VisualTestContext,
}

const STYLE: usize = 12;
const SAVE: f32 = 32. * 15. + 52. + 3. + 27.;

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

fn open_with(config: AppConfig, cx: &mut TestAppContext) -> Test<'_> {
    open_for(Area::Choose, config, cx)
}

fn open_for(area: Area, config: AppConfig, cx: &mut TestAppContext) -> Test<'_> {
    cx.update(gpui_kit::base::init);
    cx.update(super::init);
    let picture = RgbaImage::from_fn(1600, 1200, |x, y| Rgba([x as u8, y as u8, 7, 255]));
    let screen = Screen::new(to_gpui(picture), size(px(800.), px(600.)), 0);
    let session = cx.new(|_| Session::new(config, area));
    let shared = session.clone();
    let (view, cx) = cx.add_window_view(|window, cx| ScreenView::new(screen, shared, window, cx));
    cx.update(|window, cx| {
        let handle = window.window_handle();
        cx.global_mut::<Overlay>().windows.push(handle);
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    Test { session, view, cx }
}

fn open(cx: &mut TestAppContext) -> Test<'_> {
    open_with(AppConfig::default(), cx)
}

fn open_selected(cx: &mut TestAppContext) -> Test<'_> {
    let mut test = open(cx);
    test.drag(at(50., 100.), at(750., 400.));
    test
}

impl Test<'_> {
    fn down(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.cx
            .simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    }

    fn drag_without_release(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.down(from);
        self.cx
            .simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.drag_without_release(from, to);
        self.cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn click(&mut self, at: Point<Pixels>) {
        self.drag(at, at);
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn read<R>(&mut self, read: impl FnOnce(&Session) -> R) -> R {
        self.session.read_with(self.cx, |session, _| read(session))
    }

    fn region(&mut self) -> Option<Bounds<Pixels>> {
        self.read(|session| session.selection.as_ref().map(|s| s.region))
    }

    fn shapes(&mut self) -> Vec<Shape> {
        self.read(|session| {
            let selection = session.selection.as_ref().unwrap();
            let annotations = selection.drawing.annotations();
            annotations.into_iter().map(|a| a.shape).collect()
        })
    }

    fn pen(&mut self) -> Pen {
        self.cx.update(|_, cx| *cx.global::<Pen>())
    }

    fn bar(&mut self) -> Option<Bounds<Pixels>> {
        self.view.read_with(self.cx, ScreenView::bar_bounds)
    }

    fn on_bar(&mut self, x: f32) -> Point<Pixels> {
        self.bar().unwrap().origin + at(x, 16.)
    }

    fn is_open(&mut self) -> bool {
        self.cx.run_until_parked();
        !self.cx.windows().is_empty()
    }
}

#[gpui::test]
fn select_past_the_edge_then_resize(cx: &mut TestAppContext) {
    let mut test = open(cx);
    test.drag(at(100., 100.), at(103., 103.));
    assert_eq!(test.region(), None);
    test.drag(at(100., 100.), at(900., 300.));
    let selected = Bounds::from_corners(at(100., 100.), at(800., 300.));
    assert_eq!(test.region(), Some(selected));
    test.drag(at(100., 100.), at(50., 60.));
    let resized = Bounds::from_corners(at(50., 60.), at(800., 300.));
    assert_eq!(test.region(), Some(resized));
}

#[gpui::test]
fn capture_fullscreen_selects_the_whole_display(cx: &mut TestAppContext) {
    let mut test = open(cx);
    test.view.update(test.cx, |view, cx| view.select_all(cx));
    test.cx.run_until_parked();
    let screen = Bounds::new(at(0., 0.), size(px(800.), px(600.)));
    assert_eq!(test.region(), Some(screen));
    let bar = test.bar().unwrap();
    assert_eq!(bar.intersect(&screen), bar, "the bar is off the screen");
}

#[gpui::test]
fn draw_undo_and_click_outside(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    test.drag(at(200., 200.), at(202., 202.));
    assert!(test.shapes().is_empty(), "a shaky click drew an arrow");
    test.drag(at(200., 200.), at(300., 300.));
    assert_eq!(test.shapes().len(), 1);

    test.click(at(700., 550.));
    assert!(test.is_open(), "a stray click threw the arrow away");

    test.keys("secondary-z");
    assert_eq!(test.shapes().len(), 0);
    test.keys("secondary-shift-z");
    assert_eq!(test.shapes().len(), 1);
    test.keys("secondary-z");
    test.down(at(700., 550.));
    assert!(!test.is_open());
}

#[gpui::test]
fn every_tool_key_and_button_picks_its_tool(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    for (index, tool) in TOOLS.iter().enumerate().rev() {
        let button = test.on_bar(32. * index as f32 + 16.);
        test.click(button);
        assert_eq!(test.pen().tool, tool.tool);
        assert!(test.shapes().is_empty(), "a click on the bar drew");
    }
    for tool in TOOLS {
        test.keys(&tool.default_key.to_lowercase());
        assert_eq!(test.pen().tool, tool.tool);
    }
}

#[gpui::test]
fn the_drag_tools_draw_their_shape(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    let mut expected = 0;
    for tool in TOOLS {
        if matches!(tool.tool, Tool::Text | Tool::Steps | Tool::ColorPicker) {
            continue;
        }
        test.keys(&tool.default_key.to_lowercase());
        test.drag(at(200., 200.), at(260., 240.));
        expected += 1;
        let shapes = test.shapes();
        assert_eq!(shapes.len(), expected, "{}", tool.name);
        let start = tool.tool.start(snapforge_draw::Point { x: 0., y: 0. });
        assert_eq!(
            std::mem::discriminant(shapes.last().unwrap()),
            std::mem::discriminant(&start.unwrap()),
            "{}",
            tool.name
        );
    }
}

#[gpui::test]
fn the_bar_can_be_dragged_without_pressing_a_button(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    let before = test.bar().unwrap();
    let button = test.on_bar(32. * 5. + 16.);
    test.drag(button, button + at(30., -60.));
    assert_eq!(test.bar().unwrap().origin, before.origin + at(30., -60.));
    assert_eq!(test.pen().tool, Tool::Arrow);
    assert_eq!(test.shapes().len(), 0);
}

#[gpui::test]
fn the_bar_hides_while_selecting_and_resizing(cx: &mut TestAppContext) {
    let mut test = open(cx);
    test.drag_without_release(at(50., 100.), at(700., 400.));
    assert_eq!(test.bar(), None);
    test.drag(at(50., 100.), at(700., 400.));
    assert!(test.bar().is_some());
    test.drag_without_release(at(700., 400.), at(600., 300.));
    assert_eq!(test.bar(), None);
}

#[gpui::test]
fn the_style_popup_closes_before_anything_else(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    let style = test.on_bar(32. * STYLE as f32 + 27.);
    test.click(style);
    assert!(test.read(|s| s.style_open));
    test.keys("escape");
    assert!(!test.read(|s| s.style_open));

    test.click(style);
    test.drag(at(200., 200.), at(300., 300.));
    assert!(!test.read(|s| s.style_open));
    assert!(test.shapes().is_empty(), "closing the popup drew");

    test.click(style);
    let blue = style + at(-16., -16. - 8. - 156. + 45.);
    test.click(blue);
    assert_eq!(test.pen().color, [0x4a, 0x9e, 0xff]);
    assert!(test.read(|s| s.style_open));
    test.keys("3 r");
    assert_eq!(test.pen().width, 4);
    assert!(!test.read(|s| s.style_open));
    test.keys("escape");
    assert!(!test.is_open());
}

#[gpui::test]
fn letters_are_text_while_typing(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    test.keys("t");
    test.click(at(200., 200.));
    test.cx.simulate_input("rl1");
    test.keys("shift-enter");
    test.cx.simulate_input("m");
    assert_eq!(test.pen().tool, Tool::Text);
    assert_eq!(test.shapes().len(), 0);
    test.keys("enter");
    let [
        Shape::Text {
            at: place, text, ..
        },
    ] = &test.shapes()[..]
    else {
        panic!("no text");
    };
    assert_eq!(text, "rl1\nm");
    assert_eq!((place.x, place.y), (200., 200.));

    test.keys("r");
    assert_eq!(test.pen().tool, Tool::Rectangle, "the keys are lost");
}

#[gpui::test]
fn escape_drops_only_the_text_and_a_click_keeps_it(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    test.keys("t");
    test.click(at(200., 200.));
    test.cx.simulate_input("gone");
    test.keys("escape");
    assert!(test.is_open());
    assert_eq!(test.shapes().len(), 0);

    test.click(at(200., 200.));
    test.click(at(300., 300.));
    assert!(test.shapes().is_empty(), "empty text was kept");
    test.click(at(200., 200.));
    test.cx.simulate_input("kept");
    test.click(at(700., 550.));
    assert_eq!(test.shapes().len(), 1);
    assert!(test.read(|s| s.writing.is_none()));

    test.click(at(300., 300.));
    test.cx.simulate_input("too");
    let arrow = test.on_bar(16.);
    test.click(arrow);
    assert_eq!(test.shapes().len(), 2);
    test.keys("escape");
    assert!(!test.is_open());
}

#[gpui::test]
fn steps_count_up_and_take_a_label(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    test.keys("n");
    test.click(at(200., 200.));
    test.click(at(300., 200.));
    test.click(at(302., 203.));
    assert!(test.read(|s| s.writing.is_some()));
    test.cx.simulate_input("here");
    test.keys("enter");
    let labels: Vec<_> = test
        .shapes()
        .into_iter()
        .map(|shape| match shape {
            Shape::Step { number, label, .. } => (number, label),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(labels, [(1, String::new()), (2, "here".into())]);

    test.click(at(300., 200.));
    test.cx.simulate_input("new");
    test.keys("enter secondary-z secondary-z secondary-z");
    assert_eq!(test.shapes().len(), 1);
}

#[gpui::test]
fn the_picked_color_is_copied_and_drawn_with(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    test.keys("i");
    test.click(at(100., 120.));
    let copied = test.cx.read_from_clipboard().unwrap().text();
    assert_eq!(copied.as_deref(), Some("#C8F007"));
    assert_eq!(test.pen().color, [0xc8, 0xf0, 0x07]);
    assert_eq!(test.shapes().len(), 0);
}

#[gpui::test]
fn a_failed_save_keeps_the_drawing(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("file");
    std::fs::write(&file, "").unwrap();
    let config = AppConfig {
        save_directory: file.join("folder"),
        auto_copy_clipboard: false,
        ..AppConfig::default()
    };
    let mut test = open_with(config, cx);
    test.drag(at(50., 100.), at(750., 400.));
    test.drag(at(200., 200.), at(300., 300.));
    let save = test.on_bar(SAVE);
    test.click(save);
    assert!(test.is_open());
    let reason = test.read(|s| s.failure.clone().unwrap().1);
    assert_eq!(reason, "The save folder isn’t available.");
    assert_eq!(test.bar(), None);
    test.drag(at(200., 150.), at(300., 180.));
    assert_eq!(test.shapes().len(), 1, "drew behind the message");

    test.keys("escape");
    assert!(test.read(|s| s.failure.is_none() && s.busy.is_none()));
    test.keys("secondary-s");
    assert!(test.read(|s| s.failure.is_some()));
    test.click(at(300., 338.));
    assert!(
        test.read(|s| s.failure.is_none()),
        "Keep editing is not where it should be"
    );
    assert_eq!(test.shapes().len(), 1);
}

#[gpui::test]
fn escape_closes(cx: &mut TestAppContext) {
    let mut test = open(cx);
    test.keys("escape");
    assert!(!test.is_open());
}

#[gpui::test]
fn pointing_at_a_button_shows_its_tooltip(cx: &mut TestAppContext) {
    let mut test = open_selected(cx);
    let bar = test.bar().unwrap().scale(2.);
    let tooltips = |test: &mut Test| {
        let dark = crate::look::Look::light().text.into();
        let quads = test.cx.update(|window, _| window.painted_quads());
        let above = |quad: &gpui::Quad| {
            quad.background == dark && quad.bounds.bottom() == bar.top() - px(20.).scale(1.)
        };
        quads.iter().any(above)
    };
    assert!(!tooltips(&mut test));
    let button = test.on_bar(32. * 5. + 16.);
    test.cx
        .simulate_mouse_move(button, None, Modifiers::default());
    test.cx.run_until_parked();
    assert!(tooltips(&mut test));
}

fn record_bar(test: &mut Test<'_>) -> Option<super::record_bar::RecordBar> {
    let look = test
        .cx
        .update(|window, _| crate::look::Look::new(&AppConfig::default(), window));
    test.view
        .read_with(test.cx, |view, cx| view.record_bar(look, cx))
}

fn cannot_record(folder: &std::path::Path) -> AppConfig {
    let file = folder.join("file");
    std::fs::write(&file, "").unwrap();
    AppConfig {
        save_directory: file.join("folder"),
        ..AppConfig::default()
    }
}

#[gpui::test]
fn choosing_an_area_to_record(cx: &mut TestAppContext) {
    let mut test = open_for(Area::Record, AppConfig::default(), cx);
    let bar = record_bar(&mut test).unwrap();
    assert_eq!(bar.pixels, None);
    assert_eq!(bar.bounds.center(), at(400., 300.));
    test.click(bar.bounds.origin + at(20., 16.));
    assert_eq!(test.region(), None, "a click on the bar chose an area");

    test.drag(at(50., 100.), at(750., 400.));
    let bar = record_bar(&mut test).unwrap();
    assert_eq!(bar.pixels, Some(size(1400, 600)));
    assert!(bar.bounds.top() > px(400.));
    assert_eq!(test.bar(), None, "the drawing bar is shown too");

    test.drag(at(200., 200.), at(300., 300.));
    test.keys("a secondary-c secondary-s");
    assert_eq!(test.shapes().len(), 0, "drew while choosing an area");
    assert!(test.read(|s| s.busy.is_none() && s.writing.is_none()));
    test.drag(at(50., 100.), at(100., 150.));
    let resized = Bounds::from_corners(at(100., 150.), at(750., 400.));
    assert_eq!(test.region(), Some(resized));
    test.keys("escape");
    assert!(!test.is_open());
}

#[gpui::test]
fn a_slow_start_can_be_cancelled(cx: &mut TestAppContext) {
    let mut test = open_for(Area::Record, AppConfig::default(), cx);
    test.drag(at(50., 100.), at(750., 400.));
    test.session.update(test.cx, |session, _| {
        session.busy = Some(super::finish::Goal::Record);
    });
    assert!(record_bar(&mut test).unwrap().starting);
    test.keys("escape");
    assert!(!test.is_open());
}

#[gpui::test]
fn a_recording_that_cannot_start_says_why(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let mut test = open_for(Area::Record, cannot_record(folder.path()), cx);
    test.keys("enter");
    let whole = Bounds::new(at(0., 0.), size(px(800.), px(600.)));
    assert_eq!(test.region(), Some(whole));
    let (_, reason) = test.read(|s| s.failure.clone()).unwrap();
    assert_eq!(reason, "The save folder isn’t available.");
    assert!(test.read(|s| s.busy.is_none()));
    assert!(record_bar(&mut test).is_none());

    test.keys("escape");
    let bar = record_bar(&mut test).unwrap();
    assert!(!bar.starting);
    test.click(bar.bounds.origin + at(110. + 106. + 44., 16.));
    assert!(test.read(|s| s.failure.is_some()), "Record did nothing");
    test.keys("escape");
    let bar = record_bar(&mut test).unwrap();
    test.click(bar.bounds.top_right() + at(-16., 16.));
    assert!(
        !test.is_open(),
        "the close button is not where it should be"
    );
}

#[gpui::test]
fn the_last_area_is_chosen_again(cx: &mut TestAppContext) {
    let last = |x, y, w, h| AppConfig {
        remember_last_region: true,
        last_region: Some(snapforge_core::LastRegion { x, y, w, h }),
        ..AppConfig::default()
    };
    let mut choose = |config| {
        let mut test = open_for(Area::Choose, config, cx);
        test.view.update(test.cx, |view, cx| view.select_last(cx));
        test.region()
    };
    let chosen = Bounds::from_corners(at(700., 10.), at(800., 60.));
    assert_eq!(choose(last(700, 10, 300, 50)), Some(chosen));
    assert_eq!(choose(last(900, 10, 300, 50)), None, "it is off the screen");
    let off = AppConfig {
        remember_last_region: false,
        ..last(10, 10, 300, 50)
    };
    assert_eq!(choose(off), None);
}
