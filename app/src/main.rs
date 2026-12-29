#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod look;
mod overlay;
mod platform;

use std::time::Instant;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{ActivationPolicy, App, QuitMode};

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx| {
            cx.set_activation_policy(ActivationPolicy::Accessory);
            look::load_font(cx);
            gpui_kit::base::init(cx);
            overlay::init(cx);
            if let Err(error) = listen_for_hotkey(cx) {
                eprintln!("The shortcut is not available: {error}");
            }
            if std::env::args().any(|arg| arg == "--capture") {
                overlay::open(Instant::now(), cx);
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
