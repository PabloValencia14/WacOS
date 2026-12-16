// Coordinates are local to the Dock, with the screen edge below it in all orientations.
pub(super) fn contains(
    x: f32, y: f32, [left, top, right, bottom]: [f32; 4], gap: f32, tolerance: f32,
    mut icons: impl Iterator<Item = (f32, f32, f32)>,
) -> bool {
    if right <= left || bottom <= top || y > bottom + gap + tolerance {
        return false;
    }
    if y >= top - tolerance {
        return x >= left - tolerance && x <= right + tolerance;
    }
    icons.any(|(cx, cy, half)| {
        half > 0.0 && (x - cx).abs() <= half + tolerance && (y - cy).abs() <= half + tolerance
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(x: f32, y: f32, scale: f32) -> bool {
        contains(x, y, [100., 80., 500., 150.], 5., 2. / scale,
            [(160., 90., 46.), (250., 110., 24.)].into_iter())
    }

    #[test]
    fn only_actual_magnified_tops_extend_hover() {
        assert!(hit(160., 44., 1.));
        assert!(!hit(160., 41., 1.));
        assert!(!hit(250., 65., 1.));
        assert!(!hit(300., 50., 1.));
        assert!(hit(300., 100., 1.));
    }

    #[test]
    fn sides_and_tolerance_follow_physical_pixels() {
        for scale in [1., 1.25, 1.5, 2., 3.] {
            assert!(hit(100. - 1. / scale, 100., scale));
            assert!(!hit(100. - 3. / scale, 100., scale));
            assert!(!hit(500. + 3. / scale, 100., scale));
            assert!(!hit(240., 80. - 3. / scale, scale));
        }
    }

    #[test]
    fn preserve_path_from_screen_edge_only_under_dock() {
        assert!(hit(200., 155., 1.));
        assert!(!hit(90., 155., 1.));
        assert!(!hit(200., 158., 1.));
        assert!(!contains(0., 0., [0.; 4], 5., 2., std::iter::empty()));
    }
}
