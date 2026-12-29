use gpui::{Bounds, CursorStyle, Pixels, Point, Size, point, px, size};

const GRAB: Pixels = px(8.);
const SMALLEST: Pixels = px(5.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Start,
    Middle,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle {
    x: Side,
    y: Side,
}

pub fn on_screen(pointer: Point<Pixels>, screen: Size<Pixels>, scale: f32) -> Point<Pixels> {
    pointer
        .clamp(&Point::default(), &point(screen.width, screen.height))
        .map(|v| px((v.as_f32() * scale).round() / scale))
}

pub fn region_between(a: Point<Pixels>, b: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::from_corners(a.min(&b), a.max(&b))
}

pub fn is_selection(region: Bounds<Pixels>) -> bool {
    region.size.width > SMALLEST && region.size.height > SMALLEST
}

pub fn handle_at(region: Bounds<Pixels>, pointer: Point<Pixels>) -> Option<Handle> {
    let side = |v: Pixels, start: Pixels, end: Pixels| {
        let (to_start, to_end) = ((v - start).abs(), (v - end).abs());
        if to_start.min(to_end) <= GRAB {
            Some(if to_start <= to_end {
                Side::Start
            } else {
                Side::End
            })
        } else {
            (start < v && v < end).then_some(Side::Middle)
        }
    };
    let handle = Handle {
        x: side(pointer.x, region.left(), region.right())?,
        y: side(pointer.y, region.top(), region.bottom())?,
    };
    (handle.x != Side::Middle || handle.y != Side::Middle).then_some(handle)
}

pub fn handle_points(region: Bounds<Pixels>) -> [Point<Pixels>; 8] {
    let (l, t, r, b) = (region.left(), region.top(), region.right(), region.bottom());
    let middle = region.center();
    [
        (l, t),
        (middle.x, t),
        (r, t),
        (l, middle.y),
        (r, middle.y),
        (l, b),
        (middle.x, b),
        (r, b),
    ]
    .map(|(x, y)| point(x, y))
}

pub fn resize(region: Bounds<Pixels>, handle: Handle, pointer: Point<Pixels>) -> Bounds<Pixels> {
    let axis = |side, start: Pixels, end: Pixels, to: Pixels| match side {
        Side::Start => (to.min(end - SMALLEST), end),
        Side::Middle => (start, end),
        Side::End => (start, to.max(start + SMALLEST)),
    };
    let (l, r) = axis(handle.x, region.left(), region.right(), pointer.x);
    let (t, b) = axis(handle.y, region.top(), region.bottom(), pointer.y);
    Bounds::from_corners(point(l, t), point(r, b))
}

pub fn handle_cursor(handle: Handle) -> CursorStyle {
    match (handle.x, handle.y) {
        (Side::Middle, _) => CursorStyle::ResizeUpDown,
        (_, Side::Middle) => CursorStyle::ResizeLeftRight,
        (x, y) if x == y => CursorStyle::ResizeUpLeftDownRight,
        _ => CursorStyle::ResizeUpRightDownLeft,
    }
}

pub fn outside(region: Bounds<Pixels>, screen: Size<Pixels>) -> [Bounds<Pixels>; 4] {
    let zero = Pixels::ZERO;
    let strip = |l, t, r, b| Bounds::from_corners(point(l, t), point(r, b));
    let (l, t, r, b) = (region.left(), region.top(), region.right(), region.bottom());
    [
        strip(zero, zero, screen.width, t),
        strip(zero, t, l, b),
        strip(r, t, screen.width, b),
        strip(zero, b, screen.width, screen.height),
    ]
}

pub fn to_pixels(region: Bounds<Pixels>, scale: f32) -> Bounds<usize> {
    let to = |v: Pixels| (v.as_f32() * scale).round() as usize;
    let (left, top) = (to(region.left()), to(region.top()));
    Bounds {
        origin: point(left, top),
        size: size(to(region.right()) - left, to(region.bottom()) - top),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size<Pixels> = size(px(800.), px(600.));

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn region(l: f32, t: f32, r: f32, b: f32) -> Bounds<Pixels> {
        Bounds::from_corners(at(l, t), at(r, b))
    }

    #[test]
    fn pointer_stays_on_the_display_and_on_a_pixel() {
        assert_eq!(on_screen(at(-5., 700.), SCREEN, 2.), at(0., 600.));
        assert_eq!(on_screen(at(10.3, 20.2), SCREEN, 2.), at(10.5, 20.));
        assert_eq!(on_screen(at(10.4, 20.6), SCREEN, 1.), at(10., 21.));
    }

    #[test]
    fn dragging_any_direction_gives_the_same_region() {
        let expected = region(10., 20., 50., 80.);
        assert_eq!(region_between(at(10., 20.), at(50., 80.)), expected);
        assert_eq!(region_between(at(50., 80.), at(10., 20.)), expected);
        assert_eq!(region_between(at(50., 20.), at(10., 80.)), expected);
    }

    #[test]
    fn a_click_or_a_thin_drag_is_not_a_selection() {
        assert!(!is_selection(region(10., 10., 10., 10.)));
        assert!(!is_selection(region(10., 10., 100., 15.)));
        assert!(is_selection(region(10., 10., 16., 16.)));
    }

    #[test]
    fn every_handle_is_hit_at_its_own_point() {
        let r = region(100., 100., 300., 200.);
        let hits = handle_points(r).map(|p| handle_at(r, p).unwrap());
        for (i, a) in hits.iter().enumerate() {
            assert!(hits[i + 1..].iter().all(|b| a != b), "{a:?} twice");
        }
    }

    #[test]
    fn handles_reach_eight_points_and_not_further() {
        let r = region(100., 100., 300., 200.);
        assert!(handle_at(r, at(92., 150.)).is_some());
        assert!(handle_at(r, at(108., 150.)).is_some());
        assert_eq!(handle_at(r, at(91., 150.)), None);
        assert_eq!(handle_at(r, at(109., 150.)), None);
        assert_eq!(handle_at(r, at(100., 260.)), None);
    }

    #[test]
    fn both_sides_of_a_tiny_region_can_be_grabbed() {
        let r = region(100., 100., 106., 106.);
        assert_eq!(handle_at(r, at(101., 101.)).unwrap().x, Side::Start);
        assert_eq!(handle_at(r, at(105., 101.)).unwrap().x, Side::End);
    }

    #[test]
    fn resizing_moves_only_the_held_sides() {
        let r = region(100., 100., 300., 200.);
        let grab = |x, y| handle_at(r, at(x, y)).unwrap();
        assert_eq!(
            resize(r, grab(100., 100.), at(50., 60.)),
            region(50., 60., 300., 200.)
        );
        assert_eq!(
            resize(r, grab(200., 200.), at(0., 400.)),
            region(100., 100., 300., 400.)
        );
        assert_eq!(
            resize(r, grab(100., 150.), at(500., 150.)),
            region(295., 100., 300., 200.)
        );
    }

    #[test]
    fn strips_cover_everything_but_the_region() {
        let r = region(100., 50., 300., 200.);
        let area = |b: Bounds<Pixels>| b.size.width.as_f32() * b.size.height.as_f32();
        let strips = outside(r, SCREEN);
        assert_eq!(
            strips.iter().map(|s| area(*s)).sum::<f32>() + area(r),
            800. * 600.
        );
        assert!(strips.iter().all(|s| !s.contains(&r.center())));
    }

    #[test]
    fn pixels_follow_the_scale() {
        let r = region(10.5, 20., 110.5, 70.);
        let pixels = to_pixels(r, 2.);
        assert_eq!((pixels.origin.x, pixels.origin.y), (21, 40));
        assert_eq!((pixels.size.width, pixels.size.height), (200, 100));
        let full = to_pixels(region(0., 0., 1536., 864.), 1.25);
        assert_eq!((full.size.width, full.size.height), (1920, 1080));
    }
}
