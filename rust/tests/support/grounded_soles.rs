//! Observe the painted sole in screen coordinates, independently of the contact annotations.
use super::GroundedWalk;
use crate::motion::{Action, Motion};
use crate::native::{HEIGHT, Placement, WIDTH, desktop_clock};
use crate::pack::{Pack, Page};
use std::path::Path;

// Full-foot exposure intervals from the art direction. The second foot leads 30 ticks later.
const GAITS: [(&str, usize, usize); 4] = [
    ("working", 6, 20),
    ("walk_patrol", 6, 24),
    ("walk_brisk", 5, 19),
    ("walk_scout", 9, 23),
];

// Each frame is an actual projected boot image, independent of its declared contact.
#[derive(Clone)]
struct Exposure {
    image: image::GrayImage,
    alpha: image::GrayImage,
    raw_sole_x: i32,
    world: [f64; 2],
    scale: [f64; 2],
}

impl Exposure {
    fn new(source: &Page, painted: Page, world: [f64; 2], scale: [f64; 2]) -> Self {
        let w = source.width as usize;
        let raw_sole_x = source
            .bgra
            .chunks_exact(w * 4)
            .rev()
            .find_map(|row| {
                let xs: Vec<_> = row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter_map(|(x, p)| (p[3] > 160).then_some(x))
                    .collect();
                (xs.len() >= 5)
                    .then(|| (xs.iter().sum::<usize>() as f64 / xs.len() as f64).round() as i32)
            })
            .expect("no painted boot sole");
        let pixels = painted.bgra.as_chunks::<4>().0;
        let bitmap =
            |bytes| image::GrayImage::from_raw(source.width, source.height, bytes).unwrap();
        let luma = |&[b, g, r, a]: &[u8; 4]| {
            ((u32::from(b) * 11 + u32::from(g) * 59 + u32::from(r) * 30 + u32::from(255 - a) * 37)
                / 100) as u8
        };
        Self {
            raw_sole_x,
            // Low-pass the raster before subpixel registration. Otherwise the
            // one-pixel ink edge can bias a second interpolation toward an integer.
            image: image::imageops::blur(&bitmap(pixels.iter().map(luma).collect()), 0.9),
            alpha: bitmap(pixels.iter().map(|p| p[3]).collect()),
            world,
            scale,
        }
    }

    fn luma(&self, x: i32, y: i32) -> i32 {
        self.image
            .get_pixel_checked(x as u32, y as u32)
            .map_or(94, |v| i32::from(v[0]))
    }

    // Follow the painted shoe's curved lower edge across its full width. A small
    // patch on a single diagonal edge cannot distinguish X and Y translation.
    fn sole_band(&self) -> Vec<Sample> {
        let mut band = Vec::new();
        for x in self.raw_sole_x - 16..=self.raw_sole_x + 16 {
            let edge = (self.alpha.height() * 3 / 4..self.alpha.height())
                .rev()
                .find(|&y| self.alpha.get_pixel(x as u32, y)[0] > 155);
            let Some(edge) = edge else { continue };
            for y in edge as i32 - 12..=edge as i32 + 3 {
                let gx = self.luma(x + 1, y) - self.luma(x - 1, y);
                let gy = self.luma(x, y + 1) - self.luma(x, y - 1);
                let weight = f64::from(gx).hypot(f64::from(gy)).min(100.0);
                if weight > 0.0 {
                    band.push(Sample {
                        x,
                        y,
                        level: f64::from(self.luma(x, y)),
                        weight,
                    });
                }
            }
        }
        assert!(band.len() > 100, "missing painted heel or toe");
        band
    }
}

struct Sample {
    x: i32,
    y: i32,
    level: f64,
    weight: f64,
}

fn register(band: &[Sample], frame: &Exposure, initial: [f64; 2]) -> ([f64; 2], f64) {
    let mut best = initial.map(f64::round);
    let mut score = f64::INFINITY;
    // Joint bilinear registration. Use the previous observed shoe to disambiguate
    // the two boots when they cross; the screen coordinate is never a search input.
    for (radius, step) in [(4, 1.0), (6, 0.25), (4, 0.0625)] {
        let center = best;
        for iy in -radius..=radius {
            for ix in -radius..=radius {
                let [dx, dy] = [
                    center[0] + f64::from(ix) * step,
                    center[1] + f64::from(iy) * step,
                ];
                let x = dx.floor() as i32;
                let y = dy.floor() as i32;
                let fx = dx - f64::from(x);
                let fy = dy - f64::from(y);
                let mut error = 0.0;
                for sample in band {
                    let (u, v) = (sample.x + x, sample.y + y);
                    let a = f64::from(frame.luma(u, v));
                    let b = f64::from(frame.luma(u + 1, v));
                    let c = f64::from(frame.luma(u, v + 1));
                    let d = f64::from(frame.luma(u + 1, v + 1));
                    let level =
                        (1.0 - fy) * ((1.0 - fx) * a + fx * b) + fy * ((1.0 - fx) * c + fx * d);
                    // The near boot can temporarily occlude parts of the far sole.
                    let residual = (level - sample.level).abs().min(14.0);
                    error += residual * residual * sample.weight;
                }
                if error < score {
                    score = error;
                    best = [dx, dy];
                }
            }
        }
    }
    (
        best,
        (score / band.iter().map(|s| s.weight).sum::<f64>()).sqrt(),
    )
}

fn drift(frames: &[Exposure]) -> (f64, f64) {
    let mid = frames.len() / 2;
    let band = frames[mid].sole_band();
    let mut world = vec![[0.0; 2]; frames.len()];
    let mut worst_error: f64 = 0.0;
    for (start, step) in [(mid as isize, 1), (mid as isize - 1, -1)] {
        let mut i = start;
        let mut shift = [0.0; 2];
        while (0..frames.len() as isize).contains(&i) {
            let frame = &frames[i as usize];
            let (measured, error) = register(&band, frame, shift);
            shift = measured;
            world[i as usize] =
                std::array::from_fn(|k| frame.world[k] + measured[k] * frame.scale[k]);
            worst_error = worst_error.max(error);
            i += step;
        }
    }
    let mut diameter: f64 = 0.0;
    for (i, a) in world.iter().enumerate() {
        for b in &world[..i] {
            diameter = diameter.max((a[0] - b[0]).hypot(a[1] - b[1]));
        }
    }
    (diameter, worst_error)
}

fn walking(pack: &Pack, gait: &str) -> Motion {
    (0..128)
        .map(|seed| {
            let mut motion = Motion::for_session(&format!("sole-{seed}"));
            motion.apply(&Action::Working);
            motion
        })
        .find(|m| pack.presentation(m).unwrap().0 == gait)
        .expect("every shipped gait should be reachable from actual session IDs")
}

fn boot_leather_areas(page: &Page, split_x: usize) -> [u32; 2] {
    let mut areas = [0; 2];
    let rows = page
        .bgra
        .as_chunks::<4>()
        .0
        .chunks_exact(page.width as usize);
    for row in rows.skip(page.height as usize * 3 / 4) {
        for (x, &[b, g, r, a]) in row.iter().enumerate() {
            if a > 180 && r > 180 && g > 115 && b < 115 {
                areas[usize::from(x >= split_x)] += 1;
            }
        }
    }
    areas
}

#[test]
fn uphill_scout_keeps_both_boots_visible_at_weight_transfers() {
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
    let pack = Pack::load(&manifest).unwrap();
    // At both weight transfers the scout's boots are side by side around x=123.
    // Measure them separately so the near shoe cannot conceal a missing far toe.
    let transfers = [0, 29, 30, 59];
    for span in [[1652.0, 866.0], [812.0, 1706.0]] {
        for right in [false, true] {
            let mut motion = walking(&pack, "walk_scout");
            motion.set_walk_span(span);
            motion.set_position(if right { 0.45 } else { 1.0 }, 1.0);
            motion.advance(0.01, |m| desktop_clock(&pack, m));
            motion.set_position(0.45, 0.5);
            assert_eq!(motion.facing_right(), right);
            let mut ground = GroundedWalk::default();
            let mut seen = Vec::new();
            for _ in 0..1200 {
                let (clip, phase) = pack.presentation(&motion).unwrap();
                let foot = pack.ground_frame(&motion, clip, phase).unwrap();
                let [w, h] = foot.size;
                let place = Placement::new([0, 0, w, h]);
                let scale = [
                    f64::from(place.w) / f64::from(w),
                    f64::from(place.h) / f64::from(h),
                ];
                let (x, y) = motion.position();
                let world = [(x * span[0]).round(), (y * span[1]).round()];
                let pose = ground.project(foot, &motion, world, scale);
                let tick = (phase * 60.0) as usize;
                if transfers.get(seen.len()) == Some(&tick) {
                    let source = pack.pixels(pack.clip_frame(clip, phase).unwrap());
                    let across = super::float(pose.across);
                    let center = (f64::from(w) - 1.0) * 0.5;
                    let split = center + (123.0 - center) * across + super::float(pose.offset[0]);
                    let painted = boot_leather_areas(&pose.paint(&source), split.round() as usize);
                    for (visible, raw) in painted.into_iter().zip(boot_leather_areas(&source, 123))
                    {
                        assert!(
                            raw > 300 && f64::from(visible) >= 0.80 * across * f64::from(raw),
                            "{clip} frame {tick}, span {span:?}, right={right}: {visible} visible leather pixels from {raw}"
                        );
                    }
                    seen.push(tick);
                    if seen == transfers {
                        break;
                    }
                }
                motion.advance(1.0 / 120.0, |m| desktop_clock(&pack, m));
            }
            assert_eq!(seen, transfers);
        }
    }
}

// Positive and negative controls use the real sole, with displacements applied by
// the image library independently of the walk renderer and of the registration.
fn check_known_shifts(reference: &Exposure) {
    let band = reference.sole_band();
    for [dx, dy] in [[0.0f32, 0.0], [0.625, -0.375], [-3.25, 2.5]] {
        let (w, h) = reference.image.dimensions();
        let image = image::GrayImage::from_fn(w, h, |x, y| {
            image::imageops::interpolate_bilinear(&reference.image, x as f32 - dx, y as f32 - dy)
                .unwrap_or(image::Luma([94]))
        });
        let frame = Exposure {
            image,
            ..reference.clone()
        };
        let (measured, _) = register(&band, &frame, [0.0; 2]);
        let error = (measured[0] - f64::from(dx)).hypot(measured[1] - f64::from(dy));
        assert!(
            error < 0.35,
            "known shift ({dx}, {dy}) measured as {measured:?}"
        );
    }
}

#[test]
fn flat_boot_pixels_stay_planted_on_level_and_diagonal_routes() {
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
    let pack = Pack::load(&manifest).unwrap();
    let mut worst = [0.0_f64; 2];
    let mut failures = Vec::new();
    for (gait, first, last) in GAITS {
        for width in [1920, 2560] {
            // The native window uses physical pixels. Also exercise a 1.5x
            // sprite/stride on the same physical desktop, reporting logical pixels.
            for (zoom_index, zoom) in [1.0, 1.5].into_iter().enumerate() {
                let place = Placement::new([0, 0, 220, 198]);
                let scale = [
                    f64::from(place.w) * zoom / 220.0,
                    f64::from(place.h) * zoom / 198.0,
                ];
                for slope in [-1, 0, 1] {
                    let mut motion = walking(&pack, gait);
                    // Flatten the vertical span for the horizontal control. The two
                    // diagonals use the full 16:9 desk and the actual roaming curve.
                    let span = [
                        f64::from(width) - f64::from(WIDTH) * zoom,
                        if slope == 0 {
                            0.0
                        } else {
                            f64::from(width) * 9.0 / 16.0 - f64::from(HEIGHT) * zoom
                        },
                    ];
                    motion.set_walk_span(span);
                    if slope < 0 {
                        motion.set_position(0.4, 1.0);
                        motion.advance(0.01, |m| desktop_clock(&pack, m));
                    }
                    motion.set_position(0.4, 0.5);
                    let mut ground = GroundedWalk::default();
                    let mut halves = [Vec::new(), Vec::new()];
                    let mut previous_tick = usize::MAX;
                    let mut first_world = None;
                    let mut last_world = [0.0; 2];
                    for _ in 0..1200 {
                        let (clip, phase) = pack.presentation(&motion).unwrap();
                        assert_eq!(clip, gait);
                        let frame = pack.clip_frame(clip, phase).unwrap();
                        let tick = (phase * 60.0) as usize;
                        let (x, y) = motion.position();
                        let world = [(x * span[0]).round(), (y * span[1]).round()];
                        let feet = pack
                            .ground_frame(&motion, clip, phase)
                            .expect("missing gait contacts");
                        let projection = ground.project(feet, &motion, world, scale);
                        first_world.get_or_insert(world);
                        last_world = world;
                        if tick != previous_tick && (first..=last).contains(&(tick % 30)) {
                            let source = pack.pixels(frame);
                            halves[tick / 30].push(Exposure::new(
                                &source,
                                projection.paint(&source),
                                world,
                                scale,
                            ));
                        }
                        if tick == last + 30 {
                            break;
                        }
                        previous_tick = tick;
                        motion.advance(1.0 / 240.0, |m| {
                            let mut clock = desktop_clock(&pack, m);
                            clock.stride = clock.stride.map(|length| length * zoom);
                            clock
                        });
                    }
                    let first_world = first_world.unwrap();
                    assert!(last_world[0] - first_world[0] > 20.0);
                    assert_eq!(
                        (last_world[1] - first_world[1]).total_cmp(&0.0),
                        slope.cmp(&0)
                    );
                    for (boot, exposures) in halves.iter().enumerate() {
                        assert_eq!(exposures.len(), last - first + 1, "{gait} boot {boot}");
                        if (gait, width, zoom_index, slope, boot) == ("working", 1920, 0, 0, 0) {
                            check_known_shifts(&exposures[exposures.len() / 2]);
                        }
                        let (diameter, error) = drift(exposures);
                        let diameter = diameter / zoom;
                        worst[zoom_index] = worst[zoom_index].max(diameter);
                        if diameter > 2.0 || error >= 13.0 {
                            failures.push(format!("{gait}, boot {boot}, width {width}, scale {zoom}, slope {slope}: diameter {diameter:.2}px, image error {error:.1}"));
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    eprintln!(
        "Maximum full-sole diameter at native scale: {:.2}px; simulated 1.5x: {:.2} logical px",
        worst[0], worst[1]
    );
}
