use gpui::{App, SystemNotification};

use crate::windows::Theme;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Saved { file: String, copied: bool },
    Copied,
    SavedNotCopied,
    ShortcutsTaken(Vec<String>),
    RecordingSaved { file: String, copied: bool },
    RecordingCut,
    RecordingLost(String),
    ClicksHidden,
}

impl Notice {
    fn is_problem(&self) -> bool {
        !matches!(
            self,
            Notice::Saved { .. } | Notice::Copied | Notice::RecordingSaved { .. }
        )
    }

    fn text(&self) -> (&'static str, String) {
        match self {
            Notice::Saved { file, copied: true } => {
                ("Screenshot saved", format!("{file}, also copied"))
            }
            Notice::Saved { file, .. } => ("Screenshot saved", file.clone()),
            Notice::RecordingSaved { file, copied: true } => {
                ("Recording saved", format!("{file}, also copied"))
            }
            Notice::RecordingSaved { file, .. } => ("Recording saved", file.clone()),
            Notice::RecordingCut => (
                "Recording stopped early",
                "The part recorded so far was kept.".into(),
            ),
            Notice::RecordingLost(why) => ("The recording wasn’t saved", why.clone()),
            Notice::ClicksHidden => (
                "Clicks won’t show in the recording",
                if cfg!(windows) {
                    "Windows blocked the click tracker. The recording itself is fine.".into()
                } else {
                    "Allow Snapforge under Input Monitoring in System Settings.".into()
                },
            ),
            Notice::Copied => ("Copied to the clipboard", "No file was saved".into()),
            Notice::SavedNotCopied => (
                "Saved, but not copied",
                "Another app is using the clipboard. The file is in your save folder.".into(),
            ),
            Notice::ShortcutsTaken(keys) => match keys.as_slice() {
                [key] => (
                    "Shortcut not available",
                    format!("{key} is used by another app. Change it in Preferences."),
                ),
                _ => (
                    "Shortcuts not available",
                    format!(
                        "{} are used by other apps. Change them in Preferences.",
                        keys.join(", ")
                    ),
                ),
            },
        }
    }
}

pub fn show(notice: &Notice, cx: &App) {
    if !notice.is_problem() && !cx.global::<Theme>().0.show_notification {
        return;
    }
    let (title, body) = notice.text();
    let tag = match notice {
        Notice::ShortcutsTaken(_) => "shortcuts",
        Notice::ClicksHidden => "clicks",
        _ => "capture",
    };
    cx.show_system_notification(SystemNotification {
        tag: tag.into(),
        title: title.into(),
        body: body.into(),
        actions: Vec::new(),
    });
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use snapforge_storage::config::AppConfig;

    use super::*;

    #[gpui::test]
    fn the_setting_hides_good_news_but_not_problems(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_app_identity("test", "Test"));
        let saved = Notice::Saved {
            file: "shot.png".into(),
            copied: true,
        };
        for (on, expected) in [
            (true, vec!["Screenshot saved", "Saved, but not copied"]),
            (false, vec!["Saved, but not copied"]),
        ] {
            let before = cx.shown_system_notifications().len();
            cx.update(|cx| {
                cx.set_global(Theme(AppConfig {
                    show_notification: on,
                    ..AppConfig::default()
                }));
                show(&saved, cx);
                show(&Notice::SavedNotCopied, cx);
            });
            let shown = cx.shown_system_notifications().split_off(before);
            let titles: Vec<_> = shown.iter().map(|shown| shown.title.to_string()).collect();
            assert_eq!(titles, expected);
        }
    }

    #[test]
    fn one_or_more_taken_shortcuts_read_well() {
        let text = |keys: &[&str]| {
            Notice::ShortcutsTaken(keys.iter().map(ToString::to_string).collect())
                .text()
                .1
        };
        assert_eq!(
            text(&["⇧⌘S"]),
            "⇧⌘S is used by another app. Change it in Preferences."
        );
        assert_eq!(
            text(&["⇧⌘S", "⇧⌘F"]),
            "⇧⌘S, ⇧⌘F are used by other apps. Change them in Preferences."
        );
    }
}
