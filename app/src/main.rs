#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod logs;
mod look;
mod overlay;
mod platform;
mod windows;

use std::time::Instant;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{ActivationPolicy, App, QuitMode};
use windows::Kind;

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx| {
            cx.set_activation_policy(ActivationPolicy::Accessory);
            logs::start(cx);
            look::load_font(cx);
            gpui_kit::base::init(cx);
            overlay::init(cx);
            windows::init(cx);
            if let Err(error) = listen_for_hotkey(cx) {
                tracing::error!("The shortcut is not available: {error}");
            }
            if std::env::args().any(|arg| arg == "--capture") {
                overlay::open(Instant::now(), cx);
            }
            for (name, kind) in [
                ("--history", Kind::History),
                ("--preferences", Kind::Preferences),
            ] {
                if std::env::args().any(|arg| arg == name) {
                    windows::show(kind, cx);
                }
            }
        });
}

fn listen_for_hotkey(cx: &mut App) -> global_hotkey::Result<()> {
    let (pressed, presses) = async_channel::unbounded();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = pressed.try_send(Instant::now());
        }
    }));
    let manager = GlobalHotKeyManager::new()?;
    manager.register(HotKey::new(
        Some(Modifiers::CONTROL | Modifiers::ALT),
        Code::KeyS,
    ))?;
    cx.spawn(async move |cx| {
        let _manager = manager;
        while let Ok(at) = presses.recv().await {
            cx.update(|cx| overlay::open(at, cx));
        }
    })
    .detach();
    Ok(())
}
