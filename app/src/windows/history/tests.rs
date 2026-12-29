use std::path::Path;

use gpui::{
    KeyUpEvent, Keystroke, Modifiers, Pixels, TestAppContext, VisualTestContext, point, size,
};
use image::Rgba;
use jiff::civil::date;
use snapforge_storage::config::AppConfig;
use tempfile::TempDir;

use super::*;
use crate::windows::Frame;
use crate::windows::Kind;

const TOP: f32 = if cfg!(target_os = "macos") { 32. } else { 0. };

struct Test<'a> {
    folder: TempDir,
    view: Entity<History>,
    cx: &'a mut VisualTestContext,
}

fn copied(image: &RgbaImage) -> Result<(), ClipboardError> {
    assert_eq!(image.dimensions(), (30, 20));
    assert_eq!(image.get_pixel(29, 19).0, [1, 2, 3, 255]);
    Ok(())
}

fn busy(_: &RgbaImage) -> Result<(), ClipboardError> {
    Err(ClipboardError::SetFailed("busy".into()))
}

fn picture(path: &Path, width: u32, height: u32) {
    let image = RgbaImage::from_pixel(width, height, Rgba([1, 2, 3, 255]));
    image.save(path).unwrap();
}

fn save_list(folder: &Path, names: &[&str]) {
    let entries = names.iter().enumerate().map(|(index, name)| HistoryEntry {
        path: folder.join(name).to_str().unwrap().into(),
        timestamp: format!("2026-01-01T10:{index:02}:00.5+02:00"),
        thumbnail_path: folder
            .join(format!("{name}.thumb.png"))
            .to_str()
            .unwrap()
            .into(),
    });
    let history = ScreenshotHistory {
        entries: entries.collect(),
    };
    let json = serde_json::to_string(&history).unwrap();
    std::fs::write(folder.join("history.json"), json).unwrap();
}

fn files(names: &[&str]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for name in names {
        picture(&folder.path().join("new.png"), 30, 20);
        std::fs::rename(folder.path().join("new.png"), folder.path().join(name)).unwrap();
        picture(&folder.path().join(format!("{name}.thumb.png")), 8, 8);
    }
    save_list(folder.path(), names);
    folder
}

fn open(folder: TempDir, copy: Copy, cx: &mut TestAppContext) -> Test<'_> {
    cx.update(gpui_kit::base::init);
    cx.update(|cx| cx.set_global(Theme(AppConfig::default())));
    let dir = folder.path().to_path_buf();
    let mut view = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let history = cx.new(|cx| History::with(dir, copy, window, cx));
        view = Some(history.clone());
        Frame::new(Kind::History, history, window, cx)
    });
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    Test {
        folder,
        view: view.unwrap(),
        cx,
    }
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(TOP + y))
}

impl Test<'_> {
    fn click(&mut self, x: f32, y: f32) {
        self.cx.simulate_click(at(x, y), Modifiers::default());
        self.cx.run_until_parked();
    }

    fn click_clear(&mut self) {
        self.click(930., 624. - TOP);
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn press_enter(&mut self) {
        let keystroke = Keystroke::parse("enter").unwrap();
        self.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(KeyUpEvent { keystroke });
        self.cx.run_until_parked();
    }

    fn names(&mut self) -> Vec<String> {
        self.view.update(self.cx, |view, cx| {
            view.shown(cx)
                .iter()
                .map(|item| item.name.clone())
                .collect()
        })
    }

    fn read<R>(&mut self, read: impl FnOnce(&History) -> R) -> R {
        self.view.read_with(self.cx, |view, _| read(view))
    }

    fn spoken(&mut self) -> String {
        self.cx.simulate_accessibility_activation();
        self.cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.debug_a11y_tree_json().unwrap()
        })
    }

    fn has(&self, name: &str) -> bool {
        self.folder.path().join(name).exists()
    }
}

#[test]
fn dates_are_friendly() {
    let zoned = |at: jiff::civil::DateTime| at.to_zoned_datetime(TimeZone::UTC).unwrap();
    let now = zoned(date(2026, 1, 1).at(0, 5, 0, 0));
    for (at, expected) in [
        (date(2026, 1, 1).at(0, 2, 0, 0), "Today, 00:02"),
        (date(2025, 12, 31).at(23, 59, 0, 0), "Yesterday, 23:59"),
        (date(2025, 12, 30).at(9, 3, 0, 0), "30 Dec 2025, 09:03"),
        (date(2026, 3, 4).at(9, 3, 0, 0), "4 Mar, 09:03"),
    ] {
        assert_eq!(friendly(&zoned(at), &now), expected);
    }
}

#[test]
fn counts_read_well() {
    assert_eq!(count(7, 7), "7 items");
    assert_eq!(count(0, 7), "0 of 7 items");
    assert_eq!(count(1, 1), "1 item");
}

#[gpui::test]
fn search_type_and_order_work_together(cx: &mut TestAppContext) {
    let folder = files(&["a.png", "Рахунок.JPG", "clip.gif"]);
    let mut test = open(folder, copied, cx);
    assert_eq!(test.names(), ["clip.gif", "Рахунок.JPG", "a.png"]);

    test.click(100., 16.);
    test.cx.simulate_input("рах");
    assert_eq!(test.names(), ["Рахунок.JPG"]);
    let types = test.read(|view| view.types.clone());
    types.update(test.cx, |types, cx| types.pick(2, cx));
    test.cx.run_until_parked();
    assert_eq!(test.names().len(), 0);
    assert!(test.spoken().contains("0 of 3 items"));

    test.view.update(test.cx, |view, cx| {
        let search = view.search.clone();
        cx.defer(move |cx| {
            let window = cx.windows()[0];
            let _ = window.update(cx, |_, window, cx| {
                search.update(cx, |search, cx| search.set_value("", window, cx));
            });
        });
    });
    types.update(test.cx, |types, cx| types.pick(0, cx));
    let order = test.read(|view| view.order.clone());
    order.update(test.cx, |order, cx| order.pick(1, cx));
    test.cx.run_until_parked();
    assert_eq!(test.names(), ["a.png", "Рахунок.JPG", "clip.gif"]);
}

#[gpui::test]
fn remove_and_clear_only_change_the_list(cx: &mut TestAppContext) {
    let mut test = open(files(&["a.png", "b.png", "c.png"]), copied, cx);
    test.click(210., 245.);
    assert_eq!(test.names(), ["b.png", "a.png"]);
    assert!(test.has("c.png"));
    assert!(!test.has("c.png.thumb.png"));

    test.click_clear();
    assert_eq!(test.names().len(), 2, "one click cleared the list");
    assert!(test.spoken().contains("Clear 2 items?"));
    test.click(500., 500.);
    assert!(!test.read(|view| view.asking));

    test.click_clear();
    test.click_clear();
    assert_eq!(test.names().len(), 0);
    assert!(test.has("a.png") && test.has("b.png"));
    let saved = ScreenshotHistory::load_in(test.folder.path()).unwrap();
    assert!(saved.entries.is_empty());
}

#[gpui::test]
fn a_double_click_does_not_clear(cx: &mut TestAppContext) {
    let mut test = open(files(&["a.png"]), copied, cx);
    let position = at(930., 624. - TOP);
    for click_count in [1, 2] {
        test.cx.simulate_event(gpui::MouseDownEvent {
            position,
            click_count,
            ..Default::default()
        });
        test.cx.simulate_event(gpui::MouseUpEvent {
            position,
            click_count,
            ..Default::default()
        });
    }
    test.cx.run_until_parked();
    assert_eq!(test.names(), ["a.png"]);
}

#[gpui::test]
fn copy_reads_the_full_picture_and_explains_a_failure(cx: &mut TestAppContext) {
    let mut test = open(files(&["a.png"]), copied, cx);
    test.click(130., 245.);
    assert_eq!(test.read(|view| view.problem), None);

    test.view.update(test.cx, |view, _| view.copy = busy);
    test.click(130., 245.);
    let problem = "Couldn’t copy. Another app may be using the clipboard.";
    assert_eq!(test.read(|view| view.problem), Some(problem));

    std::fs::write(test.folder.path().join("a.png"), "not a picture").unwrap();
    test.click(130., 245.);
    let problem = "Couldn’t copy. The picture can’t be read.";
    assert_eq!(test.read(|view| view.problem), Some(problem));
    assert!(test.spoken().contains(problem));
}

#[gpui::test]
fn a_failed_remove_keeps_the_item(cx: &mut TestAppContext) {
    let mut test = open(files(&["a.png"]), copied, cx);
    let list = test.folder.path().join("history.json");
    std::fs::remove_file(&list).unwrap();
    std::fs::create_dir(&list).unwrap();
    test.click(210., 245.);
    assert_eq!(test.names(), ["a.png"]);
    let problem = "Couldn’t remove it. The history list can’t be changed.";
    assert_eq!(test.read(|view| view.problem), Some(problem));
}

#[gpui::test]
fn an_unreadable_list_is_not_shown_as_empty(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("history.json")).unwrap();
    let mut test = open(folder, copied, cx);
    assert!(test.read(|view| view.list == List::Unreadable));
    assert!(test.spoken().contains("Open save folder"));
}

#[gpui::test]
fn each_file_is_checked(cx: &mut TestAppContext) {
    let folder = files(&["gone.png", "फोटो.png", "cut.mp4", "plain.png"]);
    std::fs::remove_file(folder.path().join("gone.png")).unwrap();
    std::fs::write(folder.path().join("plain.png.thumb.png"), "half").unwrap();
    std::fs::write(folder.path().join("cut.mp4"), "short").unwrap();
    let mut test = open(folder, copied, cx);
    let found = test.read(|view| {
        let state = |item: &Item| (item.file, item.thumbnail.is_some());
        view.items.iter().map(state).collect::<Vec<_>>()
    });
    let expected = [
        (File::Missing, true),
        (File::Ready, true),
        (File::Unfinished, true),
        (File::Ready, false),
    ];
    assert!(found == expected);
    let spoken = test.spoken();
    assert!(spoken.contains("Copy फोटो.png"));
    assert!(!spoken.contains("Copy cut.mp4"));
}

#[gpui::test]
fn a_new_thumbnail_appears_by_itself(cx: &mut TestAppContext) {
    let folder = files(&["a.png"]);
    let list = folder.path().join("history.json");
    let mut history = ScreenshotHistory::load_in(folder.path()).unwrap();
    history.entries[0].timestamp = Timestamp::now().to_string();
    std::fs::write(list, serde_json::to_string(&history).unwrap()).unwrap();
    let thumbnail = folder.path().join("a.png.thumb.png");
    std::fs::remove_file(&thumbnail).unwrap();

    let mut test = open(folder, copied, cx);
    assert!(test.read(|view| view.items[0].thumbnail.is_none()));
    picture(&thumbnail, 8, 8);
    test.cx.executor().advance_clock(Duration::from_secs(1));
    test.cx.run_until_parked();
    assert!(test.read(|view| view.items[0].thumbnail.is_some()));
}

#[gpui::test]
fn coming_back_shows_new_items_and_keeps_the_search(cx: &mut TestAppContext) {
    let mut test = open(files(&["a1.png", "b.png"]), copied, cx);
    test.click(100., 16.);
    test.cx.simulate_input("a");
    test.cx.deactivate_window();
    save_list(test.folder.path(), &["a1.png", "b.png", "a2.png"]);
    test.cx.update(|window, _| window.activate_window());
    test.cx.run_until_parked();
    assert_eq!(test.names(), ["a2.png", "a1.png"]);
}

#[gpui::test]
fn the_keyboard_reaches_every_card(cx: &mut TestAppContext) {
    let names: Vec<_> = (0..40).map(|index| format!("{index}.png")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let mut test = open(files(&names), copied, cx);
    test.keys("tab tab tab");
    test.keys(&"tab ".repeat(39 * 3 + 3));
    let scrolled = test.read(|view| view.scroll.offset().y);
    assert!(scrolled < px(-1000.), "{scrolled:?}");

    test.press_enter();
    assert_eq!(test.names().last().unwrap(), "1.png");
    test.press_enter();
    assert!(test.read(|view| view.asking));
    test.keys("shift-tab");
    assert!(!test.read(|view| view.asking));
    assert_eq!(test.names().len(), 39);

    test.view.update(test.cx, |view, _| view.items.clear());
    test.view.update(test.cx, |_, cx| cx.notify());
    test.cx.run_until_parked();
    test.keys("tab");
    test.cx.simulate_input("x");
    assert_eq!(test.view.update(test.cx, |view, cx| view.query(cx)), "x");
}

#[gpui::test]
fn taking_a_screenshot_closes_the_window_first(cx: &mut TestAppContext) {
    let mut test = open(tempfile::tempdir().unwrap(), copied, cx);
    let spoken = test.spoken();
    assert!(spoken.contains("Take a screenshot"));
    test.click(480., 340.);
    assert_eq!(test.cx.windows().len(), 0);
}
