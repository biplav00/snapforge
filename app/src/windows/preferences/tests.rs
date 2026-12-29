use std::fs;
use std::path::Path;

use gpui::{
    AppContext, Entity, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point,
    px, size,
};
use serde_json::Value;
use snapforge_storage::config::AppConfig;
use tempfile::TempDir;

use super::{PAGES, Page, Preferences};
use crate::logs::{Log, Logs};
use crate::windows::{Frame, Kind, Open, Theme, may_quit};

const CMD: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};
const TOP: f32 = if cfg!(target_os = "macos") { 32. } else { 0. };

struct Test<'a> {
    view: Entity<Preferences>,
    folder: TempDir,
    cx: &'a mut VisualTestContext,
}

fn open<'a>(config: &str, cx: &'a mut TestAppContext) -> Test<'a> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.json");
    fs::write(&path, config).unwrap();
    let config = AppConfig::load_from(&path).unwrap();
    cx.update(|cx| {
        gpui_kit::base::init(cx);
        cx.set_global(Theme(config));
        cx.set_global(Logs(Log::new(folder.path())));
    });
    let mut view = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let content = cx.new(|cx| {
            let mut view = Preferences::new(window, cx);
            view.path = path;
            view
        });
        view = Some(content.clone());
        Frame::new(Kind::Preferences, content, window, cx)
    });
    cx.simulate_resize(size(px(620.), px(580.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let mut test = Test {
        view: view.unwrap(),
        folder,
        cx,
    };
    test.frame();
    test
}

impl Test<'_> {
    fn click(&mut self, x: f32, y: f32) {
        self.cx
            .simulate_click(point(px(x), px(TOP + y)), Modifiers::default());
        self.cx.run_until_parked();
    }

    fn page(&mut self, page: Page) {
        let index = PAGES.iter().position(|(other, _)| *other == page).unwrap();
        let width = 620. / PAGES.len() as f32;
        self.click(width * (index as f32 + 0.5), 16.);
        self.read(|view| assert_eq!(view.page, page));
    }

    fn save(&mut self) {
        self.click(560., 564. - TOP);
    }

    fn frame(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.cx.simulate_keystrokes(key);
            let keystroke = Keystroke::parse(key.to_string().leak()).unwrap();
            self.cx.simulate_event(KeyUpEvent { keystroke });
            self.frame();
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&Preferences) -> R) -> R {
        self.view.read_with(self.cx, |view, _| read(view))
    }

    fn stored(&self) -> Value {
        let bytes = fs::read(self.folder.path().join("config.json")).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn record(&mut self, id: &str) {
        let row = super::shortcuts::rows()
            .iter()
            .position(|row| row.id == id)
            .unwrap();
        self.view.update_in(self.cx, |view, window, cx| {
            view.changes[row].focus(window, cx);
        });
        self.frame();
        self.keys("enter");
        self.read(|view| assert!(view.recording.is_some()));
    }
}

#[gpui::test]
fn choices_and_switches_are_saved_and_change_the_theme(cx: &mut TestAppContext) {
    let mut test = open(r#"{"jpg_quality":42,"mine":true}"#, cx);
    test.click(502., 179.);
    test.keys("left left left");
    test.click(571., 269.);
    test.read(|view| {
        assert_eq!(view.draft.extra["theme"], "Dark");
        assert!(!view.draft.auto_copy_clipboard);
        assert!(view.status.is_none());
    });
    assert!(test.stored().get("theme").is_none(), "saved too early");
    test.save();
    test.read(|view| assert_eq!(view.status, Some(Ok(()))));
    let stored = test.stored();
    assert_eq!(stored["theme"], "Dark");
    assert_eq!(stored["auto_copy_clipboard"], false);
    assert_eq!(stored["jpg_quality"], 42);
    assert_eq!(stored["mine"], true);
    let theme = |cx: &mut gpui::App| cx.global::<Theme>().0.extra["theme"].clone();
    assert_eq!(test.cx.update(|_, cx| theme(cx)), "Dark");
}

#[gpui::test]
fn the_keyboard_moves_between_tabs_and_fields(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.keys("tab right right enter");
    test.read(|view| assert_eq!(view.page, Page::Recording));
    test.keys("tab right tab tab tab space");
    test.read(|view| {
        let recording = serde_json::to_value(&view.draft.recording).unwrap();
        assert_eq!(recording["format"], "Gif");
        assert_eq!(recording["show_clicks"], true);
    });
}

#[gpui::test]
fn bad_values_are_explained_and_kept(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.click(200., 97.);
    test.keys(&format!("{CMD}-a"));
    test.cx.simulate_input("pictures");
    test.page(Page::Logs);
    test.save();
    test.read(|view| {
        assert_eq!(view.page, Page::General);
        assert!(matches!(&view.status, Some(Err(why)) if why.contains("save folder")));
    });
    assert_eq!(test.stored(), serde_json::json!({}));
    test.click(200., 97.);
    test.keys(&format!("{CMD}-a"));
    test.cx.simulate_input("~/Shots");
    test.page(Page::Screenshots);
    test.click(200., 279.);
    test.keys(&format!("{CMD}-a"));
    test.cx.simulate_input("a/b");
    test.save();
    test.read(|view| {
        assert_eq!(view.draft.filename_pattern, "a/b");
        assert!(matches!(&view.status, Some(Err(why)) if why.contains("file name")));
    });
    test.click(200., 279.);
    test.keys("backspace backspace");
    test.save();
    let stored = test.stored();
    assert_eq!(stored["filename_pattern"], "a");
    let folder = stored["save_directory"].as_str().unwrap();
    assert!(
        Path::new(folder).ends_with("Shots") && !folder.contains('~'),
        "{folder}"
    );
}

#[gpui::test]
fn a_failed_save_keeps_the_edits(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.click(571., 269.);
    let path = test.folder.path().join("config.json");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    test.save();
    test.read(|view| {
        assert!(matches!(view.status, Some(Err(_))));
        assert!(!view.draft.auto_copy_clipboard);
        assert!(view.saved.auto_copy_clipboard);
    });
}

#[gpui::test]
fn a_new_shortcut_is_recorded_and_a_clash_blocks_saving(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.page(Page::Hotkeys);
    test.record("preferences");
    test.keys("shift-p");
    test.read(|view| assert!(view.recording.is_some(), "a plain letter was accepted"));
    test.keys("escape");
    test.read(|view| {
        assert!(view.recording.is_none());
        assert!(view.draft.extra.is_empty());
    });
    test.record("history");
    test.keys(&format!("{CMD}-shift-r"));
    test.save();
    test.read(|view| {
        assert!(matches!(&view.status, Some(Err(why)) if why.contains("Record and History")));
    });
    assert_eq!(test.stored(), serde_json::json!({}));
    test.record("history");
    test.keys(&format!("{CMD}-w"));
    test.record("large");
    test.keys("space");
    test.save();
    let hotkeys = &test.stored()["hotkeys"];
    assert_eq!(hotkeys["global"]["history"], "Cmd+W");
    assert_eq!(hotkeys["sizes"]["large"], "Space");
}

#[gpui::test]
fn tabbing_down_the_shortcuts_scrolls_them_into_view(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.page(Page::Hotkeys);
    for _ in 0..26 {
        test.keys("tab");
    }
    let focused = test.cx.update(|window, cx| window.focused(cx));
    test.read(|view| {
        assert_eq!(view.changes.last(), focused.as_ref());
        assert!(view.scroll.offset().y < px(-300.), "{:?}", view.scroll);
    });
}

#[gpui::test]
fn quitting_with_changes_asks_first(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.cx.update(|window, cx| {
        let window = Some(window.window_handle());
        cx.set_global(Open([(Kind::Preferences, window)].into()));
    });
    assert!(test.cx.cx.update(may_quit), "asked with nothing to save");
    test.click(571., 269.);
    assert!(!test.cx.cx.update(may_quit));
    test.cx.simulate_prompt_answer("Don’t save");
    test.cx.run_until_parked();
    assert!(test.cx.cx.update(may_quit));
}

#[gpui::test]
fn closing_with_changes_asks_first(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    assert!(test.cx.simulate_close(), "asked with nothing to save");
    test.click(571., 269.);
    assert!(!test.cx.simulate_close());
    test.cx.simulate_prompt_answer("Keep editing");
    test.cx.run_until_parked();
    test.read(|view| assert!(!view.draft.auto_copy_clipboard));
    test.cx.update(gpui::Window::blur);
    test.frame();
    test.keys(&format!("{CMD}-w"));
    assert!(test.cx.has_pending_prompt());
    test.cx.simulate_prompt_answer("Save settings");
    test.cx.run_until_parked();
    assert_eq!(test.cx.windows().len(), 0);
    assert_eq!(test.stored()["auto_copy_clipboard"], false);
}

#[gpui::test]
fn log_lines_appear_and_are_filtered(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.page(Page::Logs);
    let log = test.cx.update(|_, cx| cx.global::<Logs>().0.clone());
    tracing::subscriber::with_default(log, || {
        tracing::info!("Saved a.png");
        tracing::error!("Could not copy");
    });
    let shown = |test: &mut Test| {
        test.cx.run_until_parked();
        let logs = test.read(|view| view.logs.clone());
        logs.read_with(test.cx, |view, _| view.shown())
    };
    assert_eq!(shown(&mut test), 2);
    test.click(100., 68.);
    test.cx.simulate_input("COPY");
    assert_eq!(shown(&mut test), 1);
    test.click(565., 68.);
    test.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    assert_eq!(shown(&mut test), 0);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn the_permission_buttons_open_the_right_page(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    test.page(Page::Permissions);
    for (y, page) in [(105., "ScreenCapture"), (203., "ListenEvent")] {
        test.click(540., y);
        let url = test.cx.opened_url().unwrap();
        assert!(url.ends_with(&format!("Privacy_{page}")), "{url}");
    }
}

#[gpui::test]
fn a_browsed_folder_fills_the_field_and_is_saved(cx: &mut TestAppContext) {
    let mut test = open("{}", cx);
    let chosen = test.folder.path().to_path_buf();
    test.click(565., 97.);
    let answer = chosen.clone();
    test.cx
        .simulate_path_prompt_response(move |_| Some(vec![answer]));
    test.cx.run_until_parked();
    test.save();
    assert_eq!(test.stored()["save_directory"], chosen.to_str().unwrap());
}

#[gpui::test]
fn reset_all_waits_for_save(cx: &mut TestAppContext) {
    let mut test = open(r#"{"hotkeys":{"tools":{"arrow":"Q"}}}"#, cx);
    test.page(Page::Hotkeys);
    test.record("large");
    test.keys("escape");
    test.keys("tab enter");
    let arrow = |config: &AppConfig| {
        let rows = super::shortcuts::rows();
        let row = rows.iter().find(|row| row.id == "arrow").unwrap();
        row.chord(config).unwrap().label()
    };
    test.read(|view| assert_eq!(arrow(&view.draft), "A"));
    assert_eq!(test.stored()["hotkeys"]["tools"]["arrow"], "Q");
    test.save();
    let path = test.folder.path().join("config.json");
    assert_eq!(arrow(&AppConfig::load_from(&path).unwrap()), "A");
}
