// Color and motion calculations are independent of the window manager and Direct2D.
pub fn tile_accent(pixels: &[u8]) -> [f32; 3] {
    let mut sum = [0.0; 3];
    let mut weight = 0.0;
    for p in pixels.chunks_exact(4).step_by((pixels.len() / 16384).max(1)) {
        if p[3] < 112 { continue; }
        let hi = p[0].max(p[1]).max(p[2]) as f32;
        let lo = p[0].min(p[1]).min(p[2]) as f32;
        let chroma = (hi - lo) / p[3] as f32;
        let k = chroma * chroma;
        weight += k;
        for i in 0..3 {
            sum[i] += k * (p[i] as f32 - hi) / p[3] as f32;
        }
    }
    sum.map(|v| (v / weight.max(1.0)).clamp(-1.0, 0.0))
}

pub fn opening(progress: f32, extent: f32) -> (f32, f32) {
    let t = progress.clamp(0.0, 1.0);
    // Bound the apparent travel on large and ultrawide displays.
    let inset = (44.0 / extent.max(1.0)).min(0.055);
    let remaining = (1.0 - t).powi(3) * (1.0 + 1.2 * t);
    let f = (t / 0.63).min(1.0);
    (1.0 - inset * remaining, f * f * (3.0 - 2.0 * f))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_and_transparent_pixels_do_not_tint() {
        assert_eq!(tile_accent(&[0,0,255,0,80,80,80,255]), [0.0;3]);
    }
    #[test]
    fn accent_tracks_premultiplied_color() {
        assert_eq!(tile_accent(&[0,0,128,128]), [-1.0,-1.0,0.0]);
        assert_eq!(tile_accent(&[255,0,0,255]), [0.0,-1.0,-1.0]);
    }
    #[test]
    fn no_overshoot_or_jump_on_handoff() {
        for size in [120.0, 900.0, 2560.0, 5120.0] {
            let mut last = opening(0.0, size);
            assert!((1.0-last.0)*size <= 44.01);
            for n in 1..=240 {
                let v = opening(n as f32 / 240.0, size);
                assert!(v.0 >= last.0 && v.1 + 1e-6 >= last.1);
                last = v;
            }
            assert_eq!(last,(1.0,1.0));
        }
    }
}
