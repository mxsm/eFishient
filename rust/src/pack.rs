use crate::{
    animation::{LocalTool, Playback},
    motion::{Motion, TOOL_LOCAL, TOOL_LOCAL_ATTENTION, is_local_tool},
};
use image::codecs::png::PngDecoder;
use image::{DynamicImage, ImageDecoder, Limits};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::rc::Rc;

const BASE_SLOTS: [&str; 5] = ["working", "waiting", "attention", "stopped", "offline"];
const TOOL_NETWORK: &str = "tool.network";
const DELETED: &str = "lifecycle.deleted";
const MANIFEST_LIMIT: u64 = 1024 * 1024;
const PNG_FILE_LIMIT: u64 = 48 * 1024 * 1024;
const PAGE_LIMIT: u64 = 64 * 1024 * 1024;
const PACK_LIMIT: u64 = 512 * 1024 * 1024;
const MAX_PAGES: usize = 64;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManifestV1 {
    schema_version: u32,
    id: String,
    name: String,
    atlas: String,
    frame_size: [u32; 2],
    columns: u32,
    slots: BTreeMap<String, String>,
    clips: BTreeMap<String, LegacyClip>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyClip {
    frames: Vec<u32>,
    fps: f64,
    #[serde(rename = "loop")]
    looping: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageSpec {
    atlas: String,
    frame_size: [u32; 2],
    columns: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    page: usize,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    group: Option<String>,
    frames: Vec<u32>,
    fps: f64,
    #[serde(rename = "loop")]
    looping: bool,
    #[serde(default, deserialize_with = "crate::animation::present_value")]
    countdown: Option<Countdown>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Countdown {
    lens: [u32; 4],
    loop_from: usize,
    #[serde(default, deserialize_with = "crate::animation::present_value")]
    offsets: Option<Vec<[i32; 2]>>,
}

impl Clip {
    fn exposure(&self, phase: f64) -> usize {
        ((phase.clamp(0.0, 1.0) * self.frames.len() as f64) as usize).min(self.frames.len() - 1)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    id: String,
    name: String,
    pages: Vec<PageSpec>,
    slots: BTreeMap<String, String>,
    clips: BTreeMap<String, Clip>,
    #[serde(default)]
    playback: Playback,
}

impl From<ManifestV1> for Manifest {
    fn from(v: ManifestV1) -> Self {
        Self {
            schema_version: v.schema_version,
            id: v.id,
            name: v.name,
            pages: vec![PageSpec {
                atlas: v.atlas,
                frame_size: v.frame_size,
                columns: v.columns,
            }],
            slots: v.slots,
            clips: v
                .clips
                .into_iter()
                .map(|(name, c)| {
                    (
                        name,
                        Clip {
                            page: 0,
                            label: None,
                            group: None,
                            frames: c.frames,
                            fps: c.fps,
                            looping: c.looping,
                            countdown: None,
                        },
                    )
                })
                .collect(),
            playback: Playback::default(),
        }
    }
}

/// Premultiplied BGRA8. The D2D upload, layered window, blend and hit mask
/// all use these same pixels, without keeping a second copy of the atlas.
#[derive(Clone, Debug)]
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub page: usize,
    pub rect: [u32; 4],
}

#[derive(Clone, Copy)]
pub(crate) struct GroundFrame {
    pub contact: [f64; 2],
    pub midstance_x: f64,
    pub size: [u32; 2],
    pub walk_size: [u32; 2],
    pub length: f64,
    // Even/odd identifies the supporting boot. A turn retains its entry boot.
    pub stance: u8,
    pub turning: bool,
}

#[derive(Debug)]
pub struct Pack {
    pub id: String,
    pub name: String,
    // Each referenced cell is compressed separately. Entering another action
    // only decompresses one small frame; it never decodes another whole PNG.
    cells: Vec<BTreeMap<u32, Box<[u8]>>>,
    last_frame: RefCell<Option<(Frame, Rc<Page>)>>,
    specs: Vec<PageSpec>,
    slots: BTreeMap<String, String>,
    clips: BTreeMap<String, Clip>,
    playback: Playback,
    pub local_tool_preference: Option<usize>,
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let metadata = file.metadata().map_err(|err| err.to_string())?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(format!(
            "{} 不是普通文件或超过 {limit} 字节",
            path.display()
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} 超过 {limit} 字节", path.display()));
    }
    Ok(bytes)
}

impl Manifest {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Version {
            #[serde(rename = "schemaVersion")]
            value: u32,
        }
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        let v: Version = serde_json::from_slice(bytes).map_err(|err| format!("JSON: {err}"))?;
        let manifest: Self = match v.value {
            1 => serde_json::from_slice::<ManifestV1>(bytes).map(Into::into),
            2 => serde_json::from_slice(bytes),
            _ => return Err(format!("不支持 schemaVersion {}", v.value)),
        }
        .map_err(|err| format!("JSON: {err}"))?;
        if manifest.schema_version != v.value
            || manifest.id.trim().is_empty()
            || manifest.name.trim().is_empty()
        {
            return Err("需要有效的动画包版本、id 和 name".into());
        }
        if manifest.pages.is_empty() || manifest.pages.len() > MAX_PAGES {
            return Err(format!("图集页数须在 1–{MAX_PAGES} 之间"));
        }
        let mut names = BTreeSet::new();
        for spec in &manifest.pages {
            if !valid_atlas_name(&spec.atlas) || !names.insert(spec.atlas.to_ascii_lowercase()) {
                return Err(format!("{} 需要唯一的同目录 PNG 文件名", spec.atlas));
            }
            if spec.columns == 0 || spec.frame_size.iter().any(|n| !(1..=2048).contains(n)) {
                return Err("columns 必须大于零，frameSize 各边必须在 1–2048 之间".into());
            }
        }
        for slot in BASE_SLOTS {
            if !manifest.slots.contains_key(slot) {
                return Err(format!("缺少 slots.{slot}"));
            }
        }
        for (slot, name) in &manifest.slots {
            if !BASE_SLOTS.contains(&slot.as_str())
                && !matches!(
                    slot.as_str(),
                    TOOL_LOCAL | TOOL_LOCAL_ATTENTION | TOOL_NETWORK | DELETED
                )
            {
                return Err(format!("未知槽位 slots.{slot}"));
            }
            let clip = manifest
                .clips
                .get(name)
                .ok_or_else(|| format!("slots.{slot} 指向未知片段 {name}"))?;
            if slot == DELETED && clip.looping {
                return Err(format!("slots.{slot} 需要单次播放的片段"));
            }
        }
        for (name, c) in &manifest.clips {
            if name.trim().is_empty()
                || c.frames.is_empty()
                || !(c.fps > 0.0 && c.fps <= 240.0)
                || !(c.frames.len() as f64 / c.fps).is_finite()
                || c.page >= manifest.pages.len()
                || c.label
                    .as_ref()
                    .is_some_and(|label| label.trim().is_empty())
                || c.group
                    .as_ref()
                    .is_some_and(|group| group.trim().is_empty())
            {
                return Err(format!("clips.{name} 需要有效的名称、图集页、帧序列和速度"));
            }
            if let Some(timer) = &c.countdown {
                let [x, y, w, h] = timer.lens;
                let [width, height] = manifest.pages[c.page].frame_size;
                let fits = |[dx, dy]: [i32; 2]| {
                    x.checked_add_signed(dx)
                        .is_some_and(|left| left <= width - w)
                        && y.checked_add_signed(dy)
                            .is_some_and(|top| top <= height - h)
                };
                if manifest.slots.get("stopped") != Some(name)
                    || timer.loop_from >= c.frames.len()
                    || !(1..=width).contains(&w)
                    || !(1..=height).contains(&h)
                    || !fits([0, 0])
                    || timer.offsets.as_ref().is_some_and(|offsets| {
                        offsets.len() != c.frames.len() || !offsets.iter().copied().all(fits)
                    })
                {
                    return Err(format!(
                        "clips.{name}.countdown 的灯位、偏移或呼吸起始帧无效"
                    ));
                }
            }
        }
        manifest
            .playback
            .validate(|id| manifest.clips.contains_key(id))?;
        manifest.playback.validate_strides(|id| {
            let clip = &manifest.clips[id];
            (clip.frames.len(), manifest.pages[clip.page].frame_size)
        })?;
        Ok(manifest)
    }
}

fn valid_atlas_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    // Win32 reserves these names even with a PNG extension.
    let first = stem.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((first.starts_with("COM") || first.starts_with("LPT"))
            && matches!(first.as_bytes().get(3..), Some([b'1'..=b'9'])));
    !stem.is_empty()
        && !device
        && ext.eq_ignore_ascii_case("png")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Convert straight RGBA artwork to the premultiplied BGRA used by both renderers.
pub(crate) fn premultiply_bgra(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        let premul = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        *pixel = [premul(b), premul(g), premul(r), a];
    }
}

impl Page {
    fn decode(bytes: &[u8], spec: &PageSpec, remaining: u64) -> Result<Self, String> {
        let mut limits = Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(PAGE_LIMIT);
        let decoder = PngDecoder::with_limits(Cursor::new(bytes), limits)
            .map_err(|e| format!("{}: {e}", spec.atlas))?;
        let (width, height) = decoder.dimensions();
        let needed = u64::from(width) * u64::from(height) * 4;
        if needed > PAGE_LIMIT || decoder.total_bytes() > PAGE_LIMIT || needed > remaining {
            return Err(format!("{} 超出图集页或整包像素预算", spec.atlas));
        }
        let [w, h] = spec.frame_size;
        if w.checked_mul(spec.columns) != Some(width) || height == 0 || !height.is_multiple_of(h) {
            return Err(format!(
                "{} 的 {width}×{height} 尺寸与 frameSize/columns 不匹配",
                spec.atlas
            ));
        }
        let mut bgra = DynamicImage::from_decoder(decoder)
            .map_err(|e| format!("{}: {e}", spec.atlas))?
            .into_rgba8()
            .into_raw();
        premultiply_bgra(&mut bgra);
        Ok(Self {
            width,
            height,
            bgra,
        })
    }
}

impl Pack {
    pub fn load(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest = Manifest::parse(&read_limited(&path, MANIFEST_LIMIT)?)?;
        let dir = path.parent().ok_or("清单需要在包目录中")?;
        Self::decode(manifest, |file| {
            let png = dir
                .join(file)
                .canonicalize()
                .map_err(|e| format!("{file}: {e}"))?;
            if png.parent() != Some(dir) {
                return Err("PNG 链接指向包目录外部".into());
            }
            read_limited(&png, PNG_FILE_LIMIT)
        })
    }

    fn decode(
        manifest: Manifest,
        mut load: impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        let mut packed_pages = Vec::with_capacity(manifest.pages.len());
        let mut remaining = PACK_LIMIT;
        for (page_index, spec) in manifest.pages.iter().enumerate() {
            let page = Page::decode(&load(&spec.atlas)?, spec, remaining)?;
            let cells = spec.columns * (page.height / spec.frame_size[1]);
            let mut used = BTreeSet::new();
            for (name, c) in manifest.clips.iter().filter(|(_, c)| c.page == page_index) {
                if let Some(index) = c.frames.iter().find(|&&i| i >= cells) {
                    return Err(format!(
                        "clips.{name} 引用了格号 {index}，{} 只有 {cells} 格",
                        spec.atlas
                    ));
                }
                used.extend(c.frames.iter().copied());
            }
            remaining -= page.bgra.len() as u64;
            let [w, h] = spec.frame_size;
            let mut raw = Vec::with_capacity((w * h * 4) as usize);
            let mut packed = BTreeMap::new();
            for cell in used {
                let x = (cell % spec.columns) * w;
                let y = (cell / spec.columns) * h;
                raw.clear();
                for row in y..y + h {
                    let start = ((row * page.width + x) * 4) as usize;
                    raw.extend_from_slice(&page.bgra[start..start + (w * 4) as usize]);
                }
                packed.insert(cell, lz4_flex::block::compress(&raw).into_boxed_slice());
            }
            packed_pages.push(packed);
        }
        Ok(Self {
            id: manifest.id,
            name: manifest.name,
            cells: packed_pages,
            last_frame: RefCell::new(None),
            specs: manifest.pages,
            slots: manifest.slots,
            clips: manifest.clips,
            playback: manifest.playback,
            local_tool_preference: None,
        })
    }

    /// A tightly packed frame in drawing coordinates [0, 0, width, height].
    /// The key must originate from this generation's clip_frame().
    pub fn pixels(&self, frame: Frame) -> Rc<Page> {
        let [x, y, w, h] = frame.rect;
        let mut cached = self.last_frame.borrow_mut();
        if let Some((previous, image)) = cached.as_ref()
            && *previous == frame
        {
            return Rc::clone(image);
        }
        let cell = (y / h) * self.specs[frame.page].columns + x / w;
        let encoded = &self.cells[frame.page][&cell];
        let len = (w * h * 4) as usize;
        let mut image = cached
            .take()
            .and_then(|(_, image)| Rc::try_unwrap(image).ok())
            .unwrap_or_else(|| Page {
                width: w,
                height: h,
                bgra: Vec::new(),
            });
        image.width = w;
        image.height = h;
        image.bgra.resize(len, 0);
        // We compressed this exact fixed-size buffer above; the encoded data
        // and its shape cannot be modified outside Pack.
        lz4_flex::block::decompress_into(encoded, &mut image.bgra)
            .expect("internally encoded frame must fit the original cell");
        let image = Rc::new(image);
        *cached = Some((frame, Rc::clone(&image)));
        image
    }

    pub fn slot_clip(&self, slot: &str) -> Option<&str> {
        self.slots
            .get(slot)
            .or_else(|| match slot {
                TOOL_LOCAL | TOOL_NETWORK => self.slots.get("working"),
                TOOL_LOCAL_ATTENTION => self.slots.get("attention"),
                "lifecycle.retired" => self.slots.get(DELETED),
                _ => None,
            })
            .map(String::as_str)
    }

    pub fn presentation(&self, motion: &Motion) -> Option<(&str, f64)> {
        if motion.slot() == "stopped"
            && let Some(id) = self.slot_clip("stopped")
            && let Some(phase) = self.stopped_phase(id, motion.slot_seconds())
        {
            return Some((id, phase));
        }
        if is_local_tool(motion.slot())
            && let Some(clip) = self.local_visual(motion, motion.slot())
        {
            return Some((clip, motion.phase()));
        }
        if motion.slot() == TOOL_LOCAL_ATTENTION {
            let id = self.slot_clip("attention")?;
            let age = motion.slot_seconds() / self.clip_duration(id)?;
            let phase = if self.clip_loops(id) {
                age.fract()
            } else {
                age.min(1.0)
            };
            return Some((id, phase));
        }
        self.playback
            .select(motion, |name| self.clip_duration(name))
            .or_else(|| self.slot_clip(motion.slot()).map(|id| (id, motion.phase())))
    }

    pub fn local_tools(&self) -> &[LocalTool] {
        self.playback.local_tools()
    }

    /// Keep the outgoing local artwork selected through its settle and departure.
    /// Only a deliberate live preference change can restart a running performance.
    pub fn sync_local_preference(&self, motion: &mut Motion) {
        if motion.local_tool_preference() == self.local_tool_preference {
            return;
        }
        let old = self.playback.local_tool(motion).map(|tool| &tool.clip);
        motion.set_local_tool_preference(self.local_tool_preference);
        if old != self.playback.local_tool(motion).map(|tool| &tool.clip) {
            motion.restart_local_performance();
        }
    }

    fn local_visual(&self, motion: &Motion, slot: &str) -> Option<&str> {
        if let Some(tool) = self.playback.local_tool(motion) {
            return match slot {
                TOOL_LOCAL => Some(&tool.clip),
                TOOL_LOCAL_ATTENTION => tool.attention.as_deref(),
                _ => None,
            };
        }
        if slot == TOOL_LOCAL_ATTENTION {
            self.slots.get(slot).map(String::as_str)
        } else {
            self.slot_clip(slot)
        }
    }

    pub fn needs_tool_fade(&self, motion: &Motion) -> bool {
        let Some(tool) = self.playback.local_tool(motion) else {
            return false;
        };
        motion.switched_local()
            || (motion.slot() == "waiting"
                && motion.previous_slot() == TOOL_LOCAL
                && tool.settle.is_none())
            || (motion.slot() == TOOL_LOCAL
                && motion.previous_slot() == TOOL_LOCAL_ATTENTION
                && tool.attention.is_none())
    }

    pub fn forge_transition(&self, motion: &Motion) -> Option<(Frame, f64)> {
        let (previous, phase, progress) = motion.forge_transition()?;
        self.local_visual(motion, TOOL_LOCAL_ATTENTION)?;
        Some((
            self.clip_frame(self.local_visual(motion, previous)?, phase)?,
            progress,
        ))
    }

    pub fn timing(&self, motion: &Motion) -> (f64, bool) {
        let slot = if motion.slot() == TOOL_LOCAL_ATTENTION
            && !self.slots.contains_key(TOOL_LOCAL_ATTENTION)
        {
            TOOL_LOCAL
        } else {
            motion.slot()
        };
        let id = self
            .playback
            .timing_clip(motion)
            .or_else(|| self.slot_clip(slot));
        id.map_or((0.0, false), |id| {
            (self.clip_duration(id).unwrap_or(0.0), self.clip_loops(id))
        })
    }

    pub fn cycle_distance(&self, motion: &Motion) -> Option<(f64, [u32; 2])> {
        let (clip, length) = self.playback.cycle_distance(motion)?;
        Some((length, self.specs[self.clips[clip].page].frame_size))
    }

    pub fn rolling(&self, motion: &Motion) -> bool {
        self.playback.rolling(motion)
    }

    pub fn rolling_turn(&self, clip: &str) -> bool {
        self.playback.rolling_turn(clip)
    }

    pub fn roll_distance(&self, clip: &str) -> Option<(f64, [u32; 2])> {
        let length = self.playback.roll_distance(clip)?;
        Some((length, self.specs[self.clips[clip].page].frame_size))
    }

    pub fn rolling_pose(&self, clip: &str, motion: &Motion) -> Option<(&str, f64)> {
        self.playback.rolling_pose(clip, motion)
    }

    pub fn ground_frame(&self, motion: &Motion, clip: &str, phase: f64) -> Option<GroundFrame> {
        let (walk, turn, entry, stride) = self.playback.stride(motion)?;
        let turning = turn == Some(clip);
        let points = if turning {
            stride.turn_contacts.as_ref()?
        } else if walk == clip {
            &stride.contacts
        } else {
            return None;
        };
        let i = ((phase.clamp(0.0, 1.0) * points.len() as f64) as usize).min(points.len() - 1);
        let size = self.specs[self.clips[clip].page].frame_size;
        Some(GroundFrame {
            contact: points[i],
            midstance_x: if turning {
                points[i][0]
            } else {
                // Each boot supports half the cycle. Centre the ground plane
                // between their mid-stance contacts in the artist's coordinates.
                let half = points.len() / 2;
                (points[half / 2][0] + points[half + half / 2][0]) * 0.5
            },
            size,
            walk_size: self.specs[self.clips[walk].page].frame_size,
            length: stride.length,
            stance: u8::from(if turning {
                entry.rem_euclid(1.0) >= 0.5
            } else {
                i >= points.len() / 2
            }),
            turning,
        })
    }

    pub fn clip_names(&self) -> impl Iterator<Item = &str> {
        self.clips.keys().map(String::as_str)
    }
    /// Play the sit-down once, then wrap only the authored breathing exposures.
    pub fn stopped_phase(&self, id: &str, age: f64) -> Option<f64> {
        let clip = self.clips.get(id)?;
        let timer = clip.countdown.as_ref()?;
        let n = clip.frames.len();
        let tick = (age.max(0.0) * clip.fps).floor() as usize;
        let i = if tick < timer.loop_from {
            tick
        } else {
            timer.loop_from + (tick - timer.loop_from) % (n - timer.loop_from)
        };
        Some((i as f64 + 0.5) / n as f64)
    }

    pub fn stopped_still_phase(&self, id: &str) -> Option<f64> {
        let clip = self.clips.get(id)?;
        Some((clip.countdown.as_ref()?.loop_from as f64 + 0.5) / clip.frames.len() as f64)
    }

    pub fn countdown_lens(&self, id: &str, phase: f64) -> Option<[u32; 4]> {
        let clip = self.clips.get(id)?;
        let timer = clip.countdown.as_ref()?;
        let [x, y, w, h] = timer.lens;
        let [dx, dy] = timer
            .offsets
            .as_ref()
            .map_or([0, 0], |p| p[clip.exposure(phase)]);
        Some([x.checked_add_signed(dx)?, y.checked_add_signed(dy)?, w, h])
    }

    pub fn countdown_departure(&self) -> Option<&str> {
        self.clips
            .get(self.slot_clip("stopped")?)?
            .countdown
            .as_ref()?;
        self.playback
            .departure("stopped")
            .or_else(|| self.slot_clip("lifecycle.retired"))
    }

    /// The gallery gives the outgoing clip its authored duration, then leaves
    /// the window hidden until the next sit-down starts.
    pub fn stopped_preview<'a>(&'a self, id: &'a str, age: f64) -> Option<(&'a str, f64)> {
        if age < crate::motion::STOPPED_TIMEOUT {
            return Some((id, self.stopped_phase(id, age)?));
        }
        let departure = self.countdown_departure()?;
        let phase = (age - crate::motion::STOPPED_TIMEOUT) / self.clip_duration(departure)?;
        (phase < 1.0).then_some((departure, phase))
    }

    /// Only the seated source lends its facing to a shared exit clip. A
    /// standalone gallery selection has no source and can only use an
    /// explicitly authored seated exit.
    pub fn front_facing_departure(&self, id: &str, from: Option<&str>) -> bool {
        match from {
            Some("stopped") => self.countdown_departure() == Some(id),
            None => {
                self.playback.departure("stopped") == Some(id)
                    && self.countdown_departure() == Some(id)
            }
            _ => false,
        }
    }
    pub fn clip_label<'a>(&'a self, id: &'a str) -> &'a str {
        self.clips
            .get(id)
            .and_then(|c| c.label.as_deref())
            .unwrap_or(id)
    }
    pub fn clip_group(&self, id: &str) -> &str {
        self.clips
            .get(id)
            .and_then(|c| c.group.as_deref())
            .unwrap_or("动作")
    }
    pub fn clip_duration(&self, id: &str) -> Option<f64> {
        self.clips.get(id).map(|c| c.frames.len() as f64 / c.fps)
    }
    pub fn clip_loops(&self, id: &str) -> bool {
        self.clips.get(id).is_some_and(|c| c.looping)
    }

    pub fn clip_frame(&self, id: &str, phase: f64) -> Option<Frame> {
        let c = self.clips.get(id)?;
        let i = c.exposure(phase);
        let cell = c.frames[i];
        let spec = &self.specs[c.page];
        let [w, h] = spec.frame_size;
        Some(Frame {
            page: c.page,
            rect: [(cell % spec.columns) * w, (cell / spec.columns) * h, w, h],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;
    use serde_json::{Value, json};

    fn sample() -> Value {
        json!({
            "schemaVersion":1, "id":"custom","name":"云","atlas":"atlas.png",
            "frameSize":[2,1],"columns":2,
            "slots":{"working":"s","waiting":"s","attention":"s","stopped":"s","offline":"s"},
            "clips":{"s":{"frames":[0,3],"fps":8,"loop":true}}
        })
    }

    fn tiny_png() -> Vec<u8> {
        let mut blob = Vec::new();
        image::codecs::png::PngEncoder::new(&mut blob)
            .write_image(&[0x7f; 32], 4, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        blob
    }

    #[test]
    fn stopped_countdown_uses_authored_exposures_and_loops_only_after_sitting() {
        let doc = json!({
            "schemaVersion":2,"id":"test","name":"test",
            "pages":[{"atlas":"atlas.png","frameSize":[2,1],"columns":2}],
            "slots":sample()["slots"],
            "clips":{
                "s":{"page":0,"frames":[0,0,1,2],"fps":4,"loop":false,
                     "countdown":{"lens":[0,0,1,1],"loopFrom":2,"offsets":[[0,0],[1,0],[0,0],[1,0]]}},
                "bloom":{"page":0,"frames":[3],"fps":8,"loop":false}},
            "playback":{"departures":{"stopped":"bloom"}}
        });
        let pack = decode(&doc, &tiny_png()).unwrap();
        assert_eq!(pack.countdown_departure(), Some("bloom"));
        assert_eq!(pack.countdown_lens("bloom", 0.0), None);
        let phase = |t| pack.stopped_phase("s", t).unwrap();
        assert_ne!(phase(0.0), phase(0.25));
        assert_eq!(
            pack.clip_frame("s", phase(0.0)),
            pack.clip_frame("s", phase(0.25))
        );
        assert_eq!(pack.countdown_lens("s", phase(0.25)), Some([1, 0, 1, 1]));
        assert_eq!(Some(phase(0.5)), pack.stopped_still_phase("s"));
        assert_eq!(phase(0.5), phase(12.5));
        assert_eq!(phase(0.75), phase(12.75));
        let legacy = decode(&sample(), &tiny_png()).unwrap();
        assert_eq!(legacy.stopped_phase("s", 1.0), None);
        assert_eq!(legacy.countdown_lens("s", 1.0), None);
        for (field, invalid) in [
            ("lens", json!([0, 0, 0, 1])),
            ("lens", json!([0, 0, 3, 1])),
            ("lens", json!([2, 0, 1, 1])),
            ("loopFrom", json!(4)),
            ("offsets", json!([[0, 0]])),
            ("offsets", json!([[0, 0], [-1, 0], [0, 0], [1, 0]])),
            ("offsets", json!(null)),
        ] {
            let mut bad = doc.clone();
            bad["clips"]["s"]["countdown"][field] = invalid;
            assert!(
                Manifest::parse(&serde_json::to_vec(&bad).unwrap()).is_err(),
                "{field}"
            );
        }
        let mut wrong_slot = doc.clone();
        wrong_slot["slots"]["stopped"] = json!("bloom");
        assert!(Manifest::parse(&serde_json::to_vec(&wrong_slot).unwrap()).is_err());
    }

    #[test]
    fn stride_metadata_matches_its_walk_and_turn_exposures_in_source_pixels() {
        let mut doc = json!({
            "schemaVersion":2,"name":"test","id":"test",
            "pages":[{"atlas":"atlas.png","frameSize":[2,1],"columns":2}],
            "clips":{
                "s":{"page":0,"frames":[0,3],"fps":8,"loop":true},
                "pivot":{"page":0,"frames":[0],"fps":8,"loop":false}
            },
            "slots":sample()["slots"],
            "playback":{"gaits":[{"clip":"s","turn":"pivot","entry":0.25}]}
        });
        let valid = json!({"length":3.0,"contacts":[[1.25,0],[0.25,0]],"turnContacts":[[1,0]]});
        let parse = |doc: &Value| Manifest::parse(doc.to_string().as_bytes());
        assert!(parse(&doc).is_ok()); // Older v2 packs still use timed gaits.
        let gait = &mut doc["playback"]["gaits"][0];
        gait["rollDistance"] = json!(3);
        assert!(parse(&doc).is_ok());
        for invalid in [json!(0), json!(5), Value::Null] {
            let mut invalid_doc = doc.clone();
            invalid_doc["playback"]["gaits"][0]["rollDistance"] = invalid;
            assert!(parse(&invalid_doc).is_err());
        }
        doc["playback"]["gaits"][0]["stride"] = valid.clone();
        assert!(parse(&doc).is_err()); // Wheel rotation and planted feet use different contacts.
        doc["playback"]["gaits"][0]
            .as_object_mut()
            .unwrap()
            .remove("rollDistance");
        assert!(parse(&doc).is_ok());
        for (key, invalid) in [
            ("length", json!(0)),
            ("length", json!(5)),
            ("contacts", json!([[0, 0]])),
            ("contacts", json!([[0, 0], [2, 0]])),
            ("contacts", json!([[0], [1, 0]])),
            ("turnContacts", json!([[0, 1]])),
            ("turnContacts", json!([])),
            ("turnContacts", Value::Null),
        ] {
            let mut invalid_doc = doc.clone();
            invalid_doc["playback"]["gaits"][0]["stride"][key] = invalid;
            assert!(parse(&invalid_doc).is_err(), "{key}");
        }
        doc["playback"]["gaits"][0]["turn"] = json!("missing");
        assert!(parse(&doc).is_err());
        doc["playback"]["gaits"][0]
            .as_object_mut()
            .unwrap()
            .remove("turn");
        assert!(parse(&doc).is_err()); // No orphan turn contacts.
        doc["playback"]["gaits"][0]["stride"]
            .as_object_mut()
            .unwrap()
            .remove("turnContacts");
        assert!(parse(&doc).is_ok());
        doc["clips"]["s"]["frames"] = json!([0, 1, 2]);
        doc["playback"]["gaits"][0]["stride"]["contacts"] = json!([[0, 0], [1, 0], [0, 0]]);
        assert!(parse(&doc).is_err());
    }

    fn decode(value: &Value, png: &[u8]) -> Result<Pack, String> {
        Pack::decode(Manifest::parse(value.to_string().as_bytes())?, |_| {
            Ok(png.to_vec())
        })
    }

    fn local_tool_pack() -> Value {
        let mut doc = json!({
            "schemaVersion":2, "name":"tools", "id":"tools",
            "pages":[{"atlas":"atlas.png","frameSize":[2,1],"columns":2}],
            "slots":sample()["slots"],
            "clips":{},
            "playback":{
                "localTools":[{"clip":"forge","attention":"raised","settle":"cool","departure":"forge_exit"},{"clip":"pump"}],
                "settles":{"tool.local":"cool"},
                "departures":{"tool.local":"forge_exit"}
            }
        });
        for (id, fps, loops) in [
            ("s", 4, true),
            ("forge", 2, true),
            ("pump", 1, true),
            ("raised", 2, true),
            ("cool", 8, false),
            ("forge_exit", 4, false),
            ("generic_exit", 8, false),
        ] {
            doc["clips"][id] = json!({"page":0, "frames":[0,1], "fps":fps, "loop":loops});
        }
        doc["slots"]["tool.local"] = json!("forge");
        doc["slots"]["tool.local.attention"] = json!("raised");
        doc["slots"]["lifecycle.deleted"] = json!("generic_exit");
        doc
    }

    #[test]
    fn local_tools_shuffle_per_bout_and_keep_the_selected_clock_through_snapshots_and_approval() {
        use crate::motion::{Observation, ToolKind};
        let pack = decode(&local_tool_pack(), &tiny_png()).unwrap();
        let run = Observation::Running(ToolKind::Local);
        let mut m = Motion::for_session("own clock");
        let mut previous = None;
        for _ in 0..5 {
            m.observe(run);
            let id = pack.presentation(&m).unwrap().0;
            assert_ne!(previous, Some(id));
            let (period, _) = pack.timing(&m);
            assert_eq!(period, if id == "forge" { 1.0 } else { 2.0 });
            m.advance(period / 4.0, |s| pack.timing(s));
            m.observe(run);
            m.observe(Observation::Completed(Some(ToolKind::Local)));
            m.observe(run); // A new call arrived while the last stroke was settling.
            assert_eq!(pack.presentation(&m), Some((id, 0.25)));
            m.observe(Observation::Offline);
            m.advance(0.3, |s| pack.timing(s));
            m.observe(run);
            assert_eq!(pack.presentation(&m), Some((id, 0.25)));
            m.observe(Observation::AttentionWithLocalTool);
            assert_eq!(
                pack.presentation(&m).unwrap().0,
                if id == "forge" { "raised" } else { "s" }
            );
            assert_eq!(pack.timing(&m).0, period);
            m.advance(period / 4.0, |s| pack.timing(s));
            m.observe(run);
            assert_eq!(pack.presentation(&m), Some((id, 0.5)));
            m.observe(Observation::Waiting);
            m.advance(period / 2.0, |s| pack.timing(s));
            assert_eq!(m.slot(), "waiting");
            assert_eq!(
                pack.presentation(&m).unwrap().0,
                if id == "forge" { "cool" } else { "s" }
            );
            assert_eq!(pack.needs_tool_fade(&m), id == "pump");
            previous = Some(id);
        }
    }

    #[test]
    fn walklight_shuffles_in_the_shovel_and_finishes_the_scoop_after_input() {
        use crate::motion::{Observation, ToolKind};
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
        let pack = Pack::load(&path).unwrap();
        let mut motion = Motion::new();
        let run = Observation::Running(ToolKind::Local);
        let mut played = BTreeSet::new();
        for _ in pack.local_tools() {
            motion.observe(run);
            let (id, phase) = pack.presentation(&motion).unwrap();
            assert!(played.insert(id));
            assert_eq!(phase, 0.0);
            let (period, loops) = pack.timing(&motion);
            assert!(loops);
            if id == "ore_shovel_tool" {
                assert_eq!(pack.clip_label(id), "一铲鱼火");
                assert_eq!(pack.clip_group(id), "工具");
                assert_eq!(pack.clips[id].fps, 60.0);
                assert_eq!(period, 4.0);
                motion.advance(1.0, |m| pack.timing(m));
                motion.observe(Observation::AttentionWithLocalTool);
                assert_eq!(pack.presentation(&motion).unwrap().0, "attention");
                motion.advance(0.5, |m| pack.timing(m));
                motion.observe(run);
                assert_eq!(pack.presentation(&motion), Some((id, 0.375)));
            }
            motion.observe(Observation::Waiting);
            motion.advance(period * (1.0 - motion.phase()) - 0.01, |m| pack.timing(m));
            assert_eq!(pack.presentation(&motion).unwrap().0, id);
            motion.advance(0.01, |m| pack.timing(m));
            assert_eq!(motion.slot(), "waiting");
            if id == "ore_shovel_tool" {
                assert!(pack.needs_tool_fade(&motion));
                assert_ne!(pack.presentation(&motion).unwrap().0, "settle_local");
            }
        }
        assert_eq!(
            played,
            BTreeSet::from(["local_tool", "bellows_tool", "ore_shovel_tool"])
        );
    }

    #[test]
    fn live_tool_choice_switches_current_work_and_preserves_the_outgoing_pose() {
        use crate::motion::{Action, Observation, ToolKind};
        let mut pack = decode(&local_tool_pack(), &tiny_png()).unwrap();
        let run = Observation::Running(ToolKind::Local);
        for (target, exit) in [(1, "generic_exit"), (0, "forge_exit")] {
            let mut m = Motion::for_session("live switch");
            pack.local_tool_preference = Some(1 - target);
            pack.sync_local_preference(&mut m);
            m.observe(run);
            m.advance(0.4, |s| pack.timing(s));
            pack.local_tool_preference = Some(target);
            pack.sync_local_preference(&mut m);
            assert_eq!(
                pack.presentation(&m),
                Some((if target == 0 { "forge" } else { "pump" }, 0.0))
            );
            assert!(m.switched_local());
            m.advance(0.25, |s| pack.timing(s));
            let phase = m.phase();
            pack.sync_local_preference(&mut m);
            assert_eq!(m.phase(), phase);
            m.apply(&Action::Delete);
            pack.local_tool_preference = Some(1 - target);
            pack.sync_local_preference(&mut m);
            assert_eq!(pack.presentation(&m).unwrap().0, exit);
        }
    }

    #[test]
    fn approval_does_not_carry_a_finished_call_into_the_next_local_performance() {
        use crate::motion::{Action, ToolKind};
        let pack = decode(&local_tool_pack(), &tiny_png()).unwrap();
        let mut motion = Motion::new();
        let start = |id: &str| Action::ToolStart {
            call: id.into(),
            kind: ToolKind::Local,
        };
        motion.apply(&start("a"));
        let first = pack.presentation(&motion).unwrap().0;
        motion.advance(0.4, |m| pack.timing(m));
        motion.apply(&Action::RequestInput);
        motion.apply(&Action::ToolEnd { call: "a".into() });
        assert_eq!(motion.slot(), "attention");
        motion.apply(&start("b"));
        assert_eq!(motion.slot(), TOOL_LOCAL_ATTENTION);
        motion.apply(&Action::Resume);
        let (second, phase) = pack.presentation(&motion).unwrap();
        assert_ne!(first, second);
        assert_eq!(phase, 0.0);
    }

    #[test]
    fn a_manual_change_during_interruption_starts_the_replacement_at_its_own_first_frame() {
        use crate::motion::{Observation, ToolKind};
        let run = Observation::Running(ToolKind::Local);
        for interruption in [Observation::Attention, Observation::Offline] {
            let mut pack = decode(&local_tool_pack(), &tiny_png()).unwrap();
            let mut motion = Motion::new();
            pack.local_tool_preference = Some(0);
            pack.sync_local_preference(&mut motion);
            motion.observe(run);
            motion.advance(0.4, |m| pack.timing(m));
            motion.observe(interruption);
            motion.advance(0.2, |m| pack.timing(m));
            let age = motion.slot_seconds();
            pack.local_tool_preference = Some(1);
            pack.sync_local_preference(&mut motion);
            assert_eq!(motion.slot_seconds(), age);
            motion.observe(run);
            assert_eq!(pack.presentation(&motion), Some(("pump", 0.0)));
        }
    }

    #[test]
    fn local_tool_metadata_rejects_duplicate_or_missing_clips() {
        let original = local_tool_pack();
        for bad in [
            json!([{"clip":"forge"},{"clip":"forge"}]),
            json!([{"clip":"missing"}]),
            json!([{"clip":"forge","attention":null}]),
            json!([{"clip":"forge","settle":"typo"}]),
            json!([{"clip":"pump","departure":"typo"}]),
        ] {
            let mut doc = original.clone();
            doc["playback"]["localTools"] = bad;
            assert!(Manifest::parse(doc.to_string().as_bytes()).is_err());
        }
    }

    #[test]
    fn stopped_timeout_uses_the_seated_departure_then_the_generic_fallback() {
        let png = tiny_png();
        let after_timeout = |pack: &Pack| {
            let mut motion = Motion::new();
            motion.apply(&crate::motion::Action::Stop);
            motion.advance(60.25, |m| pack.timing(m));
            assert_eq!(motion.slot(), "lifecycle.retired");
            motion
        };
        let mut legacy = sample();
        let pack = decode(&legacy, &png).unwrap();
        let motion = after_timeout(&pack);
        assert!(!motion.visible());
        assert_eq!(pack.presentation(&motion), None);

        legacy["slots"][DELETED] = json!("fade");
        legacy["clips"]["fade"] = json!({"frames":[2,3],"fps":2,"loop":false});
        let pack = decode(&legacy, &png).unwrap();
        assert_eq!(
            pack.presentation(&after_timeout(&pack)),
            Some(("fade", 0.25))
        );

        let modern = json!({
            "schemaVersion":2,"name":"云","id":"custom",
            "pages":[{"atlas":"atlas.png","frameSize":[2,1],"columns":2}],
            "slots":legacy["slots"],
            "clips":{
                "s":{"page":0,"frames":[0,3],"fps":8,"loop":true},
                "fade":{"page":0,"frames":[2,3],"fps":2,"loop":false},
                "seated":{"page":0,"frames":[3,2],"fps":4,"loop":false}
            },
            "playback":{"departures":{"stopped":"seated"}}
        });
        let pack = decode(&modern, &png).unwrap();
        let mut motion = after_timeout(&pack);
        assert_eq!(pack.presentation(&motion), Some(("seated", 0.5)));
        motion.advance(0.25, |m| pack.timing(m));
        assert!(!motion.visible());
    }

    #[test]
    fn stopped_preview_matches_live_generic_exit_then_hides_until_replay() {
        let mut doc = json!({
            "schemaVersion":2, "name":"test", "id":"test",
            "pages":[{"atlas":"atlas.png","frameSize":[2,1],"columns":2}],
            "slots":sample()["slots"],
            "clips":{
                "s":{"page":0,"frames":[0,1],"fps":4,"loop":false,
                     "countdown":{"lens":[0,0,1,1],"loopFrom":1}},
                "fade":{"page":0,"frames":[2,3],"fps":2,"loop":false}
            }
        });
        let timeout = crate::motion::STOPPED_TIMEOUT;
        let pack = decode(&doc, &tiny_png()).unwrap();
        assert!(pack.stopped_preview("s", timeout - 0.01).is_some());
        for age in [timeout, timeout + 0.34] {
            assert_eq!(pack.stopped_preview("s", age), None);
        }

        doc["slots"][DELETED] = json!("fade");
        let pack = decode(&doc, &tiny_png()).unwrap();
        let mut live = Motion::new();
        live.apply(&crate::motion::Action::Stop);
        live.advance(timeout + 0.25, |m| pack.timing(m));
        let preview = pack.stopped_preview("s", timeout + 0.25);
        assert_eq!(preview, Some(("fade", 0.25)));
        assert_eq!(preview, pack.presentation(&live));
        assert_eq!(pack.stopped_preview("s", timeout + 1.0), None);
        assert!(pack.front_facing_departure("fade", Some("stopped")));
        assert!(!pack.front_facing_departure("fade", Some("working")));
        assert!(!pack.front_facing_departure("fade", None));
    }

    #[test]
    fn independent_names_row_major_tool_fallback_and_end_hold() {
        let pack = decode(&sample(), &tiny_png()).unwrap();
        let fallback = pack.slot_clip(TOOL_NETWORK).unwrap();
        assert_eq!(pack.clip_duration(fallback), Some(0.25));
        assert!(pack.clip_loops(fallback));
        assert_eq!(pack.slot_clip("working"), Some("s"));
        assert_eq!(pack.slot_clip(TOOL_LOCAL), Some("s"));
        assert_eq!(pack.clip_frame("s", 0.0).unwrap().rect, [0, 0, 2, 1]);
        assert_eq!(pack.clip_frame("s", 0.5).unwrap().rect, [2, 1, 2, 1]);
        assert_eq!(pack.clip_frame("s", 1.0).unwrap().rect, [2, 1, 2, 1]);
        assert_eq!(pack.slot_clip(DELETED), None);
        let last = pack.clip_frame("s", 1.0).unwrap();
        assert_eq!(pack.pixels(last).bgra, [63, 63, 63, 127].repeat(2));
        assert!(Rc::ptr_eq(&pack.pixels(last), &pack.pixels(last)));
    }

    #[test]
    fn two_pages_keep_local_indices_and_labels_independent() {
        let mut v = sample();
        v["schemaVersion"] = json!(2);
        for field in ["atlas", "frameSize", "columns"] {
            v.as_object_mut().unwrap().remove(field);
        }
        v["pages"] = json!([
            {"atlas":"a.png","frameSize":[2,1],"columns":2},
            {"atlas":"b.png","frameSize":[1,2],"columns":4}
        ]);
        v["clips"]["s"]["page"] = json!(0);
        v["clips"]["watch"] =
            json!({"page":1,"label":"停步观察","frames":[2,0],"fps":4,"loop":true});
        v["slots"]["waiting"] = json!("watch");
        let pack = decode(&v, &tiny_png()).unwrap();
        assert_eq!(
            pack.clip_frame("s", 0.5).unwrap(),
            Frame {
                page: 0,
                rect: [2, 1, 2, 1]
            }
        );
        assert_eq!(
            pack.clip_frame("watch", 0.0).unwrap(),
            Frame {
                page: 1,
                rect: [2, 0, 1, 2]
            }
        );
        assert_eq!(pack.clip_label("watch"), "停步观察");
        assert_eq!(pack.clip_label("s"), "s");
        v["clips"]["watch"]["page"] = json!(2);
        assert!(decode(&v, &tiny_png()).is_err());
        v["clips"]["watch"]["page"] = json!(1);
        v["pages"][1]["atlas"] = json!("A.png");
        assert!(decode(&v, &tiny_png()).is_err());
    }

    #[test]
    fn invalid_references_images_and_slots_fail_before_install() {
        let png = tiny_png();
        let mut value = sample();
        value["clips"]["s"]["frames"] = json!([4]);
        assert!(decode(&value, &png).unwrap_err().contains("格号"));
        let mut value = sample();
        value["slots"]["lifecycle.deleted"] = json!("s");
        assert!(decode(&value, &png).unwrap_err().contains("单次"));
        value["clips"]["s"]["loop"] = json!(false);
        let pack = decode(&value, &png).unwrap();
        assert!(!pack.clip_loops(pack.slot_clip(DELETED).unwrap()));
        value["slots"]["attention"] = json!("missing");
        assert!(decode(&value, &png).unwrap_err().contains("未知片段"));
        let mut value = sample();
        value["frameSize"] = json!([1, 1]);
        assert!(decode(&value, &png).unwrap_err().contains("不匹配"));
        let mut value = sample();
        value["slots"].as_object_mut().unwrap().remove("attention");
        assert!(decode(&value, &png).unwrap_err().contains("缺少"));
        assert!(decode(&sample(), b"broken").is_err());
    }

    #[test]
    fn accepts_only_local_png_names_and_v1_fields() {
        for name in [
            "../x.png",
            "C:/x.png",
            "sub\\x.png",
            "CON.png",
            "com9.png",
            ".png",
            "a.png:stream",
        ] {
            assert!(!valid_atlas_name(name), "{name}");
        }
        let mut value = sample();
        value["script"] = json!("no");
        assert!(Manifest::parse(value.to_string().as_bytes()).is_err());
    }

    #[test]
    #[ignore = "decodes and compares every frame in the full artwork distribution"]
    fn all_shipped_cells_round_trip_pixel_for_pixel() {
        use std::time::Instant;
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
        let start = Instant::now();
        let pack = Pack::load(&path).unwrap();
        let load_time = start.elapsed();
        let mut raw_bytes = 0;
        let mut encoded_bytes = 0;
        let mut durations = Vec::new();
        for (i, spec) in pack.specs.iter().enumerate() {
            let file = path.with_file_name(&spec.atlas);
            let source = Page::decode(&std::fs::read(file).unwrap(), spec, PACK_LIMIT).unwrap();
            raw_bytes += source.bgra.len();
            let [width, height] = spec.frame_size;
            for (cell, compressed) in &pack.cells[i] {
                encoded_bytes += compressed.len();
                let x = (cell % spec.columns) * width;
                let y = (cell / spec.columns) * height;
                let frame = Frame {
                    page: i,
                    rect: [x, y, width, height],
                };
                let start = Instant::now();
                let image = pack.pixels(frame);
                durations.push(start.elapsed());
                for (j, row) in image.bgra.chunks_exact(width as usize * 4).enumerate() {
                    let start = 4 * (x as usize + (y as usize + j) * source.width as usize);
                    assert_eq!(
                        row,
                        &source.bgra[start..start + row.len()],
                        "page {i}, cell {cell}"
                    );
                }
            }
        }
        durations.sort();
        println!(
            "{} clips, {} distinct cells; PNG pages {:.1} MiB, packed {:.1} MiB, load {:.2?}, cell decode P95 {:?}",
            pack.clips.len(),
            durations.len(),
            raw_bytes as f64 / 1048576.0,
            encoded_bytes as f64 / 1048576.0,
            load_time,
            durations[durations.len() * 95 / 100]
        );
    }
}
