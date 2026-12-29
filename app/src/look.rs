use std::borrow::Cow;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, BoxShadow, Hsla, Pixels, Svg, Transformation, Window,
    WindowAppearance, percentage, prelude::*, px, rgba, svg,
};
use snapforge_storage::config::AppConfig;

pub const FONT: &str = "Geist";
pub const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "Consolas"
};
pub const HEIGHT: Pixels = px(32.);
pub const RADIUS: Pixels = px(4.);

pub fn load_font(cx: &App) {
    let fonts = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Medium.ttf").as_slice()),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        tracing::error!("Could not load the Geist font: {error:#}");
    }
}

const SPINNER: &[u8] = include_bytes!("../assets/icons/loader-circle.svg");

pub fn spinner(color: Hsla) -> impl IntoElement {
    icon(SPINNER).text_color(color).with_animation(
        "spinner",
        Animation::new(Duration::from_secs(1)).repeat(),
        |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
    )
}

pub fn icon(data: &[u8]) -> Svg {
    svg().data(data).size_4().flex_none()
}

#[derive(Clone, Copy)]
pub struct Look {
    pub surface: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub selected: Hsla,
    pub hover: Hsla,
    pub line: Hsla,
    pub edge: Hsla,
    pub solid: Hsla,
    pub on_solid: Hsla,
    pub focus: Hsla,
    pub under: Hsla,
    pub border: Hsla,
    pub good: Hsla,
    pub warn: Hsla,
    pub bad: Hsla,
}

impl Look {
    pub fn new(config: &AppConfig, window: &Window) -> Self {
        let system_is_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let theme = config.extra.get("theme").and_then(|theme| theme.as_str());
        if is_dark(theme, system_is_dark) {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn light() -> Self {
        Self {
            surface: color(0xffff_ffff),
            text: color(0x1717_17ff),
            muted: color(0x4d4d_4dff),
            selected: color(0xebeb_ebff),
            hover: color(0x0000_000d),
            line: color(0x0000_0014),
            edge: color(0x0000_0014),
            solid: color(0x1717_17ff),
            on_solid: color(0xffff_ffff),
            focus: color(0x0070_f7ff),
            under: color(0xfafa_faff),
            border: color(0xeaea_eaff),
            good: color(0x107d_32ff),
            warn: color(0xa352_00ff),
            bad: color(0xd600_20ff),
        }
    }

    fn dark() -> Self {
        Self {
            surface: color(0x0a0a_0aff),
            text: color(0xeded_edff),
            muted: color(0xa1a1_a1ff),
            selected: color(0x2929_29ff),
            hover: color(0xffff_ff0f),
            line: color(0xffff_ff24),
            edge: color(0xffff_ff25),
            solid: color(0xeded_edff),
            on_solid: color(0x0a0a_0aff),
            focus: color(0x50a8_ffff),
            under: color(0x0000_00ff),
            border: color(0x2e2e_2eff),
            good: color(0x00ca_50ff),
            warn: color(0xff99_0aff),
            bad: color(0xff5e_63ff),
        }
    }

    pub fn bar_shadow(&self) -> Vec<BoxShadow> {
        self.shadow([(4., 8., -4.), (16., 24., -8.)])
    }

    pub fn window_shadow(&self) -> Vec<BoxShadow> {
        self.shadow([(8., 16., -4.), (24., 32., -8.)])
    }

    pub fn focus_ring(&self) -> Vec<BoxShadow> {
        let ring = BoxShadow::new(px(0.), px(0.), self.focus);
        vec![ring.spread_radius(px(2.)).inset()]
    }

    fn shadow(&self, [near, far]: [(f32, f32, f32); 2]) -> Vec<BoxShadow> {
        let drop = |(y, blur, spread): (f32, f32, f32), shade: u32| {
            BoxShadow::new(px(0.), px(y), color(shade))
                .blur_radius(px(blur))
                .spread_radius(px(spread))
        };
        vec![
            drop(far, 0x0000_000f),
            drop(near, 0x0000_000a),
            drop((1., 1., 0.), 0x0000_0005),
            BoxShadow::new(px(0.), px(0.), self.edge).spread_radius(px(1.)),
        ]
    }
}

fn color(hex: u32) -> Hsla {
    rgba(hex).into()
}

fn is_dark(theme: Option<&str>, system_is_dark: bool) -> bool {
    match theme {
        Some("Light") => false,
        Some("Dark") => true,
        _ => system_is_dark,
    }
}

#[cfg(test)]
mod tests {
    use super::is_dark;

    #[test]
    fn auto_follows_the_system_and_a_choice_does_not() {
        for system in [true, false] {
            assert_eq!(is_dark(Some("Auto"), system), system);
            assert_eq!(is_dark(None, system), system);
            assert!(is_dark(Some("Dark"), system));
            assert!(!is_dark(Some("Light"), system));
        }
    }
}
