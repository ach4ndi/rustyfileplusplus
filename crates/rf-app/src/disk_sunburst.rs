//! Multi-ring interactive Sunburst chart geometry, color shading, easing, and
//! polar hit-testing inspired by `adileo/squirreldisk`.

use gpui_kit::{Hsla, hsla};
use rf_win::diskusage::{DiskTree, Metric};

#[derive(Clone, Debug)]
pub struct SunburstSlice {
    pub id: u32,
    pub depth: usize, // 1..=max_depth
    pub start: f32,   // radians, starting at -PI/2 (12 o'clock)
    pub sweep: f32,   // radians
    pub color: Hsla,
    pub name: String,
    pub bytes: u64,
    pub is_dir: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SunburstHit {
    Center,
    Slice(usize),
}

const MIN_SWEEP_RAD: f32 = 0.012;
const HUE_OFFSETS: [f32; 12] = [0.00, 0.07, 0.14, 0.25, 0.36, 0.48, 0.56, 0.66, 0.75, 0.84, 0.91, 0.96];

/// Cubic ease-out curve for smooth ~220 ms drill-in/out transitions.
pub fn ease_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// Build concentric sunburst rings for `root` up to `max_depth` (2..=6).
/// Outer rings inherit their parent's hue with softer pastel saturation/lightness.
pub fn build_sunburst(
    t: &DiskTree,
    root: u32,
    metric: Metric,
    max_depth: usize,
    base_hue: f32,
    dark: bool,
) -> Vec<SunburstSlice> {
    let total = t.weight(root, metric).max(1);
    let max_d = max_depth.clamp(2, 6);
    let mut out = Vec::new();

    let mut kids: Vec<u32> = t.children(root).collect();
    kids.sort_by(|&a, &b| t.weight(b, metric).cmp(&t.weight(a, metric)));

    let mut angle = -std::f32::consts::FRAC_PI_2;
    for (i, id) in kids.into_iter().enumerate() {
        let w = t.weight(id, metric);
        if w == 0 {
            continue;
        }
        let sweep = (w as f64 / total as f64) as f32 * std::f32::consts::TAU;
        if sweep < MIN_SWEEP_RAD {
            continue;
        }
        let hue = (base_hue + HUE_OFFSETS[i % HUE_OFFSETS.len()]).rem_euclid(1.0);
        let col = ring_color(hue, 1, dark);
        out.push(SunburstSlice {
            id,
            depth: 1,
            start: angle,
            sweep,
            color: col,
            name: t.name(id).to_string(),
            bytes: w,
            is_dir: t.is_dir(id),
        });
        if t.is_dir(id) && max_d > 1 {
            push_children(t, id, metric, 2, max_d, angle, sweep, hue, dark, &mut out);
        }
        angle += sweep;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn push_children(
    t: &DiskTree,
    parent: u32,
    metric: Metric,
    depth: usize,
    max_depth: usize,
    start_angle: f32,
    parent_sweep: f32,
    parent_hue: f32,
    dark: bool,
    out: &mut Vec<SunburstSlice>,
) {
    let p_total = t.weight(parent, metric).max(1);
    let mut kids: Vec<u32> = t.children(parent).collect();
    kids.sort_by(|&a, &b| t.weight(b, metric).cmp(&t.weight(a, metric)));

    let mut angle = start_angle;
    for (i, id) in kids.into_iter().enumerate() {
        let w = t.weight(id, metric);
        if w == 0 {
            continue;
        }
        let sweep = (w as f64 / p_total as f64) as f32 * parent_sweep;
        if sweep < MIN_SWEEP_RAD {
            continue;
        }
        let hue = (parent_hue + (i as f32 * 0.015)).rem_euclid(1.0);
        let col = ring_color(hue, depth, dark);
        out.push(SunburstSlice {
            id,
            depth,
            start: angle,
            sweep,
            color: col,
            name: t.name(id).to_string(),
            bytes: w,
            is_dir: t.is_dir(id),
        });
        if t.is_dir(id) && depth < max_depth && out.len() < 420 {
            push_children(t, id, metric, depth + 1, max_depth, angle, sweep, hue, dark, out);
        }
        angle += sweep;
    }
}

fn ring_color(hue: f32, depth: usize, dark: bool) -> Hsla {
    let d = depth.saturating_sub(1) as f32;
    let sat = if dark { (0.72 - d * 0.08).max(0.36) } else { (0.68 - d * 0.08).max(0.34) };
    let lit = if dark { (0.56 + d * 0.06).min(0.80) } else { (0.52 + d * 0.07).min(0.82) };
    hsla(hue, sat, lit, 0.96)
}

/// Polar hit-testing against concentric annular slices.
pub fn hit_test(
    slices: &[SunburstSlice],
    cx: f32,
    cy: f32,
    inner_r: f32,
    ring_w: f32,
    px: f32,
    py: f32,
) -> Option<SunburstHit> {
    let dx = px - cx;
    let dy = py - cy;
    let r = (dx * dx + dy * dy).sqrt();
    if r <= inner_r {
        return Some(SunburstHit::Center);
    }
    if ring_w <= 0.0 {
        return None;
    }
    let depth = ((r - inner_r) / ring_w).floor() as usize + 1;
    let mut a = dy.atan2(dx);
    if a < -std::f32::consts::FRAC_PI_2 {
        a += std::f32::consts::TAU;
    }
    for (idx, s) in slices.iter().enumerate() {
        if s.depth == depth && a >= s.start && a <= s.start + s.sweep {
            return Some(SunburstHit::Slice(idx));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_bounds() {
        assert!((ease_out_cubic(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!(ease_out_cubic(0.5) > 0.5);
    }

    #[test]
    fn polar_hit_test_center_and_rings() {
        let slices = vec![SunburstSlice {
            id: 1,
            depth: 1,
            start: -std::f32::consts::FRAC_PI_2,
            sweep: std::f32::consts::PI,
            color: hsla(0.0, 0.5, 0.5, 1.0),
            name: "a".into(),
            bytes: 100,
            is_dir: true,
        }];
        assert_eq!(hit_test(&slices, 100.0, 100.0, 40.0, 25.0, 100.0, 100.0), Some(SunburstHit::Center));
        assert_eq!(hit_test(&slices, 100.0, 100.0, 40.0, 25.0, 150.0, 100.0), Some(SunburstHit::Slice(0)));
        assert_eq!(hit_test(&slices, 100.0, 100.0, 40.0, 25.0, 50.0, 100.0), None);
    }
}
