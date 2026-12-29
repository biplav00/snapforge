use image::Rgba;

use super::*;

const BLACK: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [239, 68, 68, 255];
const WHITE: Rgba<u8> = Rgba([255; 4]);

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn ann(shape: Shape, color: [u8; 4], width: f32) -> Annotation {
    Annotation {
        shape,
        color,
        width,
    }
}

fn text(at: Point, text: &str) -> Shape {
    let text = text.into();
    Shape::Text {
        at,
        text,
        size: 16.0,
    }
}

fn step(at: Point, number: u32, label: &str) -> Shape {
    let label = label.into();
    Shape::Step { at, number, label }
}

fn dragged(from: Point, to: Point) -> Vec<Shape> {
    vec![
        Shape::Arrow { from, to },
        Shape::Line { from, to },
        Shape::DottedLine { from, to },
        Shape::Rectangle { from, to },
        Shape::Ellipse { from, to },
        Shape::Highlight { from, to },
        Shape::Redact { from, to },
        Shape::Measure { from, to },
        Shape::Freehand {
            points: vec![from, to],
        },
    ]
}

fn draw(shape: Shape, color: [u8; 4], width: f32, scale: f32, size: (u32, u32)) -> RgbaImage {
    let mut image = RgbaImage::from_pixel(size.0, size.1, WHITE);
    composite(&mut image, &[ann(shape, color, width)], scale, (0, 0));
    image
}

fn pixel(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    image.get_pixel(x, y).0
}

#[test]
fn arrow_has_a_line_and_a_wider_head() {
    let (from, to) = (p(10.0, 30.0), p(80.0, 30.0));
    let image = draw(Shape::Arrow { from, to }, RED, 2.0, 2.0, (200, 120));
    let thickness = |x| (0..120).filter(|y| pixel(&image, x, *y) == RED).count();
    assert_eq!(thickness(60), 4);
    assert!((14..=17).contains(&thickness(146)), "{}", thickness(146));
    assert_eq!(thickness(136), 4);
}

#[test]
fn redact_is_solid_to_the_edge() {
    for scale in [1.0, 2.0, 1.25] {
        let (from, to) = (p(50.6, 50.6), p(10.3, 10.3));
        let image = draw(
            Shape::Redact { from, to },
            [255, 0, 0, 9],
            2.0,
            scale,
            (130, 130),
        );
        let covered = (10.3 * scale).floor() as u32..(50.6 * scale).ceil() as u32;
        for (x, y, pixel) in image.enumerate_pixels() {
            let inside = covered.contains(&x) && covered.contains(&y);
            assert_eq!(pixel.0, if inside { BLACK } else { WHITE.0 }, "{x},{y}");
        }
    }
}

#[test]
fn highlight_is_thirty_percent_and_scaled_once() {
    let (from, to) = (p(10.0, 10.0), p(16.0, 16.0));
    let image = draw(Shape::Highlight { from, to }, BLACK, 2.0, 2.0, (100, 100));
    assert_eq!(pixel(&image, 19, 26), WHITE.0);
    assert_eq!(pixel(&image, 32, 26), WHITE.0);
    let [r, _, _, a] = pixel(&image, 20, 26);
    assert!((177..=180).contains(&r), "{r}");
    assert_eq!(a, 255);
}

#[test]
fn dash_count_is_inverse_to_the_width() {
    let dashes = |width, scale| {
        let (from, to) = (p(10.0, 20.0), p(590.0, 20.0));
        let image = draw(
            Shape::DottedLine { from, to },
            BLACK,
            width,
            scale,
            (1200, 80),
        );
        let y = (20.0 * scale) as u32;
        let dark = |x| pixel(&image, x, y)[0] < 128;
        (1..1200).filter(|x| dark(*x) && !dark(x - 1)).count()
    };
    assert_eq!(dashes(1.0, 2.0), 97);
    assert_eq!(dashes(4.0, 2.0), 25);
    assert_eq!(dashes(4.0, 1.0), 25);
}

#[test]
fn composite_is_the_layers_blended_in_order() {
    let mut shapes = dragged(p(-10.0, 5.0), p(60.0, 45.0));
    shapes.push(text(p(5.0, 5.0), "Hi 😀"));
    shapes.push(step(p(48.0, 48.0), 3, "Label"));
    let colors = [RED, [59, 130, 246, 120]];
    let anns: Vec<_> = shapes
        .into_iter()
        .zip(colors.into_iter().cycle())
        .map(|(shape, color)| ann(shape, color, 2.0))
        .collect();
    let start = RgbaImage::from_fn(100, 100, |x, y| Rgba([x as u8, y as u8, 90, 255]));

    let mut image = start.clone();
    composite(&mut image, &anns, 2.0, (0, 0));

    let mut want = start.clone();
    for layer in anns.iter().filter_map(|a| render(a, 2.0)) {
        for (x, y, src) in layer.image.enumerate_pixels() {
            let (x, y) = (layer.x + x.cast_signed(), layer.y + y.cast_signed());
            if (0..100).contains(&x) && (0..100).contains(&y) {
                let dst = want.get_pixel_mut(x as u32, y as u32);
                let alpha = f64::from(src[3]) / 255.0;
                for c in 0..3 {
                    let mixed = f64::from(src[c]) * alpha + f64::from(dst[c]) * (1.0 - alpha);
                    dst[c] = mixed.round() as u8;
                }
            }
        }
    }
    assert_ne!(image, start);
    for (got, want) in image.pixels().zip(want.pixels()) {
        assert_eq!(got[3], 255);
        assert!((0..3).all(|c| got[c].abs_diff(want[c]) <= 1));
    }
}

#[test]
fn layer_is_cropped_and_may_start_outside_the_image() {
    let (from, to) = (p(-5.0, 10.0), p(5.0, 10.0));
    let layer = render(&ann(Shape::Line { from, to }, RED, 2.0), 2.0).unwrap();
    assert_eq!((layer.x, layer.y), (-12, 18));
    assert_eq!(layer.image.dimensions(), (24, 4));

    let image = draw(Shape::Line { from, to }, RED, 2.0, 2.0, (8, 40));
    assert_eq!(pixel(&image, 0, 20), RED);
    assert_eq!(pixel(&image, 7, 20), RED);

    let (from, to) = (p(2.0, 2.0), p(50.0, 50.0));
    let image = draw(Shape::Redact { from, to }, RED, 2.0, 1.0, (10, 10));
    assert_eq!(pixel(&image, 9, 9), BLACK);
    for (from, to) in [
        (p(20.0, 20.0), p(30.0, 30.0)),
        (p(-30.0, -30.0), p(-20.0, -20.0)),
    ] {
        let image = draw(Shape::Redact { from, to }, RED, 2.0, 1.0, (10, 10));
        assert!(image.pixels().all(|p| *p == WHITE));
    }
}

#[test]
fn reversed_drag_draws_the_same_box() {
    let forward = dragged(p(10.0, 12.0), p(40.0, 32.0));
    let backward = dragged(p(40.0, 32.0), p(10.0, 12.0));
    for (a, b) in forward.into_iter().zip(backward) {
        if !matches!(
            a,
            Shape::Rectangle { .. }
                | Shape::Ellipse { .. }
                | Shape::Highlight { .. }
                | Shape::Redact { .. }
        ) {
            continue;
        }
        let [a, b] = [a, b].map(|s| draw(s, RED, 2.0, 2.0, (100, 80)));
        assert!(a.pixels().any(|p| *p != WHITE));
        assert_eq!(a, b);
    }
}

#[test]
fn step_shows_its_number_and_label() {
    let at = p(20.0, 20.0);
    let one = draw(step(at, 1, ""), RED, 2.0, 2.0, (200, 80));
    let two = draw(step(at, 2, ""), RED, 2.0, 2.0, (200, 80));
    let label = draw(step(at, 1, "Here"), RED, 2.0, 2.0, (200, 80));
    assert_eq!(pixel(&one, 14, 40), RED);
    assert_eq!(pixel(&one, 10, 40), WHITE.0);
    assert_ne!(one, two);
    assert_eq!(pixel(&one, 84, 40), WHITE.0);
    assert_eq!(pixel(&label, 84, 40), RED);

    let digit: Vec<_> = (28..52)
        .flat_map(|y| (28..52).map(move |x| (x, y)))
        .filter(|(x, y)| pixel(&two, *x, *y)[1] > 200)
        .collect();
    let middle = |v: Vec<u32>| f64::from(v.iter().min().unwrap() + v.iter().max().unwrap()) / 2.0;
    let x = middle(digit.iter().map(|d| d.0).collect());
    let y = middle(digit.iter().map(|d| d.1).collect());
    assert!(
        (x - 39.5).abs() <= 2.0 && (y - 39.5).abs() <= 2.0,
        "{x},{y}"
    );
}

#[test]
fn measure_counts_image_pixels() {
    let label = |length, scale: f32| {
        let (from, to) = (p(0.0, 0.0), p(length, 0.0));
        let layer = render(&ann(Shape::Measure { from, to }, [0; 4], 1.0), scale).unwrap();
        let columns = layer
            .image
            .enumerate_pixels()
            .filter(|(_, _, p)| p[3] > 0)
            .map(|(x, _, _)| x);
        let (min, max) = (columns.clone().min().unwrap(), columns.max().unwrap());
        (max - min + 1) as f32 / scale
    };
    let digit = label(100.0, 1.0) - label(60.0, 1.0);
    assert!((6.0..9.0).contains(&digit), "{digit}");
    assert!((label(60.0, 2.0) - label(100.0, 1.0)).abs() <= 1.0);
    assert!((label(30.0, 2.0) - label(60.0, 1.0)).abs() <= 1.0);
}

#[test]
fn text_is_visible_and_as_big_as_text_size_says() {
    let (width, height) = text_size("Hello", 16.0);
    assert!((30.0..50.0).contains(&width), "{width}");
    assert!((18.0..21.0).contains(&height), "{height}");

    let layer = render(&ann(text(p(10.0, 20.0), "Hello"), RED, 2.0), 2.0).unwrap();
    let drawn = layer.image.width() as f32 / 2.0;
    assert!((width - drawn).abs() < 4.0, "{width} vs {drawn}");
    assert!(layer.image.pixels().any(|p| p.0 == RED));
    let bottom = layer.y + layer.image.height().cast_signed();
    assert!((71..=74).contains(&bottom), "{bottom}");
}

#[test]
fn text_grows_with_lines_and_font_size() {
    let (width, height) = text_size("Hello", 16.0);
    let (wide, tall) = text_size("Hello\nHello, world", 16.0);
    assert!(wide > width);
    assert!((tall - height * 2.0).abs() < 0.1);
    assert!((text_size("Hello\n", 16.0).1 - tall).abs() < 0.1);
    assert!(text_size("Hello", 32.0).0 > width * 1.8);

    let height = |s| {
        let layer = render(&ann(text(p(0.0, 0.0), s), RED, 2.0), 1.0).unwrap();
        layer.image.height()
    };
    assert!(height("H\nH") > height("H") + 15);
}

#[test]
#[cfg(any(target_os = "macos", windows))]
fn other_scripts_do_not_draw_the_missing_glyph_box() {
    let glyph = |s| {
        render(&ann(text(p(0.0, 0.0), s), RED, 2.0), 2.0)
            .unwrap()
            .image
    };
    for (a, b) in [
        ("日", "本"),
        ("क", "म"),
        ("한", "글"),
        ("ع", "ب"),
        ("😀", "🚗"),
    ] {
        assert_ne!(glyph(a), glyph(b), "{a} {b}");
    }
    if cfg!(target_os = "macos") {
        assert!(glyph("😀").pixels().any(|p| p[3] == 255 && p.0 != RED));
    }
}

#[test]
fn odd_input_does_not_panic_or_allocate_wildly() {
    let values = [0.0, -7.5, 1e9, f32::MAX, f32::NEG_INFINITY, f32::NAN];
    let points: Vec<_> = values
        .iter()
        .flat_map(|x| [p(*x, 3.0), p(3.0, *x), p(*x, *x)])
        .collect();
    let mut base = RgbaImage::from_pixel(20, 20, WHITE);
    for end in &points {
        let mut shapes = dragged(p(5.0, 5.0), *end);
        shapes.push(text(*end, "x"));
        shapes.push(step(*end, u32::MAX, "x\ny"));
        for shape in shapes {
            let layer = render(&ann(shape, RED, 2.0), 2.0);
            assert!(layer.is_none_or(|l| l.image.len() <= 8192 * 8192 * 4));
        }
    }
    for value in values {
        for shape in dragged(p(5.0, 5.0), p(value, value)) {
            composite(&mut base, &[ann(shape, RED, 2.0)], 2.0, (0, 0));
        }
    }

    let small = |base: &mut RgbaImage, scale, width| {
        for shape in dragged(p(1.0, 1.0), p(9.0, 9.0)) {
            composite(base, &[ann(shape, RED, width)], scale, (0, 0));
        }
    };
    for bad in values {
        small(&mut base, bad, 2.0);
        small(&mut base, 1.0, bad);
        text_size("x", bad);
        text_size("", bad);
        let (at, text, size) = (p(1.0, 1.0), "gj".into(), bad);
        composite(
            &mut base,
            &[ann(Shape::Text { at, text, size }, RED, 2.0)],
            2.0,
            (0, 0),
        );
    }
    composite(&mut RgbaImage::new(0, 0), &[], 1.0, (0, 0));
}

#[test]
fn only_freehand_draws_a_dot_for_a_click() {
    let at = p(5.0, 5.0);
    for shape in dragged(at, at) {
        let is_freehand = matches!(shape, Shape::Freehand { .. });
        let layer = render(&ann(shape.clone(), RED, 2.0), 2.0);
        assert_eq!(layer.is_some(), is_freehand, "{shape:?}");
    }
    let empty = Shape::Freehand { points: vec![] };
    assert!(render(&ann(empty, RED, 2.0), 2.0).is_none());
    assert!(render(&ann(text(at, ""), RED, 2.0), 2.0).is_none());
}

#[test]
fn huge_redact_still_covers_the_image() {
    let (from, to) = (p(-1e9, -1e9), p(1e9, 1e9));
    let image = draw(Shape::Redact { from, to }, RED, 2.0, 2.0, (50, 50));
    assert!(image.pixels().all(|p| p.0 == BLACK));
}
