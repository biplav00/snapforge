use std::sync::{LazyLock, Mutex};

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashImage, Weight, Wrap,
};

static FONTS: LazyLock<Mutex<(FontSystem, SwashCache)>> =
    LazyLock::new(|| Mutex::new((FontSystem::new(), SwashCache::new())));

const SYSTEM: Family = if cfg!(target_os = "macos") {
    Family::Name(".SF NS")
} else if cfg!(windows) {
    Family::Name("Segoe UI")
} else {
    Family::SansSerif
};
const MONO: Family = if cfg!(target_os = "macos") {
    Family::Name("Menlo")
} else if cfg!(windows) {
    Family::Name("Consolas")
} else {
    Family::Monospace
};

const LINE_HEIGHT: f32 = 1.2;
const MAX_FONT_PX: f32 = 2048.0;

fn macos_letter_spacing_em(points: f32) -> f32 {
    ((17.3 - points) * 0.0094).clamp(0.0, 0.08)
}

#[derive(Clone, Copy)]
pub enum Font {
    Regular,
    Bold,
    Mono,
}

pub fn text_size(text: &str, size: f32) -> (f32, f32) {
    Text::new(text, Font::Regular, size, 1.0).map_or((0.0, 0.0), |t| (t.width, t.height))
}

pub struct Glyph {
    pub x: i32,
    pub y: i32,
    pub image: SwashImage,
}

pub struct Text {
    buffer: Buffer,
    pub font_px: f32,
    pub width: f32,
    pub height: f32,
}

impl Text {
    pub fn new(text: &str, font: Font, points: f32, scale: f32) -> Option<Self> {
        let font_px = (points * scale).min(MAX_FONT_PX);
        if points.is_nan() || font_px <= 0.0 {
            return None;
        }
        let mut attrs = match font {
            Font::Regular => Attrs::new().family(SYSTEM),
            Font::Bold => Attrs::new().family(SYSTEM).weight(Weight::BOLD),
            Font::Mono => Attrs::new().family(MONO),
        };
        let never_joins_letters = text.chars().all(|c| c < '\u{590}');
        if cfg!(target_os = "macos") && !matches!(font, Font::Mono) && never_joins_letters {
            attrs = attrs.letter_spacing(macos_letter_spacing_em(points));
        }
        let (fonts, _) = &mut *FONTS.lock().unwrap();
        let mut buffer = Buffer::new_empty(Metrics::relative(font_px, LINE_HEIGHT));
        buffer.set_wrap(Wrap::None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        let (width, lines) = buffer
            .layout_runs()
            .fold((0.0_f32, 0), |(w, n), run| (w.max(run.line_w), n + 1));
        Some(Self {
            font_px,
            width,
            height: lines as f32 * font_px * LINE_HEIGHT,
            buffer,
        })
    }

    pub fn baseline_offset(&self) -> f32 {
        self.buffer
            .layout_runs()
            .next()
            .map_or(0.0, |run| run.line_y - run.line_top - run.line_height / 2.0)
    }

    pub fn glyphs(&self, x: f32, y: f32) -> Vec<Glyph> {
        let (fonts, cache) = &mut *FONTS.lock().unwrap();
        let mut glyphs = Vec::new();
        for run in self.buffer.layout_runs() {
            for glyph in run.glyphs {
                let at = glyph.physical((x, y + run.line_top), 1.0);
                if let Some(image) = cache.get_image_uncached(fonts, at.cache_key) {
                    glyphs.push(Glyph {
                        x: at.x + image.placement.left,
                        y: at.y - image.placement.top,
                        image,
                    });
                }
            }
        }
        glyphs
    }
}
