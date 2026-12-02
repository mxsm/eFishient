//! Round, fixed-width luminous numerals painted into a pack's red glass.
use crate::pack::Page;

// Stroke centres in an 8 × 12 design box. Curved bowls stay open when
// the entire desktop character is under 150 pixels tall.
const DIGITS: [&[(u8, u8)]; 10] = [
    &[
        (4, 1),
        (6, 2),
        (7, 4),
        (7, 8),
        (6, 10),
        (4, 11),
        (2, 10),
        (1, 8),
        (1, 4),
        (2, 2),
        (4, 1),
    ],
    &[(2, 3), (4, 1), (4, 11)],
    &[
        (1, 3),
        (2, 2),
        (4, 1),
        (6, 2),
        (7, 4),
        (6, 6),
        (1, 11),
        (7, 11),
    ],
    &[
        (1, 2),
        (4, 1),
        (6, 2),
        (7, 3),
        (7, 4),
        (6, 5),
        (4, 6),
        (3, 6),
        (5, 6),
        (7, 8),
        (7, 9),
        (6, 10),
        (4, 11),
        (1, 10),
    ],
    &[(6, 11), (6, 1), (1, 7), (1, 8), (8, 8)],
    &[
        (7, 1),
        (2, 1),
        (1, 6),
        (4, 5),
        (6, 6),
        (7, 7),
        (7, 9),
        (5, 11),
        (3, 11),
        (1, 10),
    ],
    &[
        (6, 1),
        (4, 2),
        (2, 4),
        (1, 7),
        (1, 9),
        (2, 10),
        (4, 11),
        (6, 10),
        (7, 8),
        (6, 6),
        (4, 5),
        (2, 6),
        (1, 7),
    ],
    &[(1, 1), (7, 1), (3, 11)],
    &[
        (4, 6),
        (2, 5),
        (1, 3),
        (2, 2),
        (4, 1),
        (6, 2),
        (7, 3),
        (6, 5),
        (4, 6),
        (2, 7),
        (1, 9),
        (2, 10),
        (4, 11),
        (6, 10),
        (7, 9),
        (6, 7),
        (4, 6),
    ],
    &[
        (2, 11),
        (4, 10),
        (6, 8),
        (7, 5),
        (7, 3),
        (6, 2),
        (4, 1),
        (2, 2),
        (1, 4),
        (2, 6),
        (4, 7),
        (6, 6),
        (7, 5),
    ],
];

/// Tint the existing glass without extending its silhouette. `right` is
/// the bitmap's eventual presentation orientation, keeping letters readable.
pub fn paint(page: &mut Page, lens: [u32; 4], seconds: u64, right: bool) {
    let [left, top, width, height] = lens;
    let text = format!("{seconds:02}");
    let design_width = (11 * text.len() - 2) as f64;
    let scale = (f64::from(width) / design_width).min(f64::from(height) / 13.0);
    let cx = f64::from(width) * 0.5;
    let cy = f64::from(height) * 0.5;
    for (column, digit) in text.bytes().enumerate() {
        let origin = cx + (column as f64 * 11.0 - design_width * 0.5 + 0.5) * scale;
        let segments = DIGITS[(digit - b'0') as usize];
        let first = (origin - scale * 1.5).floor().max(0.0) as u32;
        let last = (origin + scale * 9.5).ceil().min(f64::from(width)) as u32;
        for y in 0..height {
            let v = (f64::from(y) + 0.5 - cy) / scale + 6.0;
            for x in first..last {
                let u = (f64::from(x) + 0.5 - origin) / scale;
                let distance = segments
                    .windows(2)
                    .map(|p| {
                        let (ax, ay) = (f64::from(p[0].0), f64::from(p[0].1));
                        let dx = f64::from(p[1].0) - ax;
                        let dy = f64::from(p[1].1) - ay;
                        let t =
                            (((u - ax) * dx + (v - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                        let du = u - ax - t * dx;
                        let dv = v - ay - t * dy;
                        du * du + dv * dv
                    })
                    .fold(f64::INFINITY, f64::min)
                    .sqrt();
                let edge = (distance - 1.05) * scale;
                let ink = (0.5 - edge).clamp(0.0, 1.0);
                let glow = 0.13 * (1.0 - edge.max(0.0) / scale.max(1.0)).max(0.0);
                let opacity = ink + (1.0 - ink) * glow;
                if opacity == 0.0 {
                    continue;
                }
                let px = left + if right { x } else { width - 1 - x };
                let i = (((top + y) * page.width + px) * 4) as usize;
                let p = &mut page.bgra[i..i + 4];
                let alpha = f64::from(p[3]) / 255.0;
                for (channel, tint) in p[..3].iter_mut().zip([187.0, 246.0, 255.0]) {
                    *channel = (f64::from(*channel) * (1.0 - opacity) + tint * alpha * opacity)
                        .round() as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn digits_stay_inside_the_lens_and_remain_legible_at_sprite_size() {
        let lens = [4, 3, 25, 16];
        let base = Page {
            width: 34,
            height: 23,
            bgra: [23, 31, 163, 183].repeat(34 * 23),
        };
        let mut shapes = HashSet::new();
        for seconds in 0..10 {
            let mut front = base.clone();
            let mut mirrored = base.clone();
            paint(&mut front, lens, seconds, true);
            paint(&mut mirrored, lens, seconds, false);
            let mut lit = 0;
            for y in 0..23 {
                for x in 0..34 {
                    let at = (y * 34 + x) * 4;
                    let pixel = &front.bgra[at..at + 4];
                    if (4..29).contains(&x) && (3..19).contains(&y) {
                        let reverse = (y * 34 + 32 - x) * 4;
                        assert_eq!(pixel, &mirrored.bgra[reverse..reverse + 4]);
                        assert_eq!(pixel[3], 183);
                        assert!(pixel[..3].iter().all(|c| *c <= pixel[3]));
                        lit += usize::from(pixel[1] > 100);
                    } else {
                        assert_eq!(pixel, &base.bgra[at..at + 4]);
                    }
                }
            }
            assert!(lit >= 40, "dark or clipped digit {seconds}");
            assert!(shapes.insert(front.bgra), "repeated glyph {seconds}");
        }
    }
}
