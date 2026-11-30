use std::{ffi::c_void, mem::size_of, slice};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{Error, Result};

use super::label::Label;
use crate::pack::Page;

pub(super) const WIDTH: i32 = 268;
pub(super) const HEIGHT: i32 = 214;
pub(super) const TITLE_HEIGHT: i32 = 27;

#[derive(Copy, Clone)]
pub(super) struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Placement {
    pub(super) fn new(frame: [u32; 4]) -> Self {
        let scale = ((WIDTH - 12) as f64 / frame[2] as f64)
            .min((HEIGHT - TITLE_HEIGHT - 4) as f64 / frame[3] as f64);
        let w = ((frame[2] as f64 * scale).round() as i32).max(1);
        let h = ((frame[3] as f64 * scale).round() as i32).max(1);
        Self {
            x: (WIDTH - w) / 2,
            y: HEIGHT - h,
            w,
            h,
        }
    }
    fn pixel(
        &self,
        x: i32,
        y: i32,
        frame: [u32; 4],
        right: bool,
        atlas_width: u32,
    ) -> Option<usize> {
        let (u, v) = (x - self.x, y - self.y);
        if !(0..self.w).contains(&u) || !(0..self.h).contains(&v) {
            return None;
        }
        let u = if right { u } else { self.w - 1 - u };
        let sx = frame[0] + ((2 * u + 1) as u64 * frame[2] as u64 / (2 * self.w) as u64) as u32;
        let sy = frame[1] + ((2 * v + 1) as u64 * frame[3] as u64 / (2 * self.h) as u64) as u32;
        Some(4 * (sy as usize * atlas_width as usize + sx as usize))
    }
}

/// Keep the exact last pose, including its facing, in window coordinates.
/// This small premultiplied layer is owned only for the duration of a departure.
pub(super) fn capture_pose(page: &Page, right: bool) -> Page {
    let frame = [0, 0, page.width, page.height];
    let place = Placement::new(frame);
    let width = WIDTH - 12;
    let height = HEIGHT - TITLE_HEIGHT - 4;
    let mut bgra = vec![0; (width * height * 4) as usize];
    for y in place.y..place.y + place.h {
        for x in place.x..place.x + place.w {
            let src = place.pixel(x, y, frame, right, page.width).unwrap();
            let dst = (((y - (HEIGHT - height)) * width + x - (WIDTH - width) / 2) * 4) as usize;
            bgra[dst..dst + 4].copy_from_slice(&page.bgra[src..src + 4]);
        }
    }
    Page {
        width: width as u32,
        height: height as u32,
        bgra,
    }
}

pub(super) fn fade_from_pose(pose: &Page, mut next: Page, progress: f64) -> Page {
    let t = progress.clamp(0.0, 1.0);
    let weight = (t * t * (3.0 - 2.0 * t) * 256.0).round() as u16;
    for (dst, src) in next.bgra.iter_mut().zip(&pose.bgra) {
        *dst = ((u16::from(*dst) * weight + u16::from(*src) * (256 - weight) + 128) >> 8) as u8;
    }
    next
}

pub(super) struct Dib {
    pub(super) dc: HDC,
    image: HBITMAP,
    previous: HGDIOBJ,
    data: *mut u8,
    height: i32,
}
impl Dib {
    pub(super) fn new(height: i32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_thread());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: WIDTH,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut::<c_void>();
            let image = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(img) => img,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let previous = SelectObject(dc, image.into());
            Ok(Self {
                dc,
                image,
                previous,
                data: bits.cast(),
                height,
            })
        }
    }
    pub(super) fn pixels(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.data, (WIDTH * self.height * 4) as usize) }
    }
    pub(super) fn draw_layer(
        &mut self,
        hwnd: HWND,
        at: POINT,
        page: &Page,
        right: bool,
        label: &Label,
        title_opacity: f32,
    ) -> Result<()> {
        let frame = [0, 0, page.width, page.height];
        let pixels = self.pixels();
        pixels.fill(0);
        let place = Placement::new(frame);
        for y in place.y..place.y + place.h {
            for x in place.x..place.x + place.w {
                let offset = place.pixel(x, y, frame, right, page.width).unwrap();
                let dest = ((y * WIDTH + x) * 4) as usize;
                pixels[dest..dest + 4].copy_from_slice(&page.bgra[offset..offset + 4]);
            }
        }
        let title = &mut pixels[..label.bgra.len()];
        if title_opacity >= 1.0 {
            title.copy_from_slice(&label.bgra);
        } else if title_opacity > 0.0 {
            for (dst, src) in title.iter_mut().zip(&label.bgra) {
                *dst = (f32::from(*src) * title_opacity).round() as u8;
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&at),
                Some(&SIZE {
                    cx: WIDTH,
                    cy: HEIGHT,
                }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.image.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

// A window region is enforced by USER32 across processes. An HTTRANSPARENT
// response alone only searches other windows owned by the same thread.
pub(super) fn set_shape(
    hwnd: HWND,
    page: &Page,
    right: bool,
    label: &Label,
    title_opacity: f32,
) -> Result<()> {
    const HEADER: usize = size_of::<RGNDATAHEADER>() / 4;
    let frame = [0, 0, page.width, page.height];
    let place = Placement::new(frame);
    let mut words = vec![0u32; HEADER];
    for y in 0..HEIGHT {
        let mut start = None;
        for x in 0..=WIDTH {
            let solid = x < WIDTH
                && if y < label.height {
                    f32::from(label.bgra[((y * WIDTH + x) * 4 + 3) as usize]) * title_opacity >= 0.5
                } else {
                    place
                        .pixel(x, y, frame, right, page.width)
                        .is_some_and(|i| page.bgra[i + 3] != 0)
                };
            if solid && start.is_none() {
                start = Some(x);
            }
            if !solid && let Some(left) = start.take() {
                words.extend([left as u32, y as u32, x as u32, (y + 1) as u32]);
            }
        }
    }
    let n = (words.len() - HEADER) / 4;
    words[..HEADER].copy_from_slice(&[
        size_of::<RGNDATAHEADER>() as u32,
        1,
        n as u32,
        (16 * n) as u32,
        0,
        0,
        WIDTH as u32,
        HEIGHT as u32,
    ]);
    unsafe {
        let shape = ExtCreateRegion(None, (words.len() * 4) as u32, words.as_ptr().cast());
        if shape.is_invalid() {
            return Err(Error::from_thread());
        }
        if SetWindowRgn(hwnd, Some(shape), false) == 0 {
            let e = Error::from_thread();
            let _ = DeleteObject(shape.into());
            return Err(e);
        }
        // USER32 takes ownership of the region after a successful call.
        Ok(())
    }
}
