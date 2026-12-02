use super::stride::{FootProjection, GroundedWalk};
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
    last_projection: Option<FootProjection>,
    last_body: Option<(usize, Frame, bool)>,
    last_location: Option<(i32, i32)>,
    captured_pose: Option<Page>,
    transition: Option<Transition>,
}

#[derive(Clone, Copy, PartialEq)]
enum Transition {
    Departure,
    Plant,
}
pub(super) struct Presented<'a> {
    pub at: POINT,
    pub visual: Option<(&'a str, f64)>,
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
            shown: false,
            drawing: None,
            last_body: None,
            last_location: None,
            captured_pose: None,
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
        self.drawing = None;
        self.last_body = None;
        self.captured_pose = None;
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
        let visual = match preview {
            Some(p) => Some((p.clip.as_str(), p.phase(current))),
            None => current.presentation(motion),
        };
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
        let projection = if let Some(foot) = ground_frame {
            let [w, h] = foot.size;
            let placed = Placement::new([0, 0, w, h]);
            Some(self.ground.project(
                foot,
                motion,
                [f64::from(at.x), f64::from(at.y)],
                [
                    f64::from(placed.w) / f64::from(w),
                    f64::from(placed.h) / f64::from(h),
                ],
            ))
        } else {
            self.ground.reset();
            None
        };
        let departing = preview.is_none() && motion.departing();
        // Catch a moving foot on the very first planted tool pose. The route
        // already stopped, and an incoming approval can interrupt immediately.
        const PLANT_SECONDS: f64 = 0.10;
        let transition = if departing {
            Some(Transition::Departure)
        } else if preview.is_none()
            && !reduce
            && matches!(motion.slot(), crate::motion::TOOL_LOCAL | "tool.network")
            && motion.previous_slot() == "working"
            && motion.slot_seconds() < PLANT_SECONDS
            && (self.last_projection.is_some() || self.transition == Some(Transition::Plant))
        {
            Some(Transition::Plant)
        } else {
            None
        };
        if transition.is_some() && self.transition != transition {
            self.captured_pose = self.last_body.map(|(pack, frame, right)| {
                let raw = packs[pack].pixels(frame);
                let projected = self.last_projection.map(|p| p.paint(&raw));
                capture_pose(projected.as_ref().unwrap_or(&raw), right)
            });
        } else if transition.is_none() {
            self.captured_pose = None;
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
                preview.is_some()
                    || (motion.visible() && !(departing && reduce && departure_time >= 0.160))
            });
        if let Some(frame) = frame {
            let right = motion.facing_right();
            let forge_transition = if preview.is_none() && !reduce {
                current.forge_transition(motion)
            } else {
                None
            };
            let mix_len = if reduce { 0.160 } else { 0.105 };
            let mix = if departing && self.captured_pose.is_some() {
                (departure_time / mix_len).clamp(0.0, 1.0)
            } else if transition == Some(Transition::Plant) {
                (motion.slot_seconds() / PLANT_SECONDS).clamp(0.0, 1.0)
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
            let changed = self.drawing != Some(key) || self.last_projection != projection;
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
                return Ok(Presented { at, visual });
            }
            let raw = current.pixels(frame);
            let projected = projection.map(|p| p.paint(&raw));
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
            self.last_location = None;
        }

        Ok(Presented { at, visual })
    }
}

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
