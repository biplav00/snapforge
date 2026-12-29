pub(super) fn for_each_overlapping_pixel(
    frame: (u32, u32),
    patch: (u32, u32),
    left: i32,
    top: i32,
    mut visit: impl FnMut(usize, usize),
) {
    let patch_rect = snapforge_domain::Rect {
        x: left,
        y: top,
        width: patch.0,
        height: patch.1,
    };
    let Some((x, y, w, h)) = super::clip_region_to_frame(patch_rect, frame.0, frame.1) else {
        return;
    };
    let patch_x = (i64::from(x) - i64::from(left)) as usize;
    let patch_y = (i64::from(y) - i64::from(top)) as usize;
    let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
    for row in 0..h {
        for col in 0..w {
            let in_frame = (y + row) * frame.0 as usize + x + col;
            let in_patch = (patch_y + row) * patch.0 as usize + patch_x + col;
            visit(in_frame * 4, in_patch * 4);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(left: i32, top: i32) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for_each_overlapping_pixel((4, 3), (2, 2), left, top, |a, b| out.push((a / 4, b / 4)));
        out
    }

    #[test]
    fn patch_inside_the_frame_maps_every_pixel() {
        assert_eq!(pairs(1, 1), [(5, 0), (6, 1), (9, 2), (10, 3)]);
    }

    #[test]
    fn patch_over_an_edge_maps_only_the_visible_pixels() {
        assert_eq!(pairs(-1, -1), [(0, 3)]);
        assert_eq!(pairs(3, 2), [(11, 0)]);
    }

    #[test]
    fn patch_outside_the_frame_maps_nothing() {
        assert_eq!(pairs(4, 0), []);
        assert_eq!(pairs(0, -2), []);
        assert_eq!(pairs(i32::MIN, i32::MAX), []);
    }
}
