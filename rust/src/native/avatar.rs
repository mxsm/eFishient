use super::stride::{GroundedWalk, Projection};
use super::*;
use crate::pack::Frame;
pub(super) struct Platform {
    pub instance: HINSTANCE,
    graphics: windows::core::Result<gpu::Graphics>,
    titles: TitlePainter,
    _apartment: Apartment,
}
impl Platform {
    pub(super) fn init() -> Result<Self, String> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            win(CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok())?;
        }
        let _apartment = Apartment;
        let instance: HINSTANCE = win(unsafe { GetModuleHandleW(None) })?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: CLASS,
            style: CS_DBLCLKS,
            hCursor: win(unsafe { LoadCursorW(None, IDC_ARROW) })?,
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            let error = unsafe { GetLastError() };
            if error != ERROR_CLASS_ALREADY_EXISTS {
                return Err(windows::core::Error::from_hresult(error.to_hresult()).to_string());
            }
        }

        Ok(Self {
            instance,
            graphics: gpu::Graphics::new(),
            titles: win(TitlePainter::new())?,
            _apartment,
        })
    }
}
pub(super) struct Avatar {
    tooltip: Option<Tooltip>,
    gpu: Option<Gpu>,
    dib: Dib,
    label: Label,
    // Controls and composition targets must be released before their HWND.
    window: Window,
    pub shown: bool,
    drawing: Option<(usize, Frame, bool, u8, u8, Option<Frame>)>,
    ground: GroundedWalk,
    ground_area: Option<(usize, [i32; 4])>,
    last_projection: Option<Projection>,
    last_riding: bool,
    last_countdown: Option<([u32; 4], u64)>,
    last_body: Option<(usize, Frame, bool)>,
    last_location: Option<(i32, i32)>,
    captured_pose: Option<Page>,
    captured_seconds: Option<u64>,
    transition: Option<Transition>,
}

#[derive(Clone, Copy, PartialEq)]
enum Transition {
    Departure,
    Plant,
    ToolChange,
    RideChange,
    Seat,
    Rise,
}
pub(super) struct Presented<'a> {
    pub at: POINT,
    pub visual: Option<(&'a str, f64)>,
    pub stopped_remaining: Option<u64>,
}
pub(super) struct Scene<'a> {
    pub packs: &'a [Pack],
    pub selected: usize,
    pub preview: Option<&'a Preview>,
    pub bounds: RECT,
    pub reduce: bool,
    pub drag: Option<(i32, i32)>,
}
impl Avatar {
    pub(super) fn new(
        platform: &Platform,
        title: &str,
        bounds: RECT,
        trace: &mut Option<File>,
    ) -> Result<Self, String> {
        let window = Window(win(unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                CLASS,
                &HSTRING::from(title),
                WS_POPUP,
                bounds.left,
                bounds.top,
                WIDTH,
                HEIGHT,
                None,
                None,
                Some(platform.instance),
                None,
            )
        })?);
        let hwnd = window.0;
        let label = win(platform.titles.render(title))?;
        let tooltip = match Tooltip::for_label(hwnd, platform.instance, title, &label) {
            Ok(tooltip) => tooltip,
            Err(error) => {
                if let Some(file) = trace {
                    writeln!(
                        file,
                        "{}",
                        json!({"event":"tooltip_unavailable","reason":error.to_string()})
                    )
                    .map_err(|e| e.to_string())?;
                }
                None
            }
        };
        let gpu = match platform
            .graphics
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|g| Gpu::new(hwnd, &label, g))
        {
            Ok(g) => Some(g),
            Err(e) => {
                if let Some(f) = trace {
                    writeln!(
                        f,
                        "{}",
                        json!({"event":"gpu_fallback","reason":e.to_string()})
                    )
                    .map_err(|e| e.to_string())?;
                }
                win(layer_style(hwnd))?;
                None
            }
        };
        let dib = win(Dib::new(HEIGHT))?;

        Ok(Self {
            window,
            tooltip,
            label,
            gpu,
            dib,
            ground: GroundedWalk::default(),
            ground_area: None,
            last_projection: None,
            last_riding: false,
            last_countdown: None,
            shown: false,
            drawing: None,
            last_body: None,
            last_location: None,
            captured_pose: None,
            captured_seconds: None,
            transition: None,
        })
    }
    pub(super) fn hwnd(&self) -> HWND {
        self.window.0
    }
    pub(super) fn hover(&mut self, point: Option<POINT>) {
        if let Some(tip) = &mut self.tooltip {
            tip.hover(point);
        }
    }
    pub(super) fn renderer(&self) -> &'static str {
        if self.gpu.is_some() {
            "d3d11-directcomposition"
        } else {
            "layered-cpu"
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.ground.reset();
        self.ground_area = None;
        self.last_projection = None;
        self.last_riding = false;
        self.last_countdown = None;
        self.drawing = None;
        self.last_body = None;
        self.captured_pose = None;
        self.captured_seconds = None;
        self.transition = None;
    }
    pub(super) fn rename(&mut self, platform: &Platform, title: &str) -> Result<(), String> {
        let hwnd = self.hwnd();
        let label = win(platform.titles.render(title))?;
        if let Some(gpu) = &self.gpu
            && gpu.set_label(&label).is_err()
        {
            drop(self.gpu.take());
            win(layer_style(hwnd))?;
        }
        win(unsafe { SetWindowTextW(hwnd, &HSTRING::from(title)) })?;
        self.tooltip.take();
        self.tooltip = Tooltip::for_label(hwnd, platform.instance, title, &label)
            .ok()
            .flatten();
        self.label = label;
        self.drawing = None;
        Ok(())
    }
    pub(super) fn render<'a>(
        &mut self,
        motion: &mut Motion,
        scene: Scene<'a>,
        trace: &mut Option<File>,
    ) -> Result<Presented<'a>, String> {
        let Scene {
            packs,
            selected,
            preview,
            bounds,
            reduce,
            drag,
        } = scene;
        let hwnd = self.hwnd();
        let spanx = (bounds.right - bounds.left - WIDTH).max(1);
        let spany = (bounds.bottom - bounds.top - HEIGHT).max(1);
        if let Some((dx, dy)) = drag {
            let mut cursor = POINT::default();
            if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                motion.set_position(
                    (cursor.x - dx - bounds.left) as f64 / spanx as f64,
                    (cursor.y - dy - bounds.top) as f64 / spany as f64,
                );
            }
        }
        let (x, y) = motion.position();
        let at = POINT {
            x: bounds.left + (x * spanx as f64).round() as i32,
            y: bounds.top + (y * spany as f64).round() as i32,
        };
        let current = &packs[selected];
        current.sync_local_preference(motion);
        let preview_age = preview.and_then(|p| p.seated_elapsed(current));
        let preview_turn = preview.and_then(|p| p.rolling_turn(current));
        let preview_ride = preview.and_then(|p| p.ride.as_deref());
        let preview_departing = preview_age.is_some_and(|s| s >= crate::motion::STOPPED_TIMEOUT);
        let mut visual = match preview {
            Some(p) if let Some(ride) = preview_ride => current.rolling_pose(&p.clip, ride),
            Some(p) if let Some(age) = preview_age => current.stopped_preview(&p.clip, age),
            Some(p) if let Some((phase, _)) = preview_turn => Some((p.clip.as_str(), phase)),
            Some(p) => Some((p.clip.as_str(), p.phase(current))),
            None => current.presentation(motion),
        };
        let remaining = match preview {
            Some(_) => preview_age.map(crate::motion::stopped_countdown_at),
            None => motion.stopped_remaining_seconds(),
        };
        if reduce
            && remaining.is_some()
            && let Some((id, phase)) = visual.as_mut()
            && let Some(still) = current.stopped_still_phase(id)
        {
            *phase = still;
        }
        let countdown = remaining.and_then(|seconds| {
            let (clip, phase) = visual?;
            Some((current.countdown_lens(clip, phase)?, seconds))
        });
        let area = (
            selected,
            [bounds.left, bounds.top, bounds.right, bounds.bottom],
        );
        if self.ground_area != Some(area) || drag.is_some() {
            self.ground.reset();
        }
        self.ground_area = Some(area);
        let ground_frame = visual
            .filter(|_| preview.is_none() && drag.is_none())
            .and_then(|(clip, phase)| current.ground_frame(motion, clip, phase));
        let riding = preview_ride.is_some() || (preview.is_none() && current.rolling(motion));
        let projection = if let Some(foot) = ground_frame {
            let [w, h] = foot.size;
            let placed = Placement::new([0, 0, w, h]);
            Some(Projection::Feet(self.ground.project(
                foot,
                motion,
                [f64::from(at.x), f64::from(at.y)],
                [
                    f64::from(placed.w) / f64::from(w),
                    f64::from(placed.h) / f64::from(h),
                ],
            )))
        } else {
            self.ground.reset();
            if riding && drag.is_none() {
                Projection::wheels(preview_ride.unwrap_or(motion))
            } else {
                None
            }
        };
        let departing = (preview.is_none() && motion.departing()) || preview_departing;
        // Catch a moving foot on the very first planted tool pose. The route
        // already stopped, and an incoming approval can interrupt immediately.
        const PLANT_SECONDS: f64 = 0.10;
        const SEAT_SECONDS: f64 = 0.14;
        let transition = if departing {
            Some(Transition::Departure)
        } else if preview.is_none()
            && !reduce
            && self.last_body.is_some()
            && motion.locomotion_age() < SEAT_SECONDS
            && (self.last_riding != riding || self.transition == Some(Transition::RideChange))
        {
            Some(Transition::RideChange)
        } else if preview.is_none()
            && !reduce
            && motion.slot_seconds() < SEAT_SECONDS
            && current.needs_tool_fade(motion)
        {
            Some(Transition::ToolChange)
        } else if preview.is_none()
            && !reduce
            && matches!(motion.slot(), crate::motion::TOOL_LOCAL | "tool.network")
            && motion.previous_slot() == "working"
            && motion.slot_seconds() < PLANT_SECONDS
            && (self.last_projection.is_some() || self.transition == Some(Transition::Plant))
        {
            Some(Transition::Plant)
        } else if preview.is_none()
            && !reduce
            && motion.slot_seconds() < SEAT_SECONDS
            && countdown.is_some()
        {
            Some(Transition::Seat)
        } else if preview.is_none()
            && !reduce
            && motion.previous_slot() == "stopped"
            && matches!(motion.slot(), "working" | "waiting")
            && motion.slot_seconds() < SEAT_SECONDS
            && (self.last_countdown.is_some() || self.transition == Some(Transition::Rise))
        {
            Some(Transition::Rise)
        } else {
            None
        };
        if transition.is_some() && self.transition != transition {
            // A regular deletion preserves the last reading. At the timed
            // deadline, zero belongs to the outgoing pose as the petals open.
            self.captured_seconds = if transition == Some(Transition::Departure) {
                self.last_countdown
                    .map(|(_, last)| remaining.unwrap_or(last))
            } else {
                None
            };
            self.captured_pose = self.last_body.map(|(pack, frame, right)| {
                let raw = packs[pack].pixels(frame);
                let projected = if let (Some((lens, _)), Some(seconds)) =
                    (self.last_countdown, self.captured_seconds)
                {
                    let mut last = (*raw).clone();
                    crate::countdown::paint(&mut last, lens, seconds, right);
                    Some(last)
                } else {
                    self.last_projection.map(|p| p.paint(&raw))
                };
                capture_pose(projected.as_ref().unwrap_or(&raw), right)
            });
        } else if transition.is_none() {
            self.captured_pose = None;
            self.captured_seconds = None;
        }
        self.transition = transition;
        let departure_time = if departing {
            visual.map_or(0.0, |(clip, phase)| {
                current.clip_duration(clip).unwrap_or(0.0) * phase
            })
        } else {
            0.0
        };
        let title_opacity = if departing {
            let t = ((departure_time - 0.038) / 0.142).clamp(0.0, 1.0);
            (1.0 - t * t * (3.0 - 2.0 * t)) as f32
        } else {
            1.0
        };
        let frame = visual
            .and_then(|(clip, phase)| current.clip_frame(clip, phase))
            .filter(|_| {
                (preview.is_some() || motion.visible())
                    && !(departing && reduce && departure_time >= 0.160)
            });
        let mix_len = if reduce { 0.160 } else { 0.105 };
        // Give 00 a readable beat, then dissolve the digits into the light
        // building under the red lens as the first petals start to open.
        let reading_hold = if !reduce && self.captured_seconds == Some(0) {
            0.085
        } else {
            0.0
        };
        let stopped_remaining = countdown.map(|(_, seconds)| seconds).or(self
            .captured_seconds
            .filter(|_| departing && departure_time < reading_hold + mix_len));
        if let Some(frame) = frame {
            // Both soles point toward the viewer while seated. Keep the green
            // check and its seated bloom upright for either approach direction.
            let seated = countdown.is_some()
                || visual.is_some_and(|(clip, _)| {
                    if preview.is_some() {
                        current.front_facing_departure(clip, preview_departing.then_some("stopped"))
                    } else {
                        departing
                            && current.front_facing_departure(clip, Some(motion.previous_slot()))
                    }
                });
            let right =
                seated || preview_turn.map_or_else(|| motion.facing_right(), |(_, right)| right);
            let forge_transition = if preview.is_none() && !reduce {
                current.forge_transition(motion)
            } else {
                None
            };
            let mix = if departing && self.captured_pose.is_some() {
                ((departure_time - reading_hold) / mix_len).clamp(0.0, 1.0)
            } else if transition == Some(Transition::Plant) {
                (motion.slot_seconds() / PLANT_SECONDS).clamp(0.0, 1.0)
            } else if matches!(
                transition,
                Some(
                    Transition::Seat
                        | Transition::Rise
                        | Transition::ToolChange
                        | Transition::RideChange
                )
            ) && self.captured_pose.is_some()
            {
                let age = if transition == Some(Transition::RideChange) {
                    motion.locomotion_age()
                } else {
                    motion.slot_seconds()
                };
                let t = (age / SEAT_SECONDS).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            } else {
                forge_transition.map_or(1.0, |(_, progress)| progress)
            };
            let key = (
                selected,
                frame,
                right,
                (title_opacity * 255.0) as u8,
                (mix * 255.0) as u8,
                forge_transition.map(|(frame, _)| frame),
            );
            let changed = self.drawing != Some(key)
                || self.last_projection != projection
                || self.last_countdown != countdown;
            let moved = self.last_location != Some((at.x, at.y));
            if departing {
                self.hover(None);
            } else if moved
                && let Some(tip) = &self.tooltip
                && tip.visible
            {
                tip.position(at);
            }
            // Several sessions can share one compressed pack. A stationary pose
            // needs no decompression; a roaming GPU window can move its visual intact.
            if !changed && self.shown && (!moved || self.gpu.is_some()) {
                if moved {
                    win(unsafe {
                        SetWindowPos(
                            hwnd,
                            None,
                            at.x,
                            at.y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                        )
                    })?;
                    self.last_location = Some((at.x, at.y));
                }
                return Ok(Presented {
                    at,
                    visual,
                    stopped_remaining,
                });
            }
            let raw = current.pixels(frame);
            let projected = if let Some((lens, seconds)) = countdown {
                let mut lit = (*raw).clone();
                crate::countdown::paint(&mut lit, lens, seconds, right);
                Some(lit)
            } else {
                projection.map(|p| p.paint(&raw))
            };
            let source = projected.as_ref().unwrap_or(&raw);
            let outgoing_forge =
                forge_transition.map(|(frame, _)| capture_pose(&current.pixels(frame), right));
            let blended = if mix < 1.0
                && let Some(pose) = self.captured_pose.as_ref().or(outgoing_forge.as_ref())
            {
                let mut next = capture_pose(source, right);
                if reduce {
                    next.bgra.fill(0);
                }
                Some(fade_from_pose(pose, next, mix))
            } else {
                None
            };
            let (page, face) = if let Some(img) = &blended {
                (img, true)
            } else {
                (source, right)
            };
            let rect = [0, 0, page.width, page.height];
            if let Some(g) = &mut self.gpu {
                if changed {
                    let result = g
                        .draw(page, rect, Placement::new(rect), face, title_opacity)
                        .and_then(|_| set_shape(hwnd, page, face, &self.label, title_opacity));
                    if let Err(e) = result {
                        if let Some(f) = trace {
                            writeln!(
                                f,
                                "{}",
                                json!({"event":"gpu_fallback","reason":e.to_string()})
                            )
                            .map_err(|e| e.to_string())?;
                        }
                        drop(self.gpu.take());
                        win(layer_style(hwnd))?;
                    }
                }
                if self.gpu.is_some() && moved {
                    win(unsafe {
                        SetWindowPos(
                            hwnd,
                            None,
                            at.x,
                            at.y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                        )
                    })?;
                }
            }
            if self.gpu.is_none() && (changed || moved) {
                win(self
                    .dib
                    .draw_layer(hwnd, at, page, face, &self.label, title_opacity))?;
            }
            if !self.shown {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                self.shown = true;
            }
            self.drawing = Some(key);
            self.last_projection = projection;
            self.last_riding = riding;
            self.last_countdown = countdown;
            self.last_body = Some((selected, frame, right));
            self.last_location = Some((at.x, at.y));
        } else if self.shown {
            self.hover(None);
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            self.shown = false;
            self.drawing = None;
            self.last_body = None;
            self.last_countdown = None;
            self.last_location = None;
        }

        Ok(Presented {
            at,
            visual,
            stopped_remaining: stopped_remaining.filter(|_| self.shown),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/support/stopped_view.rs"]
mod stopped_view;

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Controls::TTM_GETTEXTW;

    #[test]
    fn rename_updates_the_full_hover_text_only_while_truncated() {
        let platform = Platform::init().unwrap();
        let mut avatar = Avatar::new(&platform, "核对", RECT::default(), &mut None).unwrap();
        assert!(avatar.tooltip.is_none());
        for title in [
            "编写设计任务 Tab 测试用例并验证边界条件",
            "同一个会话更新了需要悬停查看的新标题 & 详情",
        ] {
            avatar.rename(&platform, title).unwrap();
            let tip = avatar.tooltip.as_ref().unwrap().window.0;
            let mut buf = [0u16; 256];
            let info = TTTOOLINFOW {
                cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
                hwnd: avatar.hwnd(),
                uId: 1,
                lpszText: PWSTR(buf.as_mut_ptr()),
                ..Default::default()
            };
            unsafe {
                SendMessageW(
                    tip,
                    TTM_GETTEXTW,
                    Some(WPARAM(buf.len())),
                    Some(LPARAM((&info as *const TTTOOLINFOW) as isize)),
                );
            }
            let end = buf.iter().position(|&c| c == 0).unwrap();
            assert_eq!(String::from_utf16_lossy(&buf[..end]), title);
            avatar.hover(Some(POINT {
                x: WIDTH / 2,
                y: 24,
            }));
            assert!(unsafe { IsWindowVisible(tip) }.as_bool());
            avatar.hover(Some(POINT {
                x: WIDTH / 2,
                y: 80,
            }));
            assert!(!unsafe { IsWindowVisible(tip) }.as_bool());
        }
        avatar.rename(&platform, "已核对").unwrap();
        assert!(avatar.tooltip.is_none());
    }
}
