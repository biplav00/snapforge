mod shapes;
mod text;

use image::RgbaImage;

pub use shapes::step_radius;
pub use text::text_size;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Arrow {
        from: Point,
        to: Point,
    },
    Line {
        from: Point,
        to: Point,
    },
    DottedLine {
        from: Point,
        to: Point,
    },
    Rectangle {
        from: Point,
        to: Point,
    },
    Ellipse {
        from: Point,
        to: Point,
    },
    Highlight {
        from: Point,
        to: Point,
    },
    Redact {
        from: Point,
        to: Point,
    },
    Freehand {
        points: Vec<Point>,
    },
    Text {
        at: Point,
        text: String,
        size: f32,
    },
    Step {
        at: Point,
        number: u32,
        label: String,
    },
    Measure {
        from: Point,
        to: Point,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub shape: Shape,
    pub color: [u8; 4],
    pub width: f32,
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub x: i32,
    pub y: i32,
    pub image: RgbaImage,
}

pub fn render(annotation: &Annotation, scale: f32) -> Option<Layer> {
    shapes::render(annotation, scale)
}

pub fn composite(
    base: &mut RgbaImage,
    annotations: &[Annotation],
    scale: f32,
    base_origin: (i32, i32),
) {
    for mut layer in annotations.iter().filter_map(|a| render(a, scale)) {
        layer.x -= base_origin.0;
        layer.y -= base_origin.1;
        blend_rounded(base, &layer);
    }
}

fn blend_rounded(base: &mut RgbaImage, layer: &Layer) {
    let (base_w, base_h) = (i64::from(base.width()), i64::from(base.height()));
    let (x, y) = (i64::from(layer.x), i64::from(layer.y));
    let (w, h) = (
        i64::from(layer.image.width()),
        i64::from(layer.image.height()),
    );
    let (left, right) = (x.max(0), (x + w).min(base_w));
    if left >= right {
        return;
    }
    for row in y.max(0)..(y + h).min(base_h) {
        let src = (((row - y) * w + left - x) * 4) as usize;
        let dst = ((row * base_w + left) * 4) as usize;
        let len = ((right - left) * 4) as usize;
        let (src, _) = layer.image.as_raw()[src..src + len].as_chunks::<4>();
        let (dst, _) = base.as_mut()[dst..dst + len].as_chunks_mut::<4>();
        for (d, s) in dst.iter_mut().zip(src).filter(|(_, s)| s[3] > 0) {
            let over = u32::from(s[3]) * 255;
            let under = u32::from(d[3]) * (255 - u32::from(s[3]));
            let alpha = over + under;
            for c in 0..3 {
                let sum = u32::from(s[c]) * over + u32::from(d[c]) * under;
                d[c] = ((sum + alpha / 2) / alpha) as u8;
            }
            d[3] = ((alpha + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests;
