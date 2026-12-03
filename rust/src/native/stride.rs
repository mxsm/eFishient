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
    ankle: i32,
    midstance: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Projection {
    Feet(FootProjection),
    Wheels(i32),
}

impl Projection {
    pub fn wheels(motion: &Motion) -> Option<Self> {
        // Depth travel is foreshortened on the desktop. Pitch the entire
        // vehicle together, then square it to the camera at the pivot.
        let [dx, dy] = motion.ground_direction();
        let pitch = (dy.atan2(dx.abs()) * 0.5).clamp(-0.10, 0.10);
        let bank = motion.ride_turn_phase().unwrap_or(0.0);
        let angle = fixed(pitch * (1.0 - bank));
        (angle != 0).then_some(Self::Wheels(angle))
    }

    pub fn paint(self, source: &Page) -> Page {
        let angle = match self {
            Self::Feet(feet) => return feet.paint(source),
            Self::Wheels(angle) => angle,
        };
        let (sin, cos) = float(angle).sin_cos();
        let w = source.width as usize;
        let cx = (f64::from(source.width) - 1.0) / 2.0;
        let cy = (f64::from(source.height) - 1.0) / 2.0;
        let mut page = Page {
            width: source.width,
            height: source.height,
            bgra: vec![0; source.bgra.len()],
        };
        for (y, row) in page.bgra.chunks_exact_mut(w * 4).enumerate() {
            let dy = y as f64 - cy;
            let mut sx = cx - cos * cx + sin * dy;
            let mut sy = cy + sin * cx + cos * dy;
            for pixel in row.as_chunks_mut::<4>().0 {
                *pixel = bilinear(source, sx, sy);
                sx += cos;
                sy -= sin;
            }
        }
        page
    }
}

const PRECISION: f64 = 256.0;
const BOOT_HEIGHT: f64 = 0.10;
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
        let cx = (w - 1.0) / 2.0;
        // Going uphill, pitch about the middle of the planted steps. The boots
        // are drawn ahead of the cell centre; lifting both would crush the lead toe.
        let baseline = if depth < 0.0 {
            (cx - foot.midstance_x) * depth
        } else {
            let clearance = (h - y - 4.0).max(0.0);
            -(depth * length * 0.75 - clearance).max(0.0)
        };
        let along = x - cx;
        let local = [cx + sign * along * across, y + along * depth + baseline];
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
                fixed(correction[1] / scale[1] + baseline),
            ],
            ankle: fixed((y - h * BOOT_HEIGHT).max(1.0)),
            midstance: fixed(foot.midstance_x - cx),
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
        let ankle = float(self.ankle);
        // The housing reaches down to the hips. Keep that entire portion
        // pixel-identical, even on a long diagonal through a tall work area.
        let knee = (ankle - h as f64 * 0.08).max(0.0);
        let boot_height = h as f64 * BOOT_HEIGHT;
        let cx = (w as f64 - 1.0) / 2.0;
        let mut bgra = source.bgra.clone();
        // First undo the ground-plane depth displacement, then the foreshortening.
        // A piecewise linear envelope keeps the inverse defined in very tall work areas.
        let (rise, drop) = if depth < 0.0 {
            // Leave at least half a shin above the leather and a transparent
            // margin below the trailing sole.
            (
                (ankle - knee) * 0.5,
                (h as f64 - ankle - boot_height - 3.0).max(0.0),
            )
        } else {
            (h as f64 * 0.20, h as f64 * 0.20)
        };
        // In a steep climb the side-view shaft stays more upright than the
        // ground. Keep the sole on its original path through the weight transfer.
        let ankle_depth = depth.max(-across * 30.0_f64.to_radians().tan());
        let ankle_origin = oy + float(self.midstance) * (depth - ankle_depth);
        for x in 0..w {
            let u = x as f64 - cx;
            let along = u - ox;
            let shift = (oy + along * depth / across).clamp(-rise, drop);
            let ankle_shift = (ankle_origin + along * ankle_depth / across)
                .clamp(-rise, drop)
                .clamp(shift - boot_height * 0.5, shift + boot_height * 0.5);
            // A leg can compress while travelling up-screen. Leave two source
            // pixels between ankle and hip instead of folding the scanlines.
            let band = (ankle - knee).max(2.0 - ankle_shift).max(1.0);
            let ankle_row = knee + band + ankle_shift;
            let contact_row = knee + band + boot_height + shift;
            for y in knee.ceil() as usize..h {
                let row = y as f64;
                let sy = if row < ankle_row {
                    knee + (row - knee) / (1.0 + ankle_shift / band)
                } else if ankle_shift != shift && row < contact_row {
                    knee + band + (row - ankle_row) * boot_height / (contact_row - ankle_row)
                } else {
                    row - shift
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
                midstance_x: contact[0],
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
            if pack.rolling(&m) || !seen.insert(gait) {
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
