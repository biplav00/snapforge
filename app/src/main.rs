#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod hotkeys;
mod logs;
mod look;
mod menu_bar;
mod notices;
mod overlay;
mod platform;
mod recorder;
mod windows;

use std::time::Instant;

use gpui::{ActivationPolicy, QuitMode};

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx| {
            cx.set_app_identity("com.snapforge.app", "Snapforge");
            cx.set_activation_policy(ActivationPolicy::Accessory);
            logs::start(cx);
            look::load_font(cx);
            gpui_kit::base::init(cx);
            overlay::init(cx);
            windows::init(cx);
            recorder::init(cx);
            hotkeys::start(cx);
            if let Err(error) = menu_bar::start(cx) {
                tracing::error!("The menu bar icon can’t be shown: {error:#}");
            }
            for (name, id) in [
                ("--capture", "screenshot"),
                ("--fullscreen", "fullscreen"),
                ("--record", "record"),
                ("--history", "history"),
                ("--preferences", "preferences"),
            ] {
                if std::env::args().any(|arg| arg == name) {
                    actions::run(id, Instant::now(), cx);
                }
            }
        });
}
