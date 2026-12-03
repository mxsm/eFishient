//! Catch a mis-scaled or cropped poster accidentally baked into a walking loop.
use image::RgbaImage;
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Deserialize)]
struct Catalog {
    pages: Vec<Sheet>,
    clips: BTreeMap<String, Clip>,
    playback: Playback,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sheet {
    atlas: String,
    frame_size: [u32; 2],
    columns: u32,
}

#[derive(Deserialize)]
struct Clip {
    page: usize,
    frames: Vec<u32>,
}

#[derive(Deserialize)]
struct Playback {
    gaits: Vec<Gait>,
}

#[derive(Deserialize)]
struct Gait {
    clip: String,
}

struct Silhouette {
    mass: f64,
    x: f64,
    y: f64,
}

fn silhouette(image: &RgbaImage, sheet: &Sheet, cell: u32) -> Silhouette {
    let [width, height] = sheet.frame_size;
    let left = cell % sheet.columns * width;
    let top = cell / sheet.columns * height;
    let (mut mass, mut sum_x, mut sum_y) = (0u64, 0u64, 0u64);
    for y in 0..height {
        for x in 0..width {
            let alpha = u64::from(image.get_pixel(left + x, top + y)[3]);
            mass += alpha;
            sum_x += u64::from(x) * alpha;
            sum_y += u64::from(y) * alpha;
        }
    }
    assert!(mass > 0, "{} has empty gait cell {cell}", sheet.atlas);
    Silhouette {
        mass: mass as f64 / 255.0,
        x: sum_x as f64 / mass as f64,
        y: sum_y as f64 / mass as f64,
    }
}

#[test]
fn all_five_working_cycles_keep_their_scale_and_center_at_every_boundary() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight");
    let catalog: Catalog =
        serde_json::from_slice(&fs::read(directory.join("pack.json")).unwrap()).unwrap();
    assert_eq!(catalog.playback.gaits.len(), 5);
    for gait in &catalog.playback.gaits {
        let clip = &catalog.clips[&gait.clip];
        assert_eq!(clip.frames.len(), 60, "{}", gait.clip);
        let sheet = &catalog.pages[clip.page];
        let pixels = image::open(directory.join(&sheet.atlas))
            .unwrap()
            .into_rgba8();
        let poses: Vec<_> = clip
            .frames
            .iter()
            .map(|&cell| silhouette(&pixels, sheet, cell))
            .collect();
        // The artist's steps move the center by up to ~1.3 source pixels, and
        // change apparent area by <2% per frame. Leave room for normal leg/arm motion.
        for (i, a) in poses.iter().enumerate() {
            let next = (i + 1) % poses.len();
            let b = &poses[next];
            let scale = a.mass.max(b.mass) / a.mass.min(b.mass);
            let distance = (a.x - b.x).hypot(a.y - b.y);
            assert!(
                scale <= 1.12 && distance <= 0.025 * f64::from(sheet.frame_size[0]),
                "{} frames {i} → {next}: area ratio {scale:.3}, center jump {distance:.2}px",
                gait.clip
            );
        }
    }
}
