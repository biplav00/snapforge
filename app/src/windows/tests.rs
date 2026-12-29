use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AppContext, Context, Entity, Modifiers, Render, TestAppContext, Window, div, point, prelude::*,
    px,
};
use snapforge_storage::config::AppConfig;

use super::Theme;
use super::controls::{Dropdown, Picked};

struct Page(Entity<Dropdown>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().items_start().child(self.0.clone())
    }
}

#[gpui::test]
fn a_dropdown_works_with_the_mouse_and_the_keyboard(cx: &mut TestAppContext) {
    cx.update(gpui_kit::base::init);
    cx.update(|cx| cx.set_global(Theme(AppConfig::default())));
    let (page, cx) = cx.add_window_view(|_, cx| {
        Page(cx.new(|cx| Dropdown::new("Type", &["All types", "Pictures", "Videos"], cx)))
    });
    let picked = Rc::new(Cell::new(None));
    let seen = picked.clone();
    let dropdown = page.read_with(cx, |page, _| page.0.clone());
    cx.update(|_, cx| {
        cx.subscribe(&dropdown, move |_, Picked(index), _| seen.set(Some(*index)))
            .detach();
    });
    cx.simulate_click(point(px(20.), px(16.)), Modifiers::default());
    cx.simulate_click(point(px(20.), px(32. + 48.)), Modifiers::default());
    assert_eq!(picked.take(), Some(1));

    cx.simulate_keystrokes("down down enter");
    assert_eq!(picked.take(), Some(2));
    cx.simulate_keystrokes("down up escape");
    assert_eq!(picked.take(), None);
    cx.simulate_keystrokes("enter home enter");
    assert_eq!(picked.take(), Some(0));
}
