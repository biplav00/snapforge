mod form;
mod hotkeys;
mod log_view;
mod save;
#[cfg(test)]
mod tests;

pub use save::write;

use std::path::{Path, PathBuf};

use gpui::{
    App, Context, Entity, FocusHandle, PathPromptOptions, PromptButton, PromptLevel, Render, Role,
    ScrollHandle, Window, div, prelude::*, px,
};
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::base::{Tab, Tabs};
use snapforge_capture::{capture, clicks};
use snapforge_storage::config::{AppConfig, expand_home, is_file_name};

use super::controls::{Fill, cell, enabled};
use super::{Content, Theme, look};
use crate::look::{HEIGHT, Look};
use crate::overlay::shortcuts;
use form::choice_cell;
use hotkeys::Recording;
use log_view::LogView;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Screenshots,
    Recording,
    Hotkeys,
    #[cfg_attr(not(target_os = "macos"), expect(dead_code))]
    Permissions,
    Logs,
}

const PAGES: &[(Page, &str)] = &[
    (Page::General, "General"),
    (Page::Screenshots, "Screenshots"),
    (Page::Recording, "Recording"),
    (Page::Hotkeys, "Hotkeys"),
    #[cfg(target_os = "macos")]
    (Page::Permissions, "Permissions"),
    (Page::Logs, "Logs"),
];

#[derive(Clone, Copy)]
struct Allowed {
    screen: bool,
    input: bool,
}

impl Allowed {
    fn now() -> Self {
        Self {
            screen: capture::has_permission(),
            input: clicks::has_permission(),
        }
    }
}

pub struct Preferences {
    path: PathBuf,
    saved: AppConfig,
    draft: AppConfig,
    page: Page,
    status: Option<Result<(), String>>,
    folder: Entity<InputState>,
    pattern: Entity<InputState>,
    quality: Entity<SliderState>,
    quality_focus: FocusHandle,
    changes: Vec<FocusHandle>,
    recording: Option<Recording>,
    allowed: Allowed,
    logs: Entity<LogView>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    asking: bool,
}

impl Preferences {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = cx.global::<Theme>().0.clone();
        let folder = cx.new(|cx| InputState::new(window, cx));
        let pattern = cx.new(|cx| InputState::new(window, cx));
        let quality = cx.new(|_| SliderState::new().min(1.).max(100.));
        cx.subscribe(&folder, |view, folder, event, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = folder.read(cx).value();
                view.edit(cx, |config| {
                    config.save_directory = expand_home(Path::new(&*typed));
                });
            }
        })
        .detach();
        cx.subscribe(&pattern, |view, pattern, event, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = pattern.read(cx).value();
                view.edit(cx, |config| config.filename_pattern = typed.into());
            }
        })
        .detach();
        cx.subscribe(&quality, |view, _, event, cx| {
            if let SliderEvent::Change(value) = event {
                view.edit(cx, |config| config.jpg_quality = value.end().round() as u8);
            }
        })
        .detach();
        cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                view.allowed = Allowed::now();
            } else {
                view.recording = None;
            }
            cx.notify();
        })
        .detach();
        let changes = Self::follow_focus(window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            path: AppConfig::config_path(),
            saved: config.clone(),
            draft: config,
            page: Page::General,
            status: None,
            folder,
            pattern,
            quality,
            quality_focus: cx.focus_handle().tab_stop(true),
            changes,
            recording: None,
            allowed: Allowed::now(),
            logs: cx.new(|cx| LogView::new(window, cx)),
            scroll: ScrollHandle::new(),
            focus,
            asking: false,
        };
        view.fill_fields(window, cx);
        view
    }

    fn fill_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = save::short(&self.draft.save_directory);
        let pattern = self.draft.filename_pattern.clone();
        let quality = f32::from(self.draft.jpg_quality);
        self.folder
            .update(cx, |state, cx| state.set_value(folder, window, cx));
        self.pattern
            .update(cx, |state, cx| state.set_value(pattern, window, cx));
        self.quality
            .update(cx, |state, cx| state.set_value(quality, window, cx));
    }

    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut AppConfig)) {
        change(&mut self.draft);
        self.status = None;
        cx.notify();
    }

    fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            self.recording = None;
            self.scroll = ScrollHandle::new();
            self.allowed = Allowed::now();
            cx.notify();
        }
    }

    fn problem(&self) -> Option<(Page, String)> {
        if !self.draft.save_directory.is_absolute() {
            let why = if cfg!(windows) {
                "The save folder must be a full path."
            } else {
                "The save folder must start with / or ~."
            };
            Some((Page::General, why.into()))
        } else if !is_file_name(&self.draft.filename_pattern) {
            Some((Page::Screenshots, "The file name can’t be used.".into()))
        } else {
            shortcuts::clash(&self.draft).map(|(why, _)| (Page::Hotkeys, why))
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.recording = None;
        cx.notify();
        if let Some((page, why)) = self.problem() {
            self.open(page, cx);
            self.status = Some(Err(why));
            return false;
        }
        match save::write(&self.path, &self.saved, &self.draft) {
            Ok(config) => {
                self.saved = config.clone();
                self.draft = config.clone();
                self.fill_fields(window, cx);
                self.status = Some(Ok(()));
                cx.set_global(Theme(config));
                true
            }
            Err(error) => {
                tracing::error!("Could not save the settings: {error}");
                self.status = Some(Err("The settings file can’t be changed.".into()));
                false
            }
        }
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            let chosen = match chosen.await {
                Ok(Ok(Some(mut folders))) => folders.pop(),
                Ok(Err(error)) => {
                    tracing::error!("Could not open the folder picker: {error:#}");
                    None
                }
                _ => None,
            };
            let Some(chosen) = chosen else { return };
            let _ = view.update_in(cx, |view, window, cx| {
                let text = save::short(&chosen);
                view.folder
                    .update(cx, |state, cx| state.set_value(text, window, cx));
                view.edit(cx, |config| config.save_directory = chosen);
            });
        })
        .detach();
    }

    fn tabs(&self, look: Look, cx: &mut Context<Self>) -> impl IntoElement {
        let count = PAGES.len();
        let tabs = PAGES.iter().enumerate().map(|(index, &(page, name))| {
            let tab = Tab::new(name)
                .accessibility_label(name)
                .selected(self.page == page)
                .set_position(index + 1, count)
                .on_click(cx.listener(move |view, _, _, cx| view.open(page, cx)))
                .child(name);
            choice_cell(tab, self.page == page, look)
                .when(index > 0, |tab| tab.border_l_1().border_color(look.line))
        });
        Tabs::new("tabs")
            .aria_label("Preferences")
            .flex()
            .flex_none()
            .h(HEIGHT)
            .border_b_1()
            .border_color(look.line)
            .children(tabs.collect::<Vec<_>>())
    }

    fn footer(&self, look: Look, cx: &mut Context<Self>) -> impl IntoElement {
        let clash = (self.page == Page::Hotkeys)
            .then(|| shortcuts::clash(&self.draft))
            .flatten();
        let (text, color) = match (&self.status, clash) {
            (Some(Err(why)), _) => (format!("Not saved. {why}"), look.bad),
            (_, Some((why, _))) => (format!("Not saved. {why}"), look.bad),
            (Some(Ok(())), None) => ("Saved".into(), look.muted),
            (None, None) => (String::new(), look.muted),
        };
        div()
            .h(HEIGHT)
            .flex_none()
            .flex()
            .items_center()
            .border_t_1()
            .border_color(look.line)
            .child(
                div()
                    .id("status")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .flex_1()
                    .min_w_0()
                    .px(px(20.))
                    .truncate()
                    .text_color(color)
                    .child(text),
            )
            .child(
                enabled(cell("Save settings", look), Fill::Solid, look)
                    .px(px(20.))
                    .min_h_0()
                    .h_full()
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.save(window, cx);
                    }))
                    .child("Save settings"),
            )
    }
}

fn settings_page(name: &'static str) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) {
    move |_, _, cx| {
        cx.open_url(&format!(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_{name}"
        ));
    }
}

impl Content for Preferences {
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !save::differ(&self.saved, &self.draft) {
            return true;
        }
        if std::mem::replace(&mut self.asking, true) {
            return false;
        }
        self.recording = None;
        let answer = window.prompt(
            PromptLevel::Warning,
            "Save your changes?",
            Some("The settings you changed aren’t saved yet."),
            &[
                PromptButton::ok("Save settings"),
                PromptButton::new("Don’t save"),
                PromptButton::cancel("Keep editing"),
            ],
            cx,
        );
        cx.spawn_in(window, async move |view, cx| {
            let answer = answer.await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.asking = false;
                let close = match answer {
                    Ok(0) => view.save(window, cx),
                    Ok(1) => true,
                    _ => false,
                };
                if close {
                    window.remove_window();
                }
            });
        })
        .detach();
        false
    }
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(window, cx);
        let content = match self.page {
            Page::General => self.general(look, cx),
            Page::Screenshots => self.screenshots(look, window, cx),
            Page::Recording => self.recording(look, cx),
            Page::Hotkeys => self.hotkeys(look, cx),
            Page::Permissions => self.permissions(look),
            Page::Logs => vec![self.logs.clone().into_any_element()],
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .child(self.tabs(look, cx))
            .child(
                div()
                    .id("page")
                    .role(Role::TabPanel)
                    .flex_1()
                    .min_h_0()
                    .p(px(20.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(content),
            )
            .child(self.footer(look, cx))
    }
}
