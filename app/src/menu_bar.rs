use std::sync::Arc;

use anyhow::Context;
use gpui::{App, Global};
use snapforge_storage::config::AppConfig;
use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::actions;
use crate::overlay::shortcuts::{Row, global_rows};
use crate::windows::Theme;

const PICTURE: &[u8] = if cfg!(target_os = "macos") {
    include_bytes!("../assets/icons/menu-bar.svg")
} else {
    include_bytes!("../assets/icons/taskbar.svg")
};

struct MenuBar {
    _icon: TrayIcon,
    items: Vec<(Row, MenuItem)>,
}

impl Global for MenuBar {}

pub fn start(cx: &mut App) -> anyhow::Result<()> {
    let (picked, picks) = async_channel::unbounded();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = picked.try_send(event.id);
    })));
    let config = &cx.global::<Theme>().0;
    let menu = Menu::new();
    let mut items = Vec::new();
    for row in global_rows() {
        if row.id == "history" {
            menu.append(&PredefinedMenuItem::separator())?;
        }
        let ready = actions::is_ready(row.id);
        let item = MenuItem::with_id(row.id, row.name, ready, keys(&row, config));
        menu.append(&item)?;
        items.push((row, item));
    }
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&MenuItem::with_id(actions::QUIT, "Quit", true, None))?;
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Snapforge");
    #[cfg(target_os = "macos")]
    let icon = icon.with_icon_templated(picture(cx)?);
    #[cfg(not(target_os = "macos"))]
    let icon = icon.with_icon(picture(cx)?);
    let icon = icon.build()?;
    cx.set_global(MenuBar { _icon: icon, items });
    cx.observe_global::<Theme>(|cx| {
        let config = &cx.global::<Theme>().0;
        for (row, item) in &cx.global::<MenuBar>().items {
            if let Err(error) = item.set_accelerator(keys(row, config)) {
                tracing::warn!("The menu can’t show the {} shortcut: {error}", row.id);
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(id) = picks.recv().await {
            cx.update(|cx| actions::run_from_menu(id.as_ref(), cx));
        }
    })
    .detach();
    Ok(())
}

fn keys(row: &Row, config: &AppConfig) -> Option<Accelerator> {
    let hotkey = row.chord(config)?.hotkey()?;
    Some(Accelerator::new(hotkey.mods, hotkey.key))
}

fn picture(cx: &App) -> anyhow::Result<Icon> {
    let picture = cx.svg_renderer().render_single_frame(PICTURE, 1.)?;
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
        cx.update(|cx| picture(cx).map(|_| ())).unwrap();
    }
}
