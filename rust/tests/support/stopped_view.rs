//! Exercise the same native sprite compositor that paints a layered Windows pet.
//! The optional frame dump is the input to tools/walklight-art/preview_gallery.py.
use super::*;
use crate::motion::STOPPED_TIMEOUT;
use std::{fs, path::Path};

const FPS: u32 = 30;

fn paint(avatar: &mut Avatar, motion: &mut Motion, scene: Scene<'_>) -> Option<u64> {
    avatar
        .render(motion, scene, &mut None)
        .unwrap()
        .stopped_remaining
}

fn viewport(platform: &Platform, bounds: RECT) -> Avatar {
    let mut avatar = Avatar::new(platform, "Walklight", bounds, &mut None).unwrap();
    // Exercise the readable DIB surface even on machines that also support D3D.
    drop(avatar.gpu.take());
    win(layer_style(avatar.hwnd())).unwrap();
    avatar.label.bgra.fill(0);
    avatar
}

#[test]
#[ignore = "renders the seated countdown into offscreen Windows viewports"]
fn stopped_view_shows_the_session_clock_then_blooms_once() {
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
    let packs = [Pack::load(&manifest).unwrap()];
    let clock = |motion: &Motion| desktop_clock(&packs[0], motion);
    let right = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } - WIDTH;
    let bounds = RECT {
        left: right - 1920,
        top: 0,
        right,
        bottom: 1080,
    };
    let live = || Scene {
        packs: &packs,
        selected: 0,
        preview: None,
        bounds,
        reduce: false,
        drag: None,
    };
    let platform = Platform::init().unwrap();
    let mut avatar = viewport(&platform, bounds);
    let mut motion = Motion::for_session("gallery");
    motion.set_walk_span(walk_span(bounds));
    motion.apply(&Action::Working);
    motion.advance(0.35, clock);
    paint(&mut avatar, &mut motion, live());
    motion.apply(&Action::Stop);

    let out = std::env::var_os("EFISHIENT_STOPPED_FRAMES").map(PathBuf::from);
    let mut samples = Vec::new();
    let mut saw_zero = false;
    let mut seen_seconds = std::collections::HashSet::new();
    let deadline = (STOPPED_TIMEOUT * f64::from(FPS)).round() as u32;
    let bloom = packs[0].clip_duration("delete_stopped").unwrap();
    let end = deadline + (bloom * f64::from(FPS)).ceil() as u32 + 4;
    let mut previous = 0;
    // Advance the real clock through the omitted middle of the minute in one step.
    for tick in (0..=end).filter(|&i| i <= 3 * FPS || i >= deadline.saturating_sub(3 * FPS)) {
        motion.advance(f64::from(tick - previous) / f64::from(FPS), clock);
        previous = tick;
        if let Some(seconds) = paint(&mut avatar, &mut motion, live()) {
            seen_seconds.insert(seconds);
            saw_zero |= seconds == 0 && avatar.shown;
        }
        if let Some(out) = &out {
            let mut pixels = avatar.dib.pixels().to_vec();
            if !avatar.shown {
                pixels.fill(0);
            }
            fs::write(out.join(format!("{tick}.bgra")), pixels).unwrap();
            samples.push(tick);
        }
    }
    assert!(saw_zero && !avatar.shown);
    assert!(
        [STOPPED_TIMEOUT as u64, 3, 2, 1]
            .iter()
            .all(|s| seen_seconds.contains(s))
    );
    if let Some(out) = &out {
        let body = Placement::new(packs[0].clip_frame("stopped", 0.0).unwrap().rect);
        let metadata = json!({
            "width": WIDTH, "height": HEIGHT, "fps": FPS, "deadline": deadline, "ticks": samples,
            "crop": [body.x, body.y, body.x + body.w, body.y + body.h],
        });
        fs::write(out.join("frames.json"), metadata.to_string()).unwrap();
    }

    // Late-discovered sessions share a pack but carry independent clocks. The
    // front-facing signal must read identically after walking in either direction.
    let mut other = viewport(&platform, bounds);
    let mut left_walker = Motion::for_session("left-walker");
    left_walker.set_walk_span(walk_span(bounds));
    left_walker.set_position(1.0, 0.5);
    left_walker.apply(&Action::Working);
    left_walker.advance(0.15, clock);
    assert!(!left_walker.facing_right());
    left_walker.apply(&Action::Stop);
    motion.apply(&Action::Begin);
    paint(&mut avatar, &mut motion, live());
    assert!(avatar.shown && motion.stopped_remaining_seconds().is_none());
    motion.apply(&Action::Stop);
    assert!(motion.facing_right());
    for session in [&mut left_walker, &mut motion] {
        session.sync_stopped_age(18.25, true);
        session.advance(1.0, clock);
    }
    paint(&mut other, &mut left_walker, live());
    let before_seconds = paint(&mut avatar, &mut motion, live()).unwrap();
    assert!(other.dib.pixels() == avatar.dib.pixels());
    let before = avatar.dib.pixels().to_vec();
    left_walker.sync_stopped_age(32.25, false);
    let other_seconds = paint(&mut other, &mut left_walker, live()).unwrap();
    assert_ne!(before_seconds, other_seconds);
    assert!(other.dib.pixels() != before);
    assert_eq!(
        paint(&mut avatar, &mut motion, live()),
        Some(before_seconds)
    );
    assert!(avatar.dib.pixels() == before);
    left_walker.apply(&Action::Delete);
    assert_eq!(
        paint(&mut other, &mut left_walker, live()),
        Some(other_seconds)
    );

    let mut preview = |avatar: &mut Avatar, seconds| {
        let clip = Preview {
            clip: "stopped".into(),
            seconds,
        };
        paint(
            avatar,
            &mut motion,
            Scene {
                preview: Some(&clip),
                reduce: true,
                ..live()
            },
        )
    };
    let start_seconds = STOPPED_TIMEOUT as u64;
    assert_eq!(preview(&mut avatar, 0.1), Some(start_seconds));
    let steady = avatar.dib.pixels().to_vec();
    assert_eq!(preview(&mut avatar, 0.8), Some(start_seconds));
    assert!(
        avatar.dib.pixels() == steady,
        "reduced motion moved between ticks"
    );
    assert_eq!(preview(&mut avatar, STOPPED_TIMEOUT - 0.2), Some(1));
    assert_eq!(preview(&mut avatar, STOPPED_TIMEOUT), Some(0));
    assert_eq!(preview(&mut avatar, STOPPED_TIMEOUT + 0.2), None);
    assert!(!avatar.shown);
    assert_eq!(
        preview(&mut avatar, STOPPED_TIMEOUT + bloom + 0.45),
        Some(start_seconds)
    );
    assert!(avatar.shown);
    assert_eq!(
        paint(&mut avatar, &mut motion, live()),
        Some(before_seconds)
    );
}
