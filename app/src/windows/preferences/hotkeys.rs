use gpui::{
    AnyElement, Context, FocusHandle, Keystroke, Role, Subscription, Window, div, prelude::*, px,
};

use super::Preferences;
use super::form::{frame, heading};
use crate::hotkeys::{self, Pause};
use crate::look::{HEIGHT, Look, MONO, RADIUS};
use crate::overlay::shortcuts::{Chord, clash, rows};
use crate::windows::controls::{Fill, cell, enabled};

const HELP: &str = "Press the new keys, or Esc";

pub struct Recording {
    row: usize,
    help: Option<&'static str>,
    _keys: Subscription,
    _pause: Option<Pause>,
}

fn title(section: &str) -> &'static str {
    match section {
        "global" => "Anywhere",
        "actions" => "While drawing",
        "tools" => "Tools",
        _ => "Stroke sizes",
    }
}

impl Preferences {
    pub fn follow_focus(window: &mut Window, cx: &mut Context<Self>) -> Vec<FocusHandle> {
        let mut section = "";
        let mut place = 0;
        rows()
            .iter()
            .map(|row| {
                place += if row.section == section { 1 } else { 2 };
                section = row.section;
                let at = place;
                let handle = cx.focus_handle().tab_stop(true);
                cx.on_focus(&handle, window, move |view, _, _| {
                    view.scroll.scroll_to_item(at);
                })
                .detach();
                handle
            })
            .collect()
    }

    fn record(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let here = window.window_handle();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == here {
                cx.stop_propagation();
                let _ = view.update(cx, |view, cx| view.pressed(&event.keystroke, cx));
            }
        });
        self.recording = Some(Recording {
            row,
            help: None,
            _keys: keys,
            _pause: hotkeys::pause(cx),
        });
        cx.notify();
    }

    fn pressed(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let alone = ["shift", "control", "alt", "platform", "function"];
        if alone.contains(&key.key.as_str()) {
            return;
        }
        cx.notify();
        if key.key == "escape" && !key.modifiers.modified() {
            self.recording = None;
            return;
        }
        let chord = Chord::from(key);
        let row = rows().swap_remove(recording.row);
        recording.help = if chord.is_usable() {
            row.refuse(&chord)
        } else {
            Some("Can’t use that key. Try another, or Esc")
        };
        if recording.help.is_none() {
            self.recording = None;
            self.edit(cx, |config| row.set(&chord, config));
        }
    }

    pub fn hotkeys(&mut self, look: Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let clash = clash(&self.draft);
        let alert = clash.as_ref().map(|(text, _)| {
            let text = format!("{text} Change one of them to save.");
            div()
                .id("clash")
                .role(Role::Alert)
                .aria_label(text.clone())
                .mb(px(20.))
                .text_color(look.bad)
                .child(text)
        });
        let mut content = vec![div().children(alert).into_any_element()];
        let all = rows();
        for (index, row) in all.iter().enumerate() {
            let first = index == 0 || all[index - 1].section != row.section;
            let last = all
                .get(index + 1)
                .is_none_or(|next| next.section != row.section);
            if first {
                content.push(heading(title(row.section)).into_any_element());
            }
            let recording = self.recording.as_ref().filter(|now| now.row == index);
            let chord = row.chord(&self.draft);
            let is_bad =
                matches!((&clash, &chord), (Some((_, bad)), Some(chord)) if bad.same(chord));
            let keys = match (recording, &chord) {
                (
                    Some(Recording {
                        help: Some(why), ..
                    }),
                    _,
                ) => div().text_color(look.bad).child(*why),
                (Some(_), _) => div().child(HELP),
                (None, Some(chord)) => div()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .when(is_bad, |keys| keys.text_color(look.bad))
                    .child(chord.label()),
                (None, None) => div()
                    .text_size(px(12.))
                    .text_color(look.muted)
                    .child("Not set"),
            };
            let button = if recording.is_some() {
                "Cancel"
            } else {
                "Change"
            };
            let name = match &chord {
                Some(chord) => format!("{button} {}, {}", row.name, chord.label()),
                None => format!("{button} {}, not set", row.name),
            };
            let change = enabled(cell(row.name, look).aria_label(name), Fill::Plain, look)
                .track_focus(&self.changes[index])
                .w(px(80.))
                .border_l_1()
                .border_color(look.border)
                .when(last, |cell| cell.rounded_br(px(3.)))
                .when(first, |cell| cell.rounded_tr(px(3.)))
                .on_click(cx.listener(move |view, _, window, cx| {
                    if view.recording.as_ref().is_some_and(|now| now.row == index) {
                        view.recording = None;
                        cx.notify();
                    } else {
                        view.record(index, window, cx);
                    }
                }))
                .child(button);
            content.push(
                frame(look)
                    .rounded_none()
                    .flex()
                    .items_center()
                    .when(first, |row| row.rounded_t(RADIUS))
                    .when(!first, Styled::border_t_0)
                    .when(last, |row| row.rounded_b(RADIUS).mb(px(20.)))
                    .when(recording.is_some(), |row| row.bg(look.selected))
                    .child(div().flex_1().px(px(12.)).child(row.name))
                    .child(div().px(px(12.)).child(keys))
                    .child(change)
                    .into_any_element(),
            );
        }
        let reset = enabled(cell("Reset all", look), Fill::Plain, look)
            .text_color(look.text)
            .rounded(px(3.))
            .on_click(cx.listener(|view, _, _, cx| {
                view.recording = None;
                view.edit(cx, |config| {
                    for row in rows() {
                        row.reset(config);
                    }
                });
            }))
            .child("Reset all");
        content.push(
            div()
                .flex()
                .h(HEIGHT + px(2.))
                .child(frame(look).child(reset))
                .into_any_element(),
        );
        content
    }
}
