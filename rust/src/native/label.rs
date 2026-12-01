use std::cell::RefCell;

use image::{GenericImageView, RgbaImage, imageops};
use windows::{
    Win32::{
        Foundation::{E_FAIL, RECT},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{BOOL, Error, Result, w},
};
use windows_numerics::Vector2;

use super::surface::{Dib, WIDTH};
use crate::pack::premultiply_bgra;

pub(super) const TITLE_HEIGHT: i32 = 38;
const TEXT_TOP: i32 = 13;
const INSET: i32 = 12;
const MAX_TEXT_WIDTH: i32 = 204;
const MAX_WIDTH: i32 = MAX_TEXT_WIDTH + INSET * 2;
const CAP: i32 = 15;
const HALF_LOOP: i32 = 11;
const MIN_WIDTH: i32 = 2 * (CAP + HALF_LOOP);

pub(super) struct Label {
    pub bgra: Vec<u8>,
    pub bounds: RECT,
    pub truncated: bool,
}

// Only the two spans of plain enamel stretch. The brass loop and both rivets
// keep their original proportions even at the minimum width.
fn slice_edges(width: i32) -> [i32; 6] {
    let middle = width / 2;
    [
        0,
        CAP,
        middle - HALF_LOOP,
        middle + HALF_LOOP,
        width - CAP,
        width,
    ]
}

fn artwork(target: &ID2D1DCRenderTarget) -> Result<ID2D1Bitmap> {
    let png = include_bytes!("../../../assets/design/walklight-visor-nameplate.png");
    let mut master = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|e| Error::new(E_FAIL, e.to_string()))?
        .into_rgba8();
    premultiply_bgra(master.as_mut());

    // Prefilter the five crops from the design master once, at desktop resolution.
    let source = [54, 236, 954, 1218, 1932, 2116];
    let mut strip = RgbaImage::new(MAX_WIDTH as u32, TITLE_HEIGHT as u32);
    for (src, dst) in source.windows(2).zip(slice_edges(MAX_WIDTH).windows(2)) {
        let crop = master.view(src[0], 106, src[1] - src[0], 464);
        let patch = imageops::resize(
            &*crop,
            (dst[1] - dst[0]) as u32,
            TITLE_HEIGHT as u32,
            imageops::FilterType::Triangle,
        );
        imageops::replace(&mut strip, &patch, i64::from(dst[0]), 0);
    }
    unsafe {
        target.CreateBitmap(
            D2D_SIZE_U {
                width: strip.width(),
                height: strip.height(),
            },
            Some(strip.as_ptr().cast()),
            strip.width() * 4,
            &D2D1_BITMAP_PROPERTIES {
                pixelFormat: target.GetPixelFormat(),
                dpiX: 96.0,
                dpiY: 96.0,
            },
        )
    }
}

pub(super) struct TitlePainter {
    write: IDWriteFactory,
    format: IDWriteTextFormat,
    ellipsis: IDWriteInlineObject,
    target: ID2D1DCRenderTarget,
    plate: ID2D1Bitmap,
    ink: ID2D1SolidColorBrush,
    // The fixed-size software canvas is shared by every avatar on the UI thread.
    dib: RefCell<Dib>,
}

impl TitlePainter {
    pub(super) fn new() -> Result<Self> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            write.GetSystemFontCollection(&mut fonts, false)?;
            let mut family = w!("Microsoft YaHei UI");
            if let Some(fonts) = fonts {
                let mut exists = BOOL::default();
                let mut index = 0;
                fonts.FindFamilyName(w!("Noto Sans SC"), &mut index, &mut exists)?;
                if exists.as_bool() {
                    family = w!("Noto Sans SC");
                }
            }
            let format = write.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                17.0,
                w!("zh-CN"),
            )?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ellipsis = write.CreateEllipsisTrimmingSign(&format)?;
            let dib = Dib::new(TITLE_HEIGHT)?;
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            target.BindDC(
                dib.dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: WIDTH,
                    bottom: TITLE_HEIGHT,
                },
            )?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let plate = artwork(&target)?;
            let ink = target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 251.0 / 255.0,
                    g: 223.0 / 255.0,
                    b: 173.0 / 255.0,
                    a: 1.0,
                },
                None,
            )?;
            Ok(Self {
                write,
                format,
                ellipsis,
                target,
                plate,
                ink,
                dib: RefCell::new(dib),
            })
        }
    }

    pub(super) fn render(&self, title: &str) -> Result<Label> {
        let line: Vec<u16> = title
            .split([
                '\r', '\n', '\t', '\u{000b}', '\u{000c}', '\u{0085}', '\u{2028}', '\u{2029}',
            ])
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .encode_utf16()
            .collect();
        unsafe {
            let layout = self.write.CreateTextLayout(
                &line,
                &self.format,
                MAX_TEXT_WIDTH as f32,
                (TITLE_HEIGHT - TEXT_TOP) as f32,
            )?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            let truncated = metrics.width > MAX_TEXT_WIDTH as f32;
            let width =
                (metrics.width.ceil().min(MAX_TEXT_WIDTH as f32) as i32 + 2 * INSET).max(MIN_WIDTH);
            let left = WIDTH / 2 - width / 2;
            let bounds = RECT {
                left,
                top: 0,
                right: left + width,
                bottom: TITLE_HEIGHT,
            };
            layout.SetMaxWidth((width - 2 * INSET) as f32)?;
            if truncated {
                layout.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &self.ellipsis,
                )?;
            } else {
                layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            self.target.BeginDraw();
            self.target.Clear(None);
            let span = |x1: i32, x2: i32| D2D_RECT_F {
                left: x1 as f32,
                top: 0.0,
                right: x2 as f32,
                bottom: TITLE_HEIGHT as f32,
            };
            for (src, dst) in slice_edges(MAX_WIDTH)
                .windows(2)
                .zip(slice_edges(width).windows(2))
            {
                if dst[0] < dst[1] {
                    self.target.DrawBitmap(
                        &self.plate,
                        Some(&span(left + dst[0], left + dst[1])),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        Some(&span(src[0], src[1])),
                    );
                }
            }
            let origin = Vector2 {
                X: (left + INSET) as f32,
                Y: TEXT_TOP as f32,
            };
            self.target
                .DrawTextLayout(origin, &layout, &self.ink, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            self.target.EndDraw(None, None)?;
            Ok(Label {
                bgra: self.dib.borrow_mut().pixels().to_vec(),
                bounds,
                truncated,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plate_fits_short_titles_and_preserves_its_hardware() {
        let painter = TitlePainter::new().unwrap();
        let render = |text: &str| painter.render(text).unwrap();
        let short = render("核对");
        let mixed = render("核对标题 · Codex");
        let narrow = render("I");
        assert!(!short.truncated && !mixed.truncated && !narrow.truncated);
        assert_eq!(short.bounds.right - short.bounds.left, 58);
        assert_eq!(narrow.bounds.right - narrow.bounds.left, MIN_WIDTH);
        assert!(short.bounds.left > mixed.bounds.left);
        assert_eq!(render("A\r\nB").bgra, render("A B").bgra);
        assert_ne!(render("A&B").bgra, render("AB").bgra);
        let long = render(&"测".repeat(13));
        let row = |label: &Label, x: i32, y: i32, width: i32| {
            let i = ((y * WIDTH + x) * 4) as usize;
            label.bgra[i..i + width as usize * 4].to_vec()
        };
        for y in 0..TEXT_TOP {
            assert_eq!(
                row(&short, WIDTH / 2 - HALF_LOOP, y, 2 * HALF_LOOP),
                row(&long, WIDTH / 2 - HALF_LOOP, y, 2 * HALF_LOOP)
            );
        }
        for y in 0..TITLE_HEIGHT {
            assert_eq!(
                row(&short, short.bounds.left, y, INSET),
                row(&long, long.bounds.left, y, INSET)
            );
            assert_eq!(
                row(&short, short.bounds.right - INSET, y, INSET),
                row(&long, long.bounds.right - INSET, y, INSET)
            );
        }
        assert!(
            mixed
                .bgra
                .as_chunks::<4>()
                .0
                .contains(&[173, 223, 251, 255])
        );
        assert!(
            mixed
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3].iter().all(|&c| c <= p[3]))
        );
    }

    #[test]
    fn ellipsis_uses_glyph_width_and_keeps_the_same_visible_prefix() {
        let painter = TitlePainter::new().unwrap();
        let render = |text: &str| painter.render(text).unwrap();
        let exact = render(&"测".repeat(12));
        let overflow = render(&"测".repeat(13));
        assert_eq!(exact.bounds, overflow.bounds);
        assert_eq!(overflow.bounds.right - overflow.bounds.left, MAX_WIDTH);
        assert!(!exact.truncated && overflow.truncated);
        assert_ne!(exact.bgra, overflow.bgra);
        assert_eq!(overflow.bgra, render(&format!("{}…", "测".repeat(11))).bgra);
        let long = render("编写设计任务 Tab 测试用例并验证边界条件");
        assert!(long.truncated);
        assert_eq!(
            long.bgra,
            render("编写设计任务 Tab 测试用例有另一个结尾").bgra
        );
        assert!(!render("iiiiiiiiiiiiiiiiiiii").truncated);
        assert!(render("WWWWWWWWWWWWWWWWWWWW").truncated);
    }
}
