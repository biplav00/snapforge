use std::time::Instant;

use gpui::App;

use crate::overlay::{self, Area};
use crate::windows::{self, Kind};

pub const QUIT: &str = "quit";

pub fn is_ready(id: &str) -> bool {
    id != "record"
}

pub fn run(id: &str, at: Instant, cx: &mut App) {
    if id == QUIT {
        if windows::may_quit(cx) {
            cx.quit();
        }
        return;
    }
    if overlay::is_open(cx) {
        return;
    }
    match id {
        "screenshot" => overlay::open(at, Area::Choose, cx),
        "fullscreen" => overlay::open(at, Area::Display, cx),
        "history" => windows::show(Kind::History, cx),
        "preferences" => windows::show(Kind::Preferences, cx),
        _ => {}
    }
}

pub fn run_from_menu(id: &str, cx: &mut App) {
    match id {
        "screenshot" => overlay::open_after_fade(Area::Choose, cx),
        "fullscreen" => overlay::open_after_fade(Area::Display, cx),
        _ => run(id, Instant::now(), cx),
    }
}
