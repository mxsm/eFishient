//! Project the lower legs of a side-view walk along the desktop ground plane.
use crate::{
    motion::Motion,
    pack::{GroundFrame, Page},
};

#[derive(Default)]
pub(super) struct GroundedWalk {
    support: Option<Support>,
}

struct Support {
    boot: u8,
    right: bool,
    bout: u64,
    world: [f64; 2],
    correction: [f64; 2],
    heading: [f64; 2],
    turning: bool,
}

/// Fixed-point keys let both renderers reuse a pose until a visible change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FootProjection {
    across: i32,
    depth: i32,
    offset: [i32; 2],
    sole: i32,
}

const PRECISION: f64 = 256.0;
fn fixed(value: f64) -> i32 {
    (value * PRECISION).round() as i32
}
fn float(value: i32) -> f64 {
    f64::from(value) / PRECISION
}

impl GroundedWalk {
    pub fn reset(&mut self) {
        self.support = None;
    }

    pub fn project(
        &mut self,
        foot: GroundFrame,
        motion: &Motion,
        route: [f64; 2],
        scale: [f64; 2],
    ) -> FootProjection {
        let [w, h] = foot.size.map(f64::from);
        let [width, height] = foot.size;
        let placed = super::Placement::new([0, 0, width, height]);
        let [walk_width, walk_height] = foot.walk_size;
        let walk = super::Placement::new([0, 0, walk_width, walk_height]);
        let zoom = [
            scale[0] * w / f64::from(placed.w),
            scale[1] * h / f64::from(placed.h),
        ];
        let length = foot.length * f64::from(walk.w) / f64::from(walk_width) * zoom[0] / scale[0];
        let [x, y] = foot.contact;
        let right = motion.facing_right();
        let sign = if right { 1.0 } else { -1.0 };
        let (_, bout) = motion.walk_seed_and_bout();
        // A planted sole retains its direction while the body follows a curve.
        let heading = self
            .support
            .as_ref()
            .filter(|previous| {
                !foot.turning
                    && !previous.turning
                    && previous.right == right
                    && previous.boot == foot.stance
                    && previous.bout == bout
            })
            .map_or_else(|| motion.ground_direction(), |previous| previous.heading);
        let [dx, dy] = heading;
        // The front-facing, double-support drawing is square to the screen.
        let side = if foot.turning {
            (motion.horizontal_speed_fraction() / 0.14).min(1.0)
        } else {
            1.0
        };
        let across = 1.0 + (dx.abs().max(0.25) - 1.0) * side;
        let depth = dy * side * scale[0] / scale[1];
        // The atlas has a small transparent margin below the boots. Pitch the
        // ground plane about its downhill toe so that a long step cannot clip.
        let inset = (depth.abs() * length * 0.75 - (h - y - 4.0).max(0.0)).max(0.0);
        let cx = (w - 1.0) / 2.0;
        let along = x - cx;
        let local = [cx + sign * along * across, y + along * depth - inset];
        let world = [
            route[0] + f64::from(placed.x) * zoom[0] + local[0] * scale[0],
            route[1] + f64::from(placed.y) * zoom[1] + local[1] * scale[1],
        ];
        let mut target = world;
        if let Some(previous) = &self.support
            && previous.bout == bout
        {
            if previous.boot == foot.stance && previous.right == right {
                // A long UI stall can skip a full stride and land on the same boot again.
                let gap = (previous.world[0] - world[0]).hypot(previous.world[1] - world[1]);
                if gap < length * scale[0] * 0.65 {
                    target = previous.world;
                }
            } else if previous.right != right && foot.turning {
                // Both soles are down in the frontal drawing. Transfer weight to the
                // opposite shoe without translating it on the frame where the art flips.
                target = [
                    world[0] + previous.correction[0],
                    world[1] + previous.correction[1],
                ];
            }
        }
        let correction = [target[0] - world[0], target[1] - world[1]];
        self.support = Some(Support {
            boot: foot.stance,
            right,
            bout,
            world: target,
            correction,
            heading,
            turning: foot.turning,
        });
        FootProjection {
            across: fixed(across),
            depth: fixed(depth),
            offset: [
                fixed(sign * correction[0] / scale[0]),
                fixed(correction[1] / scale[1] - inset),
            ],
            // Apply the complete ground transform to the whole boot, including
            // the heel and welt. Confine the interpolation to the shin.
            sole: fixed((y - h * 0.10).max(1.0)),
        }
    }
}

impl FootProjection {
    /// Inverse-map the leg region to the packed frame. Above the knees the
    /// original pixels are copied exactly, so the housing and plaque stay rigid.
    pub fn paint(self, source: &Page) -> Page {
        let (w, h) = (source.width as usize, source.height as usize);
        let (across, depth) = (float(self.across), float(self.depth));
        let [ox, oy] = self.offset.map(float);
        let sole = float(self.sole);
        // The housing reaches down to the hips. Keep that entire portion
        // pixel-identical, even on a long diagonal through a tall work area.
        let knee = (sole - h as f64 * 0.08).max(0.0);
        let cx = (w as f64 - 1.0) / 2.0;
        let mut bgra = source.bgra.clone();
        // First undo the ground-plane depth displacement, then the foreshortening.
        // A piecewise linear envelope keeps the inverse defined in very tall work areas.
        for x in 0..w {
            let u = x as f64 - cx;
            let limit = h as f64 * 0.20;
            let shift = (oy + (u - ox) * depth / across).clamp(-limit, limit);
            // A leg can compress while travelling up-screen. Leave two source
            // pixels between ankle and hip instead of folding the scanlines.
            let band = (sole - knee).max(2.0 - shift).max(1.0);
            for y in knee.ceil() as usize..h {
                let row = y as f64;
                let sy = if row >= knee + band + shift {
                    row - shift
                } else {
                    knee + (row - knee) / (1.0 + shift / band)
                };
                let weight = ((sy - knee) / band).clamp(0.0, 1.0);
                let sx = cx + (u - ox * weight) / (1.0 + (across - 1.0) * weight);
                let dst = (y * w + x) * 4;
                bgra[dst..dst + 4].copy_from_slice(&bilinear(source, sx, sy));
            }
        }
        Page {
            width: source.width,
            height: source.height,
            bgra,
        }
    }
}

/// Interpolate premultiplied channels together, including transparent space
/// outside the cell. Nearest-texel sampling would reintroduce a pixel of jitter.
fn bilinear(source: &Page, x: f64, y: f64) -> [u8; 4] {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let fx = ((x - f64::from(ix)) * 256.0).round() as u32;
    let fy = ((y - f64::from(iy)) * 256.0).round() as u32;
    let pixels = source.bgra.as_chunks::<4>().0;
    let texel = |x: i32, y: i32| {
        if (0..source.width as i32).contains(&x) && (0..source.height as i32).contains(&y) {
            pixels[y as usize * source.width as usize + x as usize]
        } else {
            [0; 4]
        }
    };
    let a = texel(ix, iy);
    let b = texel(ix + 1, iy);
    let c = texel(ix, iy + 1);
    let d = texel(ix + 1, iy + 1);
    std::array::from_fn(|i| {
        let upper = u32::from(a[i]) * (256 - fx) + u32::from(b[i]) * fx;
        let lower = u32::from(c[i]) * (256 - fx) + u32::from(d[i]) * fx;
        ((upper * (256 - fy) + lower * fy + 32768) >> 16) as u8
    })
}

#[cfg(test)]
#[path = "../../tests/support/grounded_soles.rs"]
mod grounded_soles;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        motion::Action,
        native::{Placement, desktop_clock},
        pack::Pack,
    };
    use std::path::Path;

    #[test]
    fn a_turn_with_a_different_frame_size_keeps_its_support_in_screen_coordinates() {
        let mut motion = Motion::new();
        motion.set_walk_span([1600.0, 850.0]);
        motion.set_position(1.0, 0.0);
        motion.apply(&Action::Working);
        let mut walk = GroundedWalk::default();
        let mut planted = None;
        for (size, contact, turning) in [
            ([220, 198], [110.0, 184.0], false),
            ([300, 200], [150.0, 178.0], true),
        ] {
            let foot = GroundFrame {
                contact,
                size,
                walk_size: [220, 198],
                length: 70.0,
                stance: 0,
                turning,
            };
            let [w, h] = size;
            let place = Placement::new([0, 0, w, h]);
            let scale = [
                f64::from(place.w) / f64::from(w),
                f64::from(place.h) / f64::from(h),
            ];
            let pose = walk.project(foot, &motion, [0.0, 0.0], scale);
            let pixel = [
                f64::from(place.x) + (contact[0] + super::float(pose.offset[0])) * scale[0],
                f64::from(place.y) + (contact[1] + super::float(pose.offset[1])) * scale[1],
            ];
            let prior = planted.get_or_insert(pixel);
            assert!((prior[0] - pixel[0]).hypot(prior[1] - pixel[1]) < 0.01);
        }
    }

    #[test]
    fn slope_projection_keeps_the_boot_outline_inside_the_actual_walk_and_turn_cells() {
        let pack = Pack::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json"),
        )
        .unwrap();
        let mut seen = std::collections::HashSet::new();
        for seed in 0..100 {
            let mut m = Motion::for_session(&format!("slope-{seed}"));
            m.apply(&Action::Working);
            m.set_walk_span([1652.0, 866.0]);
            m.set_position(0.97, 0.50);
            let gait = pack.presentation(&m).unwrap().0;
            if !seen.insert(gait) {
                continue;
            }
            for uphill in [false, true] {
                let mut m = Motion::for_session(&format!("slope-{seed}"));
                m.apply(&Action::Working);
                m.set_walk_span([1652.0, 866.0]);
                if uphill {
                    m.set_position(0.5, 1.0);
                    m.advance(0.1, |m| desktop_clock(&pack, m));
                }
                m.set_position(0.97, 0.5);
                let mut walker = GroundedWalk::default();
                for _ in 0..720 {
                    m.advance(1.0 / 60.0, |m| desktop_clock(&pack, m));
                    let (x, y) = m.position();
                    let (clip, phase) = pack.presentation(&m).unwrap();
                    let foot = pack.ground_frame(&m, clip, phase).unwrap();
                    let [w, h] = foot.size;
                    let place = Placement::new([0, 0, w, h]);
                    let shape = walker.project(
                        foot,
                        &m,
                        [(x * 1652.0).round(), (y * 866.0).round()],
                        [
                            f64::from(place.w) / f64::from(w),
                            f64::from(place.h) / f64::from(h),
                        ],
                    );
                    let frame = pack.clip_frame(clip, phase).unwrap();
                    let original = pack.pixels(frame);
                    let sprite = shape.paint(&original);
                    let housing = (w * (h * 74 / 100) * 4) as usize;
                    assert!(
                        sprite.bgra[..housing] == original.bgra[..housing],
                        "{clip}: housing deformed"
                    );
                    let bottom = &sprite.bgra[(w * (h - 1) * 4) as usize..];
                    assert!(
                        bottom.as_chunks::<4>().0.iter().all(|p| p[3] < 32),
                        "{clip} at {phase} clips a boot"
                    );
                }
            }
            if seen.len() == 4 {
                break;
            }
        }
        assert_eq!(seen.len(), 4);
    }
}
