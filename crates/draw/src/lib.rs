//! Draws annotations on the CPU. The overlay shows the same pixels that are
//! saved, so what the user sees and what lands in the file cannot differ.
//!
//! Coordinates are logical points relative to the captured region's top-left.
//! `scale` is image pixels per point (2.0 on Retina).

use image::RgbaImage;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Arrow { from: Point, to: Point },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub shape: Shape,
    /// Straight (not premultiplied) RGBA.
    pub color: [u8; 4],
    /// Stroke width in points: 1, 2 or 4 in the UI.
    pub width: f32,
}

/// One drawn annotation, cropped to the pixels it touches.
#[derive(Debug, Clone)]
pub struct Layer {
    /// Top-left in image pixels; can be negative when a shape leaves the region.
    pub x: i32,
    pub y: i32,
    /// Straight-alpha RGBA.
    pub image: RgbaImage,
}

/// Draw one annotation. `None` when there is nothing visible to draw.
pub fn render(_annotation: &Annotation, _scale: f32) -> Option<Layer> {
    None
}

/// Draw `annotations` in order onto `base`, a capture at `scale` pixels per point.
pub fn composite(_base: &mut RgbaImage, _annotations: &[Annotation], _scale: f32) {}
