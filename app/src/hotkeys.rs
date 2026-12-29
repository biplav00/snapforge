use std::time::{Duration, Instant};

use async_channel::Sender;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, BorrowAppContext, Global};
use snapforge_storage::config::AppConfig;

use crate::actions;
use crate::notices::{self, Notice};
use crate::overlay::shortcuts::{Chord, global_rows};
use crate::windows::Theme;

const SETTLE_AFTER_WAKE: Duration = Duration::from_secs(1);

type Wanted = Vec<(&'static str, Chord)>;

#[derive(Default)]
struct Hotkeys {
    manager: Option<GlobalHotKeyManager>,
    wanted: Wanted,
    refused: Vec<String>,
    pauses: usize,
}

impl Global for Hotkeys {}

pub struct Pause {
    _held: Sender<()>,
}

pub fn start(cx: &mut App) {
    let (pressed, presses) = async_channel::unbounded();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = pressed.try_send((event.id, Instant::now()));
        }
    }));
    cx.set_global(Hotkeys::default());
    bind(cx);
    cx.observe_global::<Theme>(|cx| {
        if wanted(&cx.global::<Theme>().0) != cx.global::<Hotkeys>().wanted {
            bind(cx);
        }
    })
    .detach();
    cx.on_system_wake(|cx| {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SETTLE_AFTER_WAKE).await;
            cx.update(bind);
        })
        .detach();
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok((key, at)) = presses.recv().await {
            cx.update(|cx| {
                if let Some(id) = action(&cx.global::<Hotkeys>().wanted, key) {
                    actions::run(id, at, cx);
                }
            });
        }
    })
    .detach();
}

pub fn pause(cx: &mut App) -> Option<Pause> {
    if !cx.has_global::<Hotkeys>() {
        return None;
    }
    cx.update_global(|hotkeys: &mut Hotkeys, _| {
        hotkeys.pauses += 1;
        hotkeys.manager = None;
    });
    let (held, dropped) = async_channel::bounded::<()>(1);
    cx.spawn(async move |cx| {
        let _ = dropped.recv().await;
        cx.update(|cx| {
            cx.global_mut::<Hotkeys>().pauses -= 1;
            bind(cx);
        });
    })
    .detach();
    Some(Pause { _held: held })
}

fn bind(cx: &mut App) {
    let wanted = wanted(&cx.global::<Theme>().0);
    let hotkeys = cx.global_mut::<Hotkeys>();
    if hotkeys.pauses > 0 {
        return;
    }
    hotkeys.manager = None;
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => manager,
        Err(error) => {
            tracing::error!("The shortcuts can’t be used: {error}");
            return;
        }
    };
    let mut refused = Vec::new();
    for (id, chord) in &wanted {
        let Some(key) = chord.hotkey() else { continue };
        if let Err(error) = manager.register(key) {
            tracing::warn!("The {id} shortcut is not available: {error}");
            refused.push(chord.label());
        }
    }
    hotkeys.manager = Some(manager);
    hotkeys.wanted = wanted;
    let is_news = !refused.is_empty() && refused != hotkeys.refused;
    hotkeys.refused.clone_from(&refused);
    if is_news {
        notices::show(&Notice::ShortcutsTaken(refused), cx);
    }
}

fn wanted(config: &AppConfig) -> Wanted {
    global_rows()
        .filter_map(|row| Some((row.id, row.chord(config)?)))
        .collect()
}

fn action(wanted: &Wanted, key: u32) -> Option<&'static str> {
    let is_it = |chord: &Chord| chord.hotkey().is_some_and(|hotkey| hotkey.id() == key);
    let found = wanted.iter().find(|(_, chord)| is_it(chord));
    found.map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shortcut_runs_its_own_action() {
        let config =
            serde_json::from_str(r#"{"hotkeys":{"global":{"preferences":"Alt+F5"}}}"#).unwrap();
        let wanted = wanted(&config);
        let ids: Vec<_> = wanted.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            [
                "screenshot",
                "fullscreen",
                "record",
                "history",
                "preferences"
            ]
        );
        for (id, chord) in &wanted {
            assert_eq!(action(&wanted, chord.hotkey().unwrap().id()), Some(*id));
        }
        assert_eq!(action(&wanted, 0), None);
    }
}
