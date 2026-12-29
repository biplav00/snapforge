use std::f32::consts::FRAC_PI_6;

use cosmic_text::SwashContent;
use image::RgbaImage;
use tiny_skia::{
    Color, ColorU8, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Point as Px,
    PremultipliedColorU8, Rect, Shader, Stroke, StrokeDash, Transform,
};

use crate::text::{Font, Glyph, Text};
use crate::{Annotation, Layer, Point, Shape};

const MAX_COORD_PX: f32 = 16384.0;
const MAX_LAYER_SIDE_PX: i32 = 8192;

const MAX_SCALE: f32 = 16.0;
const MAX_STROKE_POINTS: f32 = 1000.0;
const QUARTER_CIRCLE_HANDLE: f32 = 0.552_284_8;

const WHITE: Color = Color::WHITE;

enum Op {
    Fill(Path, Color),
    Glyphs(Vec<Glyph>, Color),
}

pub fn render(annotation: &Annotation, scale: f32) -> Option<Layer> {
    let ops = plan(annotation, scale)?;
    let (left, top, right, bottom) = touched_pixels(&ops)?;
    let mut pixmap = Pixmap::new((right - left) as u32, (bottom - top) as u32)?;
    for op in &ops {
        match op {
            Op::Fill(path, color) => {
                let paint = Paint {
                    shader: Shader::SolidColor(*color),
                    ..Paint::default()
                };
                let shift = Transform::from_translate(-left as f32, -top as f32);
                pixmap.fill_path(path, &paint, FillRule::Winding, shift, None);
            }
            Op::Glyphs(glyphs, color) => {
                for glyph in glyphs {
                    draw_glyph(&mut pixmap, glyph, left, top, *color);
                }
            }
        }
    }
    let (width, height) = (pixmap.width(), pixmap.height());
    Some(Layer {
        x: left,
        y: top,
        image: RgbaImage::from_raw(width, height, straight_alpha(pixmap.take()))?,
    })
}

fn straight_alpha(mut data: Vec<u8>) -> Vec<u8> {
    let mut last = ([0; 4], [0; 4]);
    for pixel in data.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if matches!(alpha, 0 | 255) {
            continue;
        }
        if *pixel != last.0 {
            last = (*pixel, *pixel);
            for c in &mut last.1[..3] {
                *c = ((u32::from(*c) * 255 + alpha / 2) / alpha) as u8;
            }
        }
        *pixel = last.1;
    }
    data
}

fn touched_pixels(ops: &[Op]) -> Option<(i32, i32, i32, i32)> {
    let mut all: Option<(i32, i32, i32, i32)> = None;
    let mut add = |l: i32, t: i32, r: i32, b: i32| {
        all = Some(all.map_or((l, t, r, b), |a| {
            (a.0.min(l), a.1.min(t), a.2.max(r), a.3.max(b))
        }));
    };
    for op in ops {
        match op {
            Op::Fill(path, _) => {
                let b = path.bounds();
                add(
                    b.left().floor() as i32,
                    b.top().floor() as i32,
                    b.right().ceil() as i32,
                    b.bottom().ceil() as i32,
                );
            }
            Op::Glyphs(glyphs, _) => {
                for g in glyphs {
                    let size = g.image.placement;
                    if size.width > 0 && size.height > 0 {
                        let (right, bottom) = (
                            g.x + size.width.cast_signed(),
                            g.y + size.height.cast_signed(),
                        );
                        add(g.x, g.y, right, bottom);
                    }
                }
            }
        }
    }
    let (mut l, mut t, mut r, mut b) = all?;
    let max = i64::from(MAX_LAYER_SIDE_PX);
    if i64::from(r - l) * i64::from(b - t) > max * max {
        (l, t) = (l.max(0), t.max(0));
        (r, b) = (r.min(MAX_LAYER_SIDE_PX), b.min(MAX_LAYER_SIDE_PX));
    }
    (l < r && t < b).then_some((l, t, r, b))
}

fn plan(annotation: &Annotation, scale: f32) -> Option<Vec<Op>> {
    let usable_scale = scale > 0.0 && scale <= MAX_SCALE;
    if !usable_scale || annotation.width.is_nan() || annotation.width < 0.0 {
        return None;
    }
    let [r, g, b, a] = annotation.color;
    let color = Color::from_rgba8(r, g, b, a);
    let points = annotation.width.min(MAX_STROKE_POINTS);
    let width = points * scale;
    let px = |p: Point| {
        let at = |v: f32| (v * scale).clamp(-MAX_COORD_PX, MAX_COORD_PX);
        (!p.x.is_nan() && !p.y.is_nan()).then(|| Px::from_xy(at(p.x), at(p.y)))
    };

    let mut ops = Vec::new();
    match &annotation.shape {
        Shape::Arrow { from, to } => {
            let (from, to) = (px(*from)?, px(*to)?);
            ops.push(line(from, to, width, None, color)?);

            let head = (points * 4.0).max(10.0) * scale;
            let angle = (to.y - from.y).atan2(to.x - from.x);
            let wing = |angle: f32| (to.x - head * angle.cos(), to.y - head * angle.sin());
            let (one, two) = (wing(angle - FRAC_PI_6), wing(angle + FRAC_PI_6));
            let mut path = PathBuilder::new();
            path.move_to(to.x, to.y);
            path.line_to(one.0, one.1);
            path.line_to(two.0, two.1);
            path.close();
            ops.push(Op::Fill(path.finish()?, color));
        }
        Shape::Line { from, to } => ops.push(line(px(*from)?, px(*to)?, width, None, color)?),
        Shape::DottedLine { from, to } => {
            ops.push(line(px(*from)?, px(*to)?, width, Some([3.0, 3.0]), color)?);
        }
        Shape::Rectangle { from, to } => {
            let path = PathBuilder::from_rect(rect(px(*from)?, px(*to)?)?);
            ops.push(stroke(&path, width, LineJoin::Miter, color)?);
        }
        Shape::Ellipse { from, to } => {
            let path = PathBuilder::from_oval(rect(px(*from)?, px(*to)?)?)?;
            ops.push(stroke(&path, width, LineJoin::Round, color)?);
        }
        Shape::Highlight { from, to } => {
            let mut faint = color;
            faint.apply_opacity(0.3);
            let path = PathBuilder::from_rect(rect(px(*from)?, px(*to)?)?);
            ops.push(Op::Fill(path, faint));
        }
        Shape::Redact { from, to } => {
            let r = rect(px(*from)?, px(*to)?)?;
            let (left, top) = (r.left().floor(), r.top().floor());
            let whole_pixels = Rect::from_ltrb(left, top, r.right().ceil(), r.bottom().ceil())?;
            ops.push(Op::Fill(PathBuilder::from_rect(whole_pixels), Color::BLACK));
        }
        Shape::Freehand { points } => {
            let mut points = points.iter().filter_map(|p| px(*p));
            let first = points.next()?;
            let mut path = PathBuilder::new();
            path.move_to(first.x, first.y);
            points.for_each(|p| path.line_to(p.x, p.y));
            ops.push(stroke(&path.finish()?, width, LineJoin::Round, color)?);
        }
        Shape::Text { at, text, size } => {
            let at = px(*at)?;
            let text = Text::new(text, Font::Regular, *size, scale)?;
            ops.push(Op::Glyphs(text.glyphs(at.x, at.y + text.font_px), color));
        }
        Shape::Step { at, number, label } => {
            let at = px(*at)?;
            let radius = step_radius(points);
            let circle = PathBuilder::from_circle(at.x, at.y, radius * scale)?;
            ops.push(Op::Fill(circle, color));

            let size = (radius * 0.9).floor();
            let number = Text::new(&number.to_string(), Font::Bold, size, scale)?;
            ops.push(white_text(&number, at.x - number.width / 2.0, at.y));

            if !label.is_empty() {
                let label = Text::new(label, Font::Regular, 12.0, scale)?;
                let left = at.x + (radius + 6.0) * scale;
                ops.extend(boxed(&label, left, at.y, 6.0 * scale, 4.0 * scale, color)?);
            }
        }
        Shape::Measure { from, to } => {
            let (from, to) = (px(*from)?, px(*to)?);
            ops.push(line(from, to, width, Some([6.0, 4.0]), color)?);
            for end in [from, to] {
                let dot = PathBuilder::from_circle(end.x, end.y, 3.0 * scale)?;
                ops.push(Op::Fill(dot, color));
            }
            let label = format!("{}px", from.distance(to).round());
            let label = Text::new(&label, Font::Mono, 12.0, scale)?;
            let padding = 5.0 * scale;
            let left = f32::midpoint(from.x, to.x) - label.width / 2.0 - padding;
            let middle = f32::midpoint(from.y, to.y);
            let dark = Color::from_rgba8(0, 0, 0, 160);
            ops.extend(boxed(&label, left, middle, padding, 3.0 * scale, dark)?);
        }
    }
    Some(ops)
}

pub fn step_radius(width: f32) -> f32 {
    8.0 + width * 3.0
}

fn rect(a: Px, b: Px) -> Option<Rect> {
    if a == b {
        return None;
    }
    Rect::from_ltrb(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
}

fn line(
    from: Px,
    to: Px,
    width: f32,
    dash_in_widths: Option<[f32; 2]>,
    color: Color,
) -> Option<Op> {
    if from == to {
        return None;
    }
    let mut path = PathBuilder::new();
    path.move_to(from.x, from.y);
    path.line_to(to.x, to.y);
    let mut path = path.finish()?;
    if let Some(dash) = dash_in_widths {
        let lengths = dash.map(|n| n * width).to_vec();
        path = path.dash(&StrokeDash::new(lengths, 0.0)?, 1.0)?;
    }
    stroke(&path, width, LineJoin::Round, color)
}

fn stroke(path: &Path, width: f32, line_join: LineJoin, color: Color) -> Option<Op> {
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join,
        ..Stroke::default()
    };
    Some(Op::Fill(path.stroke(&stroke, 1.0)?, color))
}

fn white_text(text: &Text, left: f32, middle: f32) -> Op {
    let baseline = middle + text.baseline_offset();
    Op::Glyphs(text.glyphs(left, baseline), WHITE)
}

fn boxed(
    text: &Text,
    left: f32,
    middle: f32,
    padding: f32,
    radius: f32,
    color: Color,
) -> Option<[Op; 2]> {
    let right = left + text.width + padding * 2.0;
    let half = text.height / 2.0 + padding;
    let (top, bottom) = (middle - half, middle + half);
    let curve = radius * (1.0 - QUARTER_CIRCLE_HANDLE);
    let mut path = PathBuilder::new();
    path.move_to(left + radius, top);
    path.line_to(right - radius, top);
    path.cubic_to(right - curve, top, right, top + curve, right, top + radius);
    path.line_to(right, bottom - radius);
    path.cubic_to(
        right,
        bottom - curve,
        right - curve,
        bottom,
        right - radius,
        bottom,
    );
    path.line_to(left + radius, bottom);
    path.cubic_to(
        left + curve,
        bottom,
        left,
        bottom - curve,
        left,
        bottom - radius,
    );
    path.line_to(left, top + radius);
    path.cubic_to(left, top + curve, left + curve, top, left + radius, top);
    path.close();
    Some([
        Op::Fill(path.finish()?, color),
        white_text(text, left + padding, middle),
    ])
}

fn draw_glyph(pixmap: &mut Pixmap, glyph: &Glyph, left: i32, top: i32, color: Color) {
    let (width, height) = (pixmap.width().cast_signed(), pixmap.height().cast_signed());
    let size = glyph.image.placement;
    let color = color.to_color_u8();
    let fade = |alpha: u8| scale_u8(alpha, color.alpha());
    let pixels = pixmap.pixels_mut();
    for i in 0..(size.width * size.height) as usize {
        let x = glyph.x - left + (i as u32 % size.width).cast_signed();
        let y = glyph.y - top + (i as u32 / size.width).cast_signed();
        if x < 0 || y < 0 || x >= width || y >= height {
            continue;
        }
        let has_own_colors = glyph.image.content == SwashContent::Color;
        let src = if has_own_colors {
            let p = &glyph.image.data[i * 4..i * 4 + 4];
            ColorU8::from_rgba(p[0], p[1], p[2], fade(p[3]))
        } else {
            let alpha = fade(glyph.image.data[i]);
            ColorU8::from_rgba(color.red(), color.green(), color.blue(), alpha)
        }
        .premultiply();
        let dst = &mut pixels[(y * width + x) as usize];
        let keep = 255 - src.alpha();
        if let Some(mixed) = PremultipliedColorU8::from_rgba(
            src.red() + scale_u8(dst.red(), keep),
            src.green() + scale_u8(dst.green(), keep),
            src.blue() + scale_u8(dst.blue(), keep),
            src.alpha() + scale_u8(dst.alpha(), keep),
        ) {
            *dst = mixed;
        }
    }
}

fn scale_u8(value: u8, by: u8) -> u8 {
    ((u32::from(value) * u32::from(by) + 127) / 255) as u8
}
