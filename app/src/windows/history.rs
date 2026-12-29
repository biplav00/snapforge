#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    ObjectFit, Point, Render, RenderImage, Role, ScrollHandle, SharedString, Stateful, Task,
    Window, black, div, img, prelude::*, px, svg, white,
};
use gpui_kit::base::input::{InputEvent, InputState};
use image::{ImageReader, RgbaImage};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use snapforge_storage::clipboard::{ClipboardError, copy_image_to_clipboard};
use snapforge_storage::history::{HistoryEntry, ScreenshotHistory, is_incomplete_mp4};

use super::controls::{Dropdown, Fill, Picked, cell, disabled, enabled, field, fill};
use super::{Content, Theme, look};
use crate::look::{HEIGHT, Look, RADIUS};
use crate::overlay;
use crate::overlay::picture::to_gpui;

const TYPES: &[&str] = &["All types", "Screenshots", "Recordings"];
const PLAY: &[u8] = include_bytes!("../../assets/icons/play.svg");
const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "⌃⌥S"
} else {
    "Ctrl+Alt+S"
};
const THUMBNAIL_WAIT: Duration = Duration::from_secs(10);

type Copy = fn(&RgbaImage) -> Result<(), ClipboardError>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum File {
    Unchecked,
    Ready,
    Unfinished,
    Missing,
}

struct Item {
    entry: HistoryEntry,
    name: String,
    at: Option<ZonedDateTime>,
    is_picture: bool,
    file: File,
    thumbnail: Option<Arc<RenderImage>>,
    focus: FocusHandle,
}

impl Item {
    fn new(entry: HistoryEntry, cx: &mut Context<History>) -> Self {
        let path = Path::new(&entry.path);
        let kind = path.extension().unwrap_or_default().to_string_lossy();
        let pictures = ["png", "jpg", "jpeg", "webp"];
        Self {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            at: entry
                .timestamp
                .parse::<Timestamp>()
                .map(|at| at.to_zoned_datetime(TimeZone::system()))
                .ok(),
            is_picture: pictures.contains(&kind.to_lowercase().as_str()),
            file: File::Unchecked,
            thumbnail: None,
            focus: cx.focus_handle(),
            entry,
        }
    }

    fn awaits_thumbnail(&self) -> bool {
        self.is_picture
            && self.thumbnail.is_none()
            && self.file == File::Ready
            && self.at.as_ref().is_some_and(|at| {
                let age = Timestamp::now().duration_since(at.timestamp());
                age.unsigned_abs() < THUMBNAIL_WAIT
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Loading,
    Read,
    Unreadable,
}

pub struct History {
    dir: PathBuf,
    copy: Copy,
    list: List,
    items: Vec<Item>,
    search: Entity<InputState>,
    types: Entity<Dropdown>,
    order: Entity<Dropdown>,
    type_picked: usize,
    oldest_first: bool,
    asking: bool,
    problem: Option<&'static str>,
    scroll: ScrollHandle,
    work: Task<()>,
    checking: Task<()>,
}

impl Drop for History {
    fn drop(&mut self) {
        std::mem::replace(&mut self.work, Task::ready(())).detach();
    }
}

impl History {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dir = ScreenshotHistory::default_dir();
        Self::with(dir, copy_image_to_clipboard, window, cx)
    }

    pub(super) fn with(
        dir: PathBuf,
        copy: Copy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search by name"));
        let types = cx.new(|cx| Dropdown::new("Type", TYPES, cx));
        let order = cx.new(|cx| Dropdown::new("Sort", &["Newest first", "Oldest first"], cx));
        cx.subscribe(&search, |view, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.show_from_top(cx);
            }
        })
        .detach();
        cx.subscribe(&types, |view, _, Picked(index), cx| {
            view.type_picked = *index;
            view.show_from_top(cx);
        })
        .detach();
        cx.subscribe(&order, |view, _, Picked(index), cx| {
            view.oldest_first = *index == 1;
            view.show_from_top(cx);
        })
        .detach();
        cx.observe_window_activation(window, |view, window, cx| {
            view.asking = false;
            if window.is_window_active() {
                view.problem = None;
                view.load(cx);
            }
            cx.notify();
        })
        .detach();
        let mut view = Self {
            dir,
            copy,
            list: List::Loading,
            items: Vec::new(),
            search,
            types,
            order,
            type_picked: 0,
            oldest_first: false,
            asking: false,
            problem: None,
            scroll: ScrollHandle::new(),
            work: Task::ready(()),
            checking: Task::ready(()),
        };
        view.load(cx);
        view
    }

    fn show_from_top(&mut self, cx: &mut Context<Self>) {
        self.scroll.set_offset(Point::default());
        cx.notify();
    }

    fn run<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let before = std::mem::replace(&mut self.work, Task::ready(()));
        self.work = cx.spawn(async move |view, cx| {
            before.await;
            let result = cx.background_spawn(async move { job() }).await;
            let _ = view.update(cx, |view, cx| {
                done(view, result, cx);
                cx.notify();
            });
        });
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let dir = self.dir.clone();
        self.run(
            cx,
            move || ScreenshotHistory::load_in(&dir),
            |view, history, cx| match history {
                Ok(history) => view.set_entries(history.entries, cx),
                Err(error) => {
                    tracing::error!("Could not read the history: {error}");
                    view.list = List::Unreadable;
                    view.items.clear();
                }
            },
        );
    }

    fn set_entries(&mut self, entries: Vec<HistoryEntry>, cx: &mut Context<Self>) {
        let mut known: HashMap<_, _> = std::mem::take(&mut self.items)
            .into_iter()
            .map(|item| (item.entry.path.clone(), item))
            .collect();
        self.items = entries
            .into_iter()
            .map(|entry| match known.remove(&entry.path) {
                Some(item) if item.entry.timestamp == entry.timestamp => item,
                _ => Item::new(entry, cx),
            })
            .collect();
        self.items.sort_by(|a, b| a.at.cmp(&b.at));
        self.list = List::Read;
        self.check_files(cx);
    }

    fn check_files(&mut self, cx: &mut Context<Self>) {
        self.checking = cx.spawn(async move |view, cx| {
            loop {
                let Ok(files) = view.update(cx, |view, _| {
                    let item = |item: &Item| (item.entry.clone(), item.thumbnail.clone());
                    view.items.iter().map(item).collect::<Vec<_>>()
                }) else {
                    return;
                };
                let checked = cx.background_spawn(async move {
                    let check = |(entry, thumbnail): (HistoryEntry, Option<_>)| {
                        let file = check(&entry.path);
                        let thumbnail = thumbnail.or_else(|| {
                            Some(to_gpui(image::open(&entry.thumbnail_path).ok()?.into()))
                        });
                        (entry.path, (file, thumbnail))
                    };
                    files.into_iter().map(check).collect::<HashMap<_, _>>()
                });
                let mut checked = checked.await;
                let again = view.update(cx, |view, cx| {
                    for item in &mut view.items {
                        if let Some(found) = checked.remove(&item.entry.path) {
                            (item.file, item.thumbnail) = found;
                        }
                    }
                    cx.notify();
                    view.items.iter().any(Item::awaits_thumbnail)
                });
                if !again.unwrap_or(false) {
                    return;
                }
                let pause = Duration::from_secs(1);
                cx.background_executor().timer(pause).await;
            }
        });
    }

    fn copy(&mut self, path: String, cx: &mut Context<Self>) {
        self.problem = None;
        let copy = self.copy;
        self.run(
            cx,
            move || copy_file(&path, copy),
            |view, copied, _| view.problem = copied.err(),
        );
        cx.notify();
    }

    fn remove(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        window.focus_next(cx);
        self.show_focused(window, cx);
        let (dir, removed) = (self.dir.clone(), path.clone());
        self.run(
            cx,
            move || ScreenshotHistory::remove_entry_in(&dir, &path),
            move |view, result, _| match result {
                Ok(()) => view.items.retain(|item| item.entry.path != removed),
                Err(error) => {
                    tracing::error!("Could not remove {removed}: {error}");
                    view.problem = Some("Couldn’t remove it. The history list can’t be changed.");
                }
            },
        );
        cx.notify();
    }

    fn clear(&mut self, event: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.click_count() > 1 {
            return;
        }
        self.problem = None;
        self.asking = !self.asking;
        cx.notify();
        if self.asking {
            return;
        }
        let dir = self.dir.clone();
        self.run(
            cx,
            move || ScreenshotHistory::clear_in(&dir),
            |view, result, _| match result {
                Ok(()) => {
                    view.items.clear();
                    view.list = List::Read;
                }
                Err(error) => {
                    tracing::error!("Could not clear the history: {error}");
                    view.problem = Some("Couldn’t clear it. The history list can’t be changed.");
                }
            },
        );
    }

    fn stop_asking(&mut self, cx: &mut Context<Self>) {
        self.asking = false;
        cx.notify();
    }

    fn take_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.remove_window();
        cx.spawn(async move |_, cx| {
            let gone = Duration::from_millis(150);
            cx.background_executor().timer(gone).await;
            cx.update(|cx| overlay::open(Instant::now(), cx));
        })
        .detach();
    }

    fn query(&self, cx: &Context<Self>) -> String {
        self.search.read(cx).value().trim().to_string()
    }

    fn shown(&self, cx: &Context<Self>) -> Vec<&Item> {
        let query = self.query(cx).to_lowercase();
        let mut shown: Vec<_> = self
            .items
            .iter()
            .filter(|item| match self.type_picked {
                0 => true,
                picked => item.is_picture == (picked == 1),
            })
            .filter(|item| item.name.to_lowercase().contains(&query))
            .collect();
        if !self.oldest_first {
            shown.reverse();
        }
        shown
    }

    fn show_focused(&self, window: &Window, cx: &Context<Self>) {
        let mut shown = self.shown(cx).into_iter();
        if let Some(index) = shown.position(|item| item.focus.contains_focused(window, cx)) {
            self.scroll.scroll_to_item(index);
        }
    }

    fn card(
        &self,
        item: &Item,
        now: &ZonedDateTime,
        look: Look,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let Item { name, entry, .. } = item;
        let missing = item.file == File::Missing;
        let action = |label: &'static str| {
            cell(format!("{label} {name}"), look)
                .flex_1()
                .min_h_0()
                .px_0()
                .border_color(look.border)
                .child(label)
        };
        let usable = |button: Stateful<Div>| enabled(button, Fill::Plain, look);
        let show = action("Show").rounded_bl(RADIUS);
        let show = if missing {
            disabled(show).into_any_element()
        } else {
            let path = entry.path.clone();
            usable(show)
                .on_click(move |_, _, cx| cx.reveal_path(Path::new(&path)))
                .into_any_element()
        };
        let copy = item.is_picture.then(|| {
            let copy = action("Copy").border_l_1();
            if missing {
                return disabled(copy).into_any_element();
            }
            let path = entry.path.clone();
            usable(copy)
                .on_click(cx.listener(move |view, _, _, cx| view.copy(path.clone(), cx)))
                .into_any_element()
        });
        let path = entry.path.clone();
        let remove = usable(action("Remove").border_l_1().rounded_br(RADIUS)).on_click(
            cx.listener(move |view, _, window, cx| view.remove(path.clone(), window, cx)),
        );
        let date = match &item.at {
            Some(at) => friendly(at, now),
            None => entry.timestamp.clone(),
        };
        div()
            .id(SharedString::from(&entry.path))
            .role(Role::ListItem)
            .aria_label(format!("{name}, {date}"))
            .track_focus(&item.focus)
            .min_w_0()
            .border_1()
            .border_color(look.border)
            .rounded(RADIUS)
            .child(preview(item, look))
            .child(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(look.muted)
                            .child(date),
                    ),
            )
            .child(
                div()
                    .h(HEIGHT)
                    .flex()
                    .border_t_1()
                    .border_color(look.border)
                    .child(show)
                    .children(copy)
                    .child(remove),
            )
    }

    fn body(
        &self,
        shown: &[&Item],
        look: Look,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if self.list == List::Loading {
            return None;
        }
        if self.list == List::Unreadable {
            let button = plain("Open save folder", look).on_click(|_, _, cx| {
                cx.open_with_system(&cx.global::<Theme>().0.save_directory);
            });
            return Some(middle(
                "The history list can’t be read",
                "Your screenshots and recordings are still in the save folder.",
                button,
                look,
            ));
        }
        if self.items.is_empty() {
            let button = enabled(cell("Take a screenshot", look), Fill::Solid, look)
                .on_click(cx.listener(|view, _, window, cx| view.take_screenshot(window, cx)));
            return Some(middle(
                "Nothing captured yet",
                format!("Press {SHORTCUT} to take a screenshot."),
                button.child("Take a screenshot"),
                look,
            ));
        }
        if shown.is_empty() {
            let query = self.query(cx);
            if query.is_empty() {
                let button =
                    plain("Show all types", look).on_click(cx.listener(|view, _, _, cx| {
                        view.types.update(cx, |types, cx| types.pick(0, cx));
                    }));
                return Some(middle(
                    format!("No {} in the list", TYPES[self.type_picked].to_lowercase()),
                    "Show all types to see the rest.",
                    button,
                    look,
                ));
            }
            let button =
                plain("Clear search", look).on_click(cx.listener(|view, _, window, cx| {
                    view.search.update(cx, |search, cx| {
                        search.set_value("", window, cx);
                        search.focus(window, cx);
                    });
                    view.show_from_top(cx);
                }));
            return Some(middle(
                format!("No match for “{query}”"),
                "Try another name, or show all types.",
                button,
                look,
            ));
        }
        let now = ZonedDateTime::now();
        let columns = (window.viewport_size().width - px(28.)) / px(212.);
        Some(
            div()
                .id("items")
                .role(Role::List)
                .aria_label("History")
                .size_full()
                .p(px(20.))
                .grid()
                .grid_cols(columns as u16)
                .content_start()
                .gap(px(12.))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(shown.iter().map(|item| self.card(item, &now, look, cx)))
                .into_any_element(),
        )
    }

    fn foot(&self, shown: usize, look: Look, cx: &Context<Self>) -> impl IntoElement {
        let total = self.items.len();
        let (role, color, text) = match self.problem {
            Some(problem) => (Role::Alert, look.bad, problem.into()),
            None if self.list == List::Read => (Role::Status, look.muted, count(shown, total)),
            None => (Role::Status, look.muted, String::new()),
        };
        let label = match total {
            _ if !self.asking => "Clear list".into(),
            0 => "Clear the list?".into(),
            _ => format!("Clear {}?", count(total, total)),
        };
        let clear = cell("Clear list", look)
            .border_l_1()
            .border_color(look.line);
        let clear = if total == 0 && self.list != List::Unreadable {
            disabled(clear.child(label)).into_any_element()
        } else {
            enabled(clear, fill(self.asking), look)
                .aria_label(label.clone())
                .when(self.asking, |clear| clear.text_color(look.bad))
                .child(label)
                .on_click(cx.listener(Self::clear))
                .on_mouse_down_out(cx.listener(|view, _, _, cx| view.stop_asking(cx)))
                .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                    if !["enter", "space"].contains(&event.keystroke.key.as_str()) {
                        view.stop_asking(cx);
                    }
                }))
                .into_any_element()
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
                    .role(role)
                    .aria_label(text.clone())
                    .flex_1()
                    .min_w_0()
                    .px(px(20.))
                    .truncate()
                    .text_color(color)
                    .child(text),
            )
            .child(clear)
    }
}

impl Content for History {}

impl Render for History {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(window, cx);
        let searching = self.search.focus_handle(cx).is_focused(window);
        let search = field(&self.search, "Search", look, cx);
        let shown = self.shown(cx);
        let menu = |menu: &Entity<Dropdown>| {
            div()
                .border_l_1()
                .border_color(look.line)
                .child(menu.clone())
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "tab" {
                    cx.defer_in(window, |view, window, cx| view.show_focused(window, cx));
                }
            }))
            .child(
                div()
                    .h(HEIGHT)
                    .flex_none()
                    .flex()
                    .border_b_1()
                    .border_color(look.line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .when(searching, |search| search.shadow(look.focus_ring()))
                            .child(search),
                    )
                    .child(menu(&self.types))
                    .child(menu(&self.order)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .children(self.body(&shown, look, window, cx)),
            )
            .child(self.foot(shown.len(), look, cx))
    }
}

fn preview(item: &Item, look: Look) -> impl IntoElement {
    let note = match item.file {
        File::Missing => Some("File not found"),
        File::Unfinished => Some("Unfinished recording"),
        File::Ready if item.is_picture && item.thumbnail.is_none() => Some("No preview"),
        File::Unchecked | File::Ready => None,
    };
    let picture = item.thumbnail.clone().filter(|_| item.file == File::Ready);
    let play = (item.file == File::Ready && !item.is_picture).then(|| {
        div()
            .absolute()
            .size(px(38.))
            .rounded_full()
            .bg(black().opacity(2. / 3.))
            .flex()
            .items_center()
            .justify_center()
            .child(svg().data(PLAY).size(px(18.)).text_color(white()))
    });
    div()
        .relative()
        .h(px(124.))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .rounded_t(RADIUS - px(1.))
        .bg(look.under)
        .border_b_1()
        .border_color(look.border)
        .text_color(look.muted)
        .children(picture.map(|picture| {
            div().absolute().inset(px(-1.)).child(
                img(picture)
                    .size_full()
                    .rounded_t(RADIUS)
                    .object_fit(ObjectFit::Cover),
            )
        }))
        .children(play)
        .children(note)
}

fn plain(label: &'static str, look: Look) -> Stateful<Div> {
    enabled(cell(label, look), Fill::Plain, look)
        .border_1()
        .border_color(look.border)
        .child(label)
}

fn middle(
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    button: Stateful<Div>,
    look: Look,
) -> AnyElement {
    div()
        .size_full()
        .px(px(20.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .text_color(look.muted)
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(look.text)
                .child(title.into()),
        )
        .child(text.into())
        .child(button.mt(px(12.)).rounded(RADIUS))
        .into_any_element()
}

fn count(shown: usize, total: usize) -> String {
    let items = if total == 1 { "item" } else { "items" };
    if shown == total {
        format!("{total} {items}")
    } else {
        format!("{shown} of {total} {items}")
    }
}

fn friendly(at: &ZonedDateTime, now: &ZonedDateTime) -> String {
    let format = if at.date() == now.date() {
        "Today, %H:%M"
    } else if now.date().yesterday().is_ok_and(|day| day == at.date()) {
        "Yesterday, %H:%M"
    } else if at.year() == now.year() {
        "%-d %b, %H:%M"
    } else {
        "%-d %b %Y, %H:%M"
    };
    at.strftime(format).to_string()
}

fn check(path: &str) -> File {
    if matches!(Path::new(path).try_exists(), Ok(false)) {
        File::Missing
    } else if is_incomplete_mp4(path) {
        File::Unfinished
    } else {
        File::Ready
    }
}

fn copy_file(path: &str, copy: Copy) -> Result<(), &'static str> {
    let read = || ImageReader::open(path)?.with_guessed_format()?.decode();
    let image = read().map_err(|error| {
        tracing::error!("Could not read {path}: {error}");
        "Couldn’t copy. The picture can’t be read."
    })?;
    copy(&image.into()).map_err(|error| {
        tracing::error!("Could not copy {path}: {error}");
        "Couldn’t copy. Another app may be using the clipboard."
    })
}
