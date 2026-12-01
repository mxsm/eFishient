use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{BOOL, Result, w},
};
use windows_numerics::Vector2;

use super::surface::{Dib, TITLE_HEIGHT, WIDTH};

const MAX_TEXT_WIDTH: i32 = 204;
const PADDING: f32 = 12.0;
const SCROLL_SPEED: f64 = 36.0;
const END_PAUSE: f64 = 1.2;

pub(super) struct Label {
    pub bgra: Vec<u8>,
    pub height: i32,
    layout: IDWriteTextLayout,
    text_width: i32,
    left_padding: f32,
    elapsed: f64,
    offset: i32,
}

impl Label {
    pub(super) fn scroll(&mut self, painter: &TitlePainter, dt: f64, reduce: bool) -> Result<bool> {
        let overflow = self.text_width - MAX_TEXT_WIDTH;
        if overflow <= 0 {
            return Ok(false);
        }
        let leg = END_PAUSE + f64::from(overflow) / SCROLL_SPEED;
        let cycle = 2.0 * leg;
        self.elapsed = if reduce {
            0.0
        } else {
            (self.elapsed + dt) % cycle
        };
        let travel = if self.elapsed < leg {
            self.elapsed - END_PAUSE
        } else {
            cycle - self.elapsed
        };
        let offset = (travel * SCROLL_SPEED)
            .round()
            .clamp(0.0, f64::from(overflow)) as i32;
        if offset == self.offset {
            return Ok(false);
        }
        self.offset = offset;
        painter.paint(self)?;
        Ok(true)
    }
}

pub(super) struct TitlePainter {
    write: IDWriteFactory,
    format: IDWriteTextFormat,
    target: ID2D1DCRenderTarget,
    outline: ID2D1SolidColorBrush,
    paper: ID2D1SolidColorBrush,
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
            let color = |r: u8, g: u8, b: u8| D2D1_COLOR_F {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a: 1.0,
            };
            let outline = target.CreateSolidColorBrush(&color(139, 115, 91), None)?;
            let paper = target.CreateSolidColorBrush(&color(255, 246, 222), None)?;
            let ink = target.CreateSolidColorBrush(&color(57, 44, 49), None)?;
            Ok(Self {
                write,
                format,
                target,
                outline,
                paper,
                ink,
                dib: RefCell::new(dib),
            })
        }
    }

    pub(super) fn render(&self, title: &str) -> Result<Label> {
        let line: Vec<u16> = title
            .split([
                '\r', '\n', '\u{000b}', '\u{000c}', '\u{0085}', '\u{2028}', '\u{2029}',
            ])
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .encode_utf16()
            .collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let (layout, overhang) = unsafe {
            let layout = self.write.CreateTextLayout(
                &line,
                &self.format,
                MAX_TEXT_WIDTH as f32,
                TITLE_HEIGHT as f32,
            )?;
            layout.GetMetrics(&mut metrics)?;
            let overhang = layout.GetOverhangMetrics()?;
            (layout, overhang)
        };
        // Include ink beyond the advance width and a pixel for glyph hinting.
        let left_padding = overhang.left.max(0.0).ceil() + 1.0;
        let right = metrics
            .width
            .max(metrics.layoutWidth + overhang.right)
            .ceil()
            + 1.0;
        let mut label = Label {
            bgra: vec![0; (WIDTH * TITLE_HEIGHT * 4) as usize],
            height: TITLE_HEIGHT,
            layout,
            text_width: (left_padding + right) as i32,
            left_padding,
            elapsed: 0.0,
            offset: 0,
        };
        self.paint(&mut label)?;
        Ok(label)
    }

    fn paint(&self, label: &mut Label) -> Result<()> {
        let height = label.height as f32;
        let width = label.text_width.min(MAX_TEXT_WIDTH);
        let left = ((WIDTH - width) / 2) as f32;
        let right = left + width as f32;
        let capsule = |inset| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: left - PADDING + inset,
                top: 0.5 + inset,
                right: right + PADDING - inset,
                bottom: height - 0.5 - inset,
            },
            radiusX: (height - 1.0) * 0.5 - inset,
            radiusY: (height - 1.0) * 0.5 - inset,
        };
        let clip = D2D_RECT_F {
            left,
            top: 1.0,
            right,
            bottom: height - 1.0,
        };
        unsafe {
            self.target.BeginDraw();
            self.target.Clear(None);
            self.target
                .FillRoundedRectangle(&capsule(0.0), &self.outline);
            self.target.FillRoundedRectangle(&capsule(1.0), &self.paper);
            self.target
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            self.target.DrawTextLayout(
                Vector2 {
                    X: left + label.left_padding - label.offset as f32,
                    Y: 0.0,
                },
                &label.layout,
                &self.ink,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
            self.target.PopAxisAlignedClip();
            self.target.EndDraw(None, None)?;
        }
        label.bgra.copy_from_slice(self.dib.borrow_mut().pixels());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_label_fits_short_titles_on_one_line() {
        let painter = TitlePainter::new().unwrap();
        let render = |text: &str| painter.render(text).unwrap();
        let width = |label: &Label| {
            let row = (WIDTH * (TITLE_HEIGHT / 2) * 4) as usize;
            label.bgra[row..row + WIDTH as usize * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[3] != 0)
                .count()
        };
        let mut short = render("校对");
        let mixed = render("校对标题 · Codex");
        assert!(width(&short) < width(&mixed));
        assert!(!short.scroll(&painter, 10.0, false).unwrap());
        assert_eq!(render("A\r\nB").bgra, render("A B").bgra);
        assert_ne!(render("A&B").bgra, render("AB").bgra);
        assert!(
            mixed
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] == 255 && p[0] < 80 && p[1] < 80 && p[2] < 80)
        );
        assert!(
            mixed
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3].iter().all(|&v| v <= p[3]))
        );
    }

    #[test]
    fn native_label_reveals_the_end_of_a_long_title_and_returns_to_the_start() {
        let painter = TitlePainter::new().unwrap();
        let prefix = "编写设计任务 Tab 测试 · 排查 Rust 桌面角色标题的显示效果 ";
        let mut label = painter.render(&format!("{prefix}最终结果")).unwrap();
        let mut other = painter.render(&format!("{prefix}重新打包")).unwrap();
        let initial = label.bgra.clone();
        assert_eq!(initial, other.bgra);

        let overflow = label.text_width - MAX_TEXT_WIDTH;
        assert!(overflow > 0);
        let travel = f64::from(overflow) / SCROLL_SPEED;
        assert!(!label.scroll(&painter, END_PAUSE / 2.0, false).unwrap());
        assert!(
            label
                .scroll(&painter, (END_PAUSE + travel) / 2.0, false)
                .unwrap()
        );
        assert!(0 < label.offset && label.offset < overflow);
        assert_ne!(initial, label.bgra);
        assert!(
            label
                .scroll(&painter, (travel + END_PAUSE) / 2.0, false)
                .unwrap()
        );
        assert_eq!(label.offset, overflow);
        assert!(!label.scroll(&painter, END_PAUSE / 4.0, false).unwrap());

        let other_travel = f64::from(other.text_width - MAX_TEXT_WIDTH) / SCROLL_SPEED;
        assert!(
            other
                .scroll(&painter, END_PAUSE + other_travel, false)
                .unwrap()
        );
        assert_ne!(label.bgra, other.bgra);
        assert!(
            initial
                .chunks_exact(4)
                .zip(label.bgra.chunks_exact(4))
                .all(|(a, b)| a[3] == b[3])
        );

        assert!(
            label
                .scroll(&painter, END_PAUSE / 4.0 + travel / 2.0, false)
                .unwrap()
        );
        assert!(0 < label.offset && label.offset < overflow);
        assert!(
            label
                .scroll(&painter, travel / 2.0 + END_PAUSE / 2.0, false)
                .unwrap()
        );
        assert_eq!(label.bgra, initial);
        assert!(other.scroll(&painter, 0.0, true).unwrap());
        assert_eq!(other.bgra, initial);
    }
}
