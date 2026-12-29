use std::sync::Arc;

use gpui::{Bounds, Pixels, Point, RenderImage, point, px, size};
use image::{Frame, RgbaImage};
use rayon::prelude::*;
use snapforge_draw::{Annotation, Shape, composite, render};

use super::geometry::to_pixels;

#[derive(Debug, Clone, Copy)]
pub struct Arrow {
    pub from: Point<Pixels>,
    pub to: Point<Pixels>,
}

impl Arrow {
    fn annotation(self, origin: Point<Pixels>) -> Annotation {
        let relative = |p: Point<Pixels>| snapforge_draw::Point {
            x: (p.x - origin.x).as_f32(),
            y: (p.y - origin.y).as_f32(),
        };
        Annotation {
            shape: Shape::Arrow {
                from: relative(self.from),
                to: relative(self.to),
            },
            color: [255, 0, 0, 255],
            width: 2.,
        }
    }

    pub fn layer(self, scale: f32) -> Option<(Bounds<Pixels>, Arc<RenderImage>)> {
        let layer = render(&self.annotation(Point::default()), scale)?;
        let points = |v: f32| px(v / scale);
        let bounds = Bounds {
            origin: point(points(layer.x as f32), points(layer.y as f32)),
            size: size(
                points(layer.image.width() as f32),
                points(layer.image.height() as f32),
            ),
        };
        Some((bounds, to_gpui(layer.image)))
    }
}

pub fn to_gpui(mut image: RgbaImage) -> Arc<RenderImage> {
    image.par_chunks_mut(4 * 4096).for_each(|pixels| {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    });
    Arc::new(RenderImage::new([Frame::new(image)]))
}

pub fn compose(
    screen: &RenderImage,
    region: Bounds<Pixels>,
    arrows: &[Arrow],
    scale: f32,
) -> Option<RgbaImage> {
    let row = screen.size(0).width.0 as usize * 4;
    let area = to_pixels(region, scale);
    let mut pixels = Vec::with_capacity(area.size.width * area.size.height * 4);
    for line in screen
        .as_bytes(0)?
        .chunks_exact(row)
        .skip(area.origin.y)
        .take(area.size.height)
    {
        let line = &line[area.origin.x * 4..][..area.size.width * 4];
        for [b, g, r, a] in line.as_chunks::<4>().0 {
            pixels.extend_from_slice(&[*r, *g, *b, *a]);
        }
    }
    let mut image = RgbaImage::from_raw(area.size.width as u32, area.size.height as u32, pixels)?;
    let annotations: Vec<_> = arrows.iter().map(|a| a.annotation(region.origin)).collect();
    composite(&mut image, &annotations, scale);
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn screen() -> RgbaImage {
        RgbaImage::from_fn(200, 120, |x, y| Rgba([x as u8, y as u8, 7, 255]))
    }

    #[test]
    fn the_saved_image_is_the_selected_part_in_rgba() {
        let region = Bounds::from_corners(at(10., 20.), at(60., 50.));
        let image = compose(&to_gpui(screen()), region, &[], 2.).unwrap();
        assert_eq!(image.dimensions(), (100, 60));
        assert_eq!(image.get_pixel(0, 0).0, [20, 40, 7, 255]);
        assert_eq!(image.get_pixel(99, 59).0, [119, 99, 7, 255]);
    }

    #[test]
    fn the_swap_reaches_the_last_pixel_of_a_large_image() {
        let image = RgbaImage::from_pixel(257, 129, Rgba([1, 2, 3, 4]));
        let swapped = to_gpui(image);
        assert!(
            swapped
                .as_bytes(0)
                .unwrap()
                .chunks(4)
                .all(|p| p == [3, 2, 1, 4])
        );
    }

    #[test]
    fn a_saved_arrow_matches_the_one_on_screen() {
        let scale = 2.;
        let arrow = Arrow {
            from: at(20., 25.),
            to: at(80., 45.),
        };
        let region = Bounds::from_corners(at(10., 20.), at(90., 55.));
        let black = RgbaImage::from_pixel(200, 120, Rgba([0, 0, 0, 255]));
        let saved = compose(&to_gpui(black), region, &[arrow], scale).unwrap();
        let (bounds, layer) = arrow.layer(scale).unwrap();

        let offset = to_pixels(bounds, scale).origin - to_pixels(region, scale).origin;
        let width = layer.size(0).width.0 as usize;
        let mut drawn = 0;
        for (i, bgra) in layer
            .as_bytes(0)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            let (x, y) = (i % width + offset.x, i / width + offset.y);
            let red = saved.get_pixel(x as u32, y as u32).0[0];
            assert!(red.abs_diff(bgra[3]) <= 1, "{x},{y}: {red} vs {}", bgra[3]);
            drawn += usize::from(red > 0);
        }
        assert!(drawn > 100, "the arrow is missing");
    }
}
