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

const MAX_TEXT_WIDTH: f32 = 204.0;
const PADDING: f32 = 12.0;

pub(super) struct Label {
    pub bgra: Vec<u8>,
    pub height: i32,
}

pub(super) struct TitlePainter {
    write: IDWriteFactory,
    format: IDWriteTextFormat,
    d2d: ID2D1Factory,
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
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ellipsis = write.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &ellipsis,
            )?;
            let d2d = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            Ok(Self { write, format, d2d })
        }
    }

    // Both presentation backends reuse these premultiplied pixels until the title changes.
    pub(super) fn render(&self, title: &str) -> Result<Label> {
        let mut dib = Dib::new(TITLE_HEIGHT)?;
        let line: Vec<u16> = title
            .split(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}'])
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .encode_utf16()
            .collect();
        let height = TITLE_HEIGHT as f32;
        unsafe {
            let layout =
                self.write
                    .CreateTextLayout(&line, &self.format, MAX_TEXT_WIDTH, height)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            let text_width = metrics.width.ceil().clamp(2.0, MAX_TEXT_WIDTH);
            let left = ((WIDTH as f32 - text_width) * 0.5 - PADDING).floor();
            let target = self
                .d2d
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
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
            let capsule = |inset| D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + inset,
                    top: 0.5 + inset,
                    right: WIDTH as f32 - left - inset,
                    bottom: height - 0.5 - inset,
                },
                radiusX: (height - 1.0) * 0.5 - inset,
                radiusY: (height - 1.0) * 0.5 - inset,
            };
            target.BeginDraw();
            target.Clear(None);
            target.FillRoundedRectangle(&capsule(0.0), &outline);
            target.FillRoundedRectangle(&capsule(1.0), &paper);
            target.DrawTextLayout(
                Vector2 {
                    X: (WIDTH as f32 - MAX_TEXT_WIDTH) * 0.5,
                    Y: 0.0,
                },
                &layout,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            target.EndDraw(None, None)?;
        }
        Ok(Label {
            bgra: dib.pixels().to_vec(),
            height: TITLE_HEIGHT,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_label_fits_short_titles_and_trims_long_titles_on_one_line() {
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
        let short = render("校对");
        let mixed = render("校对标题 · Codex");
        let long = "排查 Rust 角色标题在不同桌面背景中的可读性并重新打包";
        let truncated = render(long);
        assert!(width(&short) < width(&mixed) && width(&mixed) < width(&truncated));
        assert!(width(&truncated) <= (MAX_TEXT_WIDTH + 2.0 * PADDING + 2.0) as usize);
        assert_eq!(truncated.bgra, render(&format!("{long}附加文字")).bgra);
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
}
