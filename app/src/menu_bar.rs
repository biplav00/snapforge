use std::mem::discriminant;
use std::sync::Arc;

use anyhow::Context;
use gpui::{App, Global};
use snapforge_storage::config::AppConfig;
use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::actions;
use crate::overlay::shortcuts::{Row, global_rows};
use crate::recorder::{self, Status};
use crate::windows::Theme;

const PICTURE: &[u8] = if cfg!(target_os = "macos") {
    include_bytes!("../assets/icons/menu-bar.svg")
} else {
    include_bytes!("../assets/icons/taskbar.svg")
};

const RECORDING: &[u8] = if cfg!(target_os = "macos") {
    include_bytes!("../assets/icons/menu-bar-recording.svg")
} else {
    include_bytes!("../assets/icons/taskbar-recording.svg")
};

struct MenuBar {
    icon: TrayIcon,
    line: MenuItem,
    shown: Status,
}

impl Global for MenuBar {}

pub fn start(cx: &mut App) -> anyhow::Result<()> {
    let (picked, picks) = async_channel::unbounded();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = picked.try_send(event.id);
    })));
    let (menu, line) = menu(Status::Idle, &cx.global::<Theme>().0)?;
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Snapforge")
        .build()?;
    set_picture(&icon, false, cx)?;
    cx.set_global(MenuBar {
        icon,
        line,
        shown: Status::Idle,
    });
    cx.observe_global::<Theme>(|cx| refresh(true, cx)).detach();
    cx.observe(&recorder::current(cx), |_, cx| refresh(false, cx))
        .detach();
    cx.spawn(async move |cx| {
        while let Ok(id) = picks.recv().await {
            cx.update(|cx| actions::run_from_menu(id.as_ref(), cx));
        }
    })
    .detach();
    Ok(())
}

fn refresh(keys_changed: bool, cx: &mut App) {
    let now = recorder::status(cx);
    let bar = cx.global::<MenuBar>();
    let before = bar.shown;
    if !keys_changed && discriminant(&before) == discriminant(&now) {
        bar.line.set_text(status_text(now));
        return;
    }
    let line = match menu(now, &cx.global::<Theme>().0) {
        Ok((menu, line)) => {
            bar.icon.set_menu(Some(Box::new(menu)));
            line
        }
        Err(error) => return tracing::error!("Could not update the menu: {error:#}"),
    };
    let was_recording = before != Status::Idle;
    let is_recording = now != Status::Idle;
    if was_recording != is_recording
        && let Err(error) = set_picture(&bar.icon, is_recording, cx)
    {
        tracing::error!("Could not update the menu bar icon: {error:#}");
    }
    let bar = cx.global_mut::<MenuBar>();
    bar.line = line;
    bar.shown = now;
}

fn menu(status: Status, config: &AppConfig) -> anyhow::Result<(Menu, MenuItem)> {
    let menu = Menu::new();
    let line = MenuItem::new(status_text(status), false, None);
    let can_act = status != Status::Saving;
    if status != Status::Idle {
        let pause = if matches!(status, Status::Paused(_)) {
            "Resume"
        } else {
            "Pause"
        };
        menu.append(&line)?;
        menu.append(&MenuItem::with_id(actions::PAUSE, pause, can_act, None))?;
    }
    for row in global_rows() {
        let keys = keys(&row, config);
        if row.id == "history" {
            menu.append(&PredefinedMenuItem::separator())?;
        }
        let item = match (row.id, status) {
            ("screenshot" | "fullscreen", status) if status != Status::Idle => continue,
            ("record", status) if status != Status::Idle => {
                MenuItem::with_id(row.id, "Stop recording", can_act, keys)
            }
            _ => MenuItem::with_id(row.id, row.name, true, keys),
        };
        menu.append(&item)?;
    }
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&MenuItem::with_id(actions::QUIT, "Quit", true, None))?;
    Ok((menu, line))
}

fn status_text(status: Status) -> String {
    match status {
        Status::Recording(seconds) => format!("Recording, {}", recorder::time(seconds)),
        Status::Paused(seconds) => format!("Paused at {}", recorder::time(seconds)),
        Status::Saving => "Saving the recording".into(),
        Status::Idle => String::new(),
    }
}

fn keys(row: &Row, config: &AppConfig) -> Option<Accelerator> {
    let hotkey = row.chord(config)?.hotkey()?;
    Some(Accelerator::new(hotkey.mods, hotkey.key))
}

fn set_picture(icon: &TrayIcon, recording: bool, cx: &App) -> anyhow::Result<()> {
    let picture = picture(if recording { RECORDING } else { PICTURE }, cx)?;
    #[cfg(target_os = "macos")]
    if !recording {
        return Ok(icon.set_icon_templated(Some(picture))?);
    }
    Ok(icon.set_icon(Some(picture))?)
}

fn picture(data: &[u8], cx: &App) -> anyhow::Result<Icon> {
    let picture = cx.svg_renderer().render_single_frame(data, 1.)?;
    let size = picture.size(0);
    let mut pixels = picture.as_bytes(0).context("the icon is empty")?.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Icon::from_rgba(
        pixels,
        size.width.0 as u32,
        size.height.0 as u32,
    )?)
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn the_icon_can_be_drawn(cx: &mut TestAppContext) {
        for data in [PICTURE, RECORDING] {
            cx.update(|cx| picture(data, cx).map(|_| ())).unwrap();
        }
    }
}
