use std::time::Instant;

use gpui::App;

use crate::overlay::{self, Area};
use crate::recorder::{self, Status};
use crate::windows::{self, Kind};

pub const QUIT: &str = "quit";
pub const PAUSE: &str = "pause";

pub fn run(id: &str, at: Instant, cx: &mut App) {
    match id {
        QUIT => {
            if windows::may_quit(cx) && !recorder::quit_after_saving(cx) {
                cx.quit();
            }
            return;
        }
        PAUSE => return recorder::toggle_pause(cx),
        "record" if recorder::status(cx) != Status::Idle => return recorder::stop(cx),
        _ => {}
    }
    if overlay::is_open(cx) {
        return;
    }
    match id {
        "screenshot" => overlay::open(at, Area::Choose, cx),
        "fullscreen" => overlay::open(at, Area::Display, cx),
        "record" => overlay::open(at, Area::Record, cx),
        "history" => windows::show(Kind::History, cx),
        "preferences" => windows::show(Kind::Preferences, cx),
        _ => {}
    }
}

pub fn run_from_menu(id: &str, cx: &mut App) {
    match id {
        "screenshot" => overlay::open_after_fade(Area::Choose, cx),
        "fullscreen" => overlay::open_after_fade(Area::Display, cx),
        "record" if recorder::status(cx) == Status::Idle => {
            overlay::open_after_fade(Area::Record, cx);
        }
        _ => run(id, Instant::now(), cx),
    }
}
