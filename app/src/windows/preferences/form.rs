use gpui::{
    AnyElement, Axis, BoxShadow, Context, Div, FontWeight, SharedString, Window, div, prelude::*,
    px, relative, white,
};
use gpui_kit::base::slider::{Slider, SliderThumb, SliderTrack};
use gpui_kit::base::{Radio, RadioGroup, Switch};
use snapforge_core::CaptureFormat;
use snapforge_storage::config::{AppConfig, RecordingFormat, RecordingQuality, is_file_name};

use super::{Preferences, settings_page};
use crate::look::{HEIGHT, Look, MONO, RADIUS};
use crate::overlay::finish::file_name;
use crate::windows::controls::{Fill, cell, enabled, field};

const INNER_RADIUS: gpui::Pixels = px(3.);
const THEMES: [&str; 3] = ["Auto", "Light", "Dark"];
const FRAME_RATES: [u32; 5] = [10, 15, 24, 30, 50];

pub fn choice_cell<E: InteractiveElement + Styled>(cell: E, selected: bool, look: Look) -> E {
    let cell = cell
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .h_full()
        .line_height(px(20.))
        .focus_visible(|style| style.shadow(look.focus_ring()));
    if selected {
        cell.bg(look.selected).text_color(look.text)
    } else {
        cell.text_color(look.muted)
            .hover(|style| style.bg(look.hover).text_color(look.text))
    }
}

pub fn heading(title: &'static str) -> Div {
    div()
        .mb(px(8.))
        .font_weight(FontWeight::MEDIUM)
        .child(title)
}

fn section(title: &'static str, content: impl IntoElement) -> Div {
    div().mb(px(20.)).child(heading(title)).child(content)
}

fn hint(text: impl Into<SharedString>, look: Look) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(look.muted)
        .child(text.into())
}

pub fn frame(look: Look) -> Div {
    div().border_1().border_color(look.border).rounded(RADIUS)
}

fn row(look: Look, first: bool, title: impl IntoElement, note: &'static str) -> Div {
    div()
        .flex()
        .min_h(HEIGHT)
        .when(!first, |row| row.border_t_1().border_color(look.border))
        .child(
            div()
                .flex_1()
                .px(px(12.))
                .py(px(6.))
                .child(title)
                .when(!note.is_empty(), |text| text.child(hint(note, look))),
        )
}

fn permission(allowed: bool, note: &'static str, page: &'static str, look: Look) -> Div {
    let (text, color) = if allowed {
        ("Allowed", look.good)
    } else {
        ("Not allowed", look.warn)
    };
    let title = div().text_color(color).child(text);
    let open = format!("Open System Settings, {note}");
    frame(look).child(
        row(look, true, title, note).child(
            enabled(cell(open, look), Fill::Plain, look)
                .rounded_r(INNER_RADIUS)
                .border_l_1()
                .border_color(look.border)
                .on_click(settings_page(page))
                .child("Open System Settings"),
        ),
    )
}

impl Preferences {
    fn choice(
        title: &'static str,
        options: Vec<(SharedString, bool)>,
        look: Look,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut AppConfig, usize) + Clone + 'static,
    ) -> Div {
        let last = options.len() - 1;
        let cells = options
            .into_iter()
            .enumerate()
            .map(|(index, (name, selected))| {
                let pick = pick.clone();
                let view = cx.entity();
                let radio = Radio::new(name.clone())
                    .accessibility_label(name.clone())
                    .checked(selected)
                    .set_position(index + 1, last + 1)
                    .on_change(move |_, _, _, cx| {
                        view.update(cx, |view, cx| view.edit(cx, |config| pick(config, index)));
                    })
                    .child(name);
                choice_cell(radio, selected, look)
                    .h(HEIGHT)
                    .when(index == 0, |cell| cell.rounded_l(INNER_RADIUS))
                    .when(index == last, |cell| cell.rounded_r(INNER_RADIUS))
                    .when(index > 0, |cell| {
                        cell.border_l_1().border_color(look.border)
                    })
            });
        frame(look).child(
            RadioGroup::new(title)
                .axis(Axis::Horizontal)
                .aria_label(title)
                .flex()
                .children(cells),
        )
    }

    fn switch(
        name: &'static str,
        on: bool,
        look: Look,
        cx: &mut Context<Self>,
        set: fn(&mut AppConfig, bool),
    ) -> Div {
        let view = cx.entity();
        let ring =
            |color, spread: f32| BoxShadow::new(px(0.), px(0.), color).spread_radius(px(spread));
        let switch = Switch::new(name)
            .accessibility_label(name)
            .checked(on)
            .on_change(move |on, _, _, cx| {
                view.update(cx, |view, cx| view.edit(cx, |config| set(config, on)));
            })
            .relative()
            .w(px(32.))
            .h(px(18.))
            .rounded(px(9.))
            .bg(if on { look.focus } else { look.muted })
            .focus_visible(|style| style.shadow(vec![ring(look.focus, 4.), ring(look.surface, 2.)]))
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px(if on { 16. } else { 2. }))
                    .size(px(14.))
                    .rounded_full()
                    .bg(if on { white() } else { look.surface }),
            );
        div().flex().items_center().px(px(12.)).child(switch)
    }

    pub fn general(&mut self, look: Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let folder = frame(look)
            .flex()
            .child(field(&self.folder, "Save folder", look, cx))
            .child(
                enabled(cell("Browse", look), Fill::Plain, look)
                    .rounded_r(INNER_RADIUS)
                    .border_l_1()
                    .border_color(look.border)
                    .on_click(cx.listener(|view, _, window, cx| view.browse(window, cx)))
                    .child("Browse"),
            );
        let config = &self.draft;
        let stored = config.extra.get("theme").and_then(|theme| theme.as_str());
        let current = stored
            .filter(|theme| THEMES.contains(theme))
            .unwrap_or(THEMES[0]);
        let themes = THEMES.map(|name| (name.into(), name == current)).to_vec();
        let theme = Self::choice("Theme", themes, look, cx, |config, index| {
            config.extra.insert("theme".into(), THEMES[index].into());
        });
        let after = frame(look)
            .child(
                row(
                    look,
                    true,
                    "Auto copy to clipboard",
                    "Screenshots and finished recordings",
                )
                .child(Self::switch(
                    "Auto copy to clipboard",
                    config.auto_copy_clipboard,
                    look,
                    cx,
                    |config, on| config.auto_copy_clipboard = on,
                )),
            )
            .child(
                row(look, false, "Show notification", "").child(Self::switch(
                    "Show notification",
                    config.show_notification,
                    look,
                    cx,
                    |config, on| config.show_notification = on,
                )),
            )
            .child(
                row(look, false, "Remember last region", "").child(Self::switch(
                    "Remember last region",
                    config.remember_last_region,
                    look,
                    cx,
                    |config, on| config.remember_last_region = on,
                )),
            );
        vec![
            section("Save folder", folder).into_any_element(),
            section("Theme", theme).into_any_element(),
            section("After a capture", after).into_any_element(),
        ]
    }

    pub fn screenshots(
        &mut self,
        look: Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let is_jpg = self.draft.screenshot_format == CaptureFormat::Jpg;
        let formats = vec![("PNG".into(), !is_jpg), ("JPG".into(), is_jpg)];
        let format = Self::choice("Format", formats, look, cx, |config, index| {
            config.screenshot_format = [CaptureFormat::Png, CaptureFormat::Jpg][index];
        });
        let share = self.quality.read(cx).percentage().end;
        let focused = self.quality_focus.is_focused(window) && window.last_input_was_keyboard();
        let track = SliderTrack::new(&self.quality)
            .disabled(!is_jpg)
            .relative()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(px(8.))
                    .rounded(px(4.))
                    .bg(look.selected)
                    .child(
                        div()
                            .h_full()
                            .w(relative(share))
                            .rounded(px(4.))
                            .bg(look.solid),
                    ),
            )
            .child(
                SliderThumb::new(&self.quality)
                    .disabled(!is_jpg)
                    .absolute()
                    .left(relative(share))
                    .ml(px(-8.))
                    .size(px(16.))
                    .rounded_full()
                    .bg(look.solid),
            );
        let slider = Slider::new(&self.quality)
            .accessibility_label("JPG quality")
            .disabled(!is_jpg)
            .when(is_jpg, |slider| slider.track_focus(&self.quality_focus))
            .flex_1()
            .h(HEIGHT - px(2.))
            .px(px(16.))
            .rounded_l(INNER_RADIUS)
            .when(focused, |slider| slider.shadow(look.focus_ring()))
            .child(track);
        let quality = div()
            .child(
                frame(look)
                    .flex()
                    .when(!is_jpg, |row| row.opacity(0.4))
                    .child(slider)
                    .child(
                        div()
                            .w(px(40.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .border_l_1()
                            .border_color(look.border)
                            .font_family(MONO)
                            .text_size(px(12.))
                            .child(self.draft.jpg_quality.to_string()),
                    ),
            )
            .child(hint("PNG is lossless and doesn’t use this.", look).mt(px(6.)));
        let pattern = &self.draft.filename_pattern;
        let example = if is_file_name(pattern) {
            let now = jiff::ZonedDateTime::now().datetime();
            let name = file_name(pattern, self.draft.screenshot_format.extension(), now);
            hint(format!("Example: {name}"), look)
        } else {
            hint("Type a name without /, \\ or two dots in a row.", look).text_color(look.bad)
        };
        let name = div()
            .child(
                frame(look)
                    .child(field(&self.pattern, "File name pattern", look, cx).h(HEIGHT - px(2.))),
            )
            .child(example.mt(px(6.)));
        vec![
            section("Format", format).into_any_element(),
            section("JPG quality", quality).into_any_element(),
            section("File name", name).into_any_element(),
        ]
    }

    pub fn recording(&mut self, look: Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let config = &self.draft.recording;
        let is_gif = matches!(config.format, RecordingFormat::Gif);
        let formats = vec![("MP4".into(), !is_gif), ("GIF".into(), is_gif)];
        let format = Self::choice("Format", formats, look, cx, |config, index| {
            config.recording.format = [RecordingFormat::Mp4, RecordingFormat::Gif][index].clone();
        });
        let mut rates = FRAME_RATES.to_vec();
        if !rates.contains(&self.saved.recording.fps) {
            rates.push(self.saved.recording.fps);
            rates.sort_unstable();
        }
        let shown = rates
            .iter()
            .map(|rate| (rate.to_string().into(), *rate == config.fps))
            .collect();
        let rate = Self::choice("Frame rate", shown, look, cx, move |config, index| {
            config.recording.fps = rates[index];
        });
        let qualities = vec![
            (
                "Low".into(),
                matches!(config.quality, RecordingQuality::Low),
            ),
            (
                "Medium".into(),
                matches!(config.quality, RecordingQuality::Medium),
            ),
            (
                "High".into(),
                matches!(config.quality, RecordingQuality::High),
            ),
        ];
        let quality = Self::choice("Quality", qualities, look, cx, |config, index| {
            config.recording.quality = [
                RecordingQuality::Low,
                RecordingQuality::Medium,
                RecordingQuality::High,
            ][index]
                .clone();
        });
        let note = if cfg!(target_os = "macos") {
            "Needs the Input Monitoring permission"
        } else {
            ""
        };
        let clicks = row(look, true, "Show clicks while recording", note).child(Self::switch(
            "Show clicks while recording",
            config.show_clicks,
            look,
            cx,
            |config, on| config.recording.show_clicks = on,
        ));
        let limits = "Frames per second. GIF stops at 50, MP4 goes to 60.";
        let rate = div().child(rate).child(hint(limits, look).mt(px(6.)));
        vec![
            section("Format", format).into_any_element(),
            section("Frame rate", rate).into_any_element(),
            section("Quality", quality).into_any_element(),
            section("Clicks", frame(look).child(clicks)).into_any_element(),
        ]
    }

    pub fn permissions(&self, look: Look) -> Vec<AnyElement> {
        let screen = permission(
            self.allowed.screen,
            "Needed for every screenshot and recording.",
            "ScreenCapture",
            look,
        );
        let input = permission(
            self.allowed.input,
            "Only needed to show clicks in recordings.",
            "ListenEvent",
            look,
        );
        vec![
            section("Screen Recording", screen).into_any_element(),
            section("Input Monitoring", input).into_any_element(),
        ]
    }
}
