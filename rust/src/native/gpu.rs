use crate::pack::Page;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::{Common::*, *};
use windows::core::{Interface, Result};
use windows_numerics::Matrix3x2;

use super::label::Label;
use super::surface::{HEIGHT, Placement, WIDTH};

// Stream the selected cell from the shared CPU atlas. Even a large character
// library needs just one frame-sized sprite texture and a cached title on the GPU.
pub(super) struct Gpu {
    context: ID2D1DeviceContext,
    swap: IDXGISwapChain1,
    _composition: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    label: ID2D1Bitmap1,
    sprite: Option<(u32, u32, ID2D1Bitmap1)>,
}

fn props(options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: options,
        ..Default::default()
    }
}

fn bitmap(context: &ID2D1DeviceContext, w: u32, h: u32, bytes: &[u8]) -> Result<ID2D1Bitmap1> {
    unsafe {
        context.CreateBitmap(
            D2D_SIZE_U {
                width: w,
                height: h,
            },
            Some(bytes.as_ptr().cast()),
            w * 4,
            &props(D2D1_BITMAP_OPTIONS_NONE),
        )
    }
}

pub(super) struct Graphics {
    d3d: ID3D11Device,
    factory: IDXGIFactory2,
    device: ID2D1Device,
    composition: IDCompositionDevice,
}
impl Graphics {
    pub(super) fn new() -> Result<Self> {
        unsafe {
            let mut d3d = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let d3d = d3d.ok_or_else(windows::core::Error::from_thread)?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let device = d2d.CreateDevice(&dxgi)?;
            let composition = DCompositionCreateDevice(&dxgi)?;
            Ok(Self {
                d3d,
                factory,
                device,
                composition,
            })
        }
    }
}
impl Gpu {
    pub(super) fn new(hwnd: HWND, label: &Label, graphics: &Graphics) -> Result<Self> {
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: WIDTH as u32,
                Height: HEIGHT as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap =
                graphics
                    .factory
                    .CreateSwapChainForComposition(&graphics.d3d, &desc, None)?;
            let context = graphics
                .device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let back: IDXGISurface = swap.GetBuffer(0)?;
            let target_bitmap = context.CreateBitmapFromDxgiSurface(
                &back,
                Some(&props(
                    D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                )),
            )?;
            context.SetTarget(&target_bitmap);
            context.SetDpi(96.0, 96.0);
            let composition = graphics.composition.clone();
            let target = composition.CreateTargetForHwnd(hwnd, true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            composition.Commit()?;
            let label = bitmap(&context, WIDTH as u32, label.height as u32, &label.bgra)?;
            Ok(Self {
                context,
                swap,
                _composition: composition,
                _target: target,
                _visual: visual,
                label,
                sprite: None,
            })
        }
    }

    pub(super) fn set_label(&mut self, label: &Label) -> Result<()> {
        self.label = bitmap(
            &self.context,
            WIDTH as u32,
            label.height as u32,
            &label.bgra,
        )?;
        Ok(())
    }

    pub(super) fn draw(
        &mut self,
        page: &Page,
        frame: [u32; 4],
        place: Placement,
        right: bool,
        title_opacity: f32,
    ) -> Result<()> {
        let [x, y, w, h] = frame;
        let rect = |x: f32, y: f32, w: f32, h: f32| D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let dst = rect(
            place.x as f32,
            place.y as f32,
            place.w as f32,
            place.h as f32,
        );
        let pitch = page.width * 4;
        let src = page.bgra[(y * pitch + 4 * x) as usize..].as_ptr().cast();
        unsafe {
            match &self.sprite {
                Some((tw, th, sprite)) if (*tw, *th) == (w, h) => {
                    sprite.CopyFromMemory(None, src, pitch)?;
                }
                _ => {
                    let image = self.context.CreateBitmap(
                        D2D_SIZE_U {
                            width: w,
                            height: h,
                        },
                        Some(src),
                        pitch,
                        &props(D2D1_BITMAP_OPTIONS_NONE),
                    )?;
                    self.sprite = Some((w, h, image));
                }
            }
            self.context.BeginDraw();
            self.context.Clear(None);
            let normal = Matrix3x2 {
                M11: 1.0,
                M22: 1.0,
                ..Default::default()
            };
            if !right {
                self.context.SetTransform(&Matrix3x2 {
                    M11: -1.0,
                    M31: (2 * place.x + place.w) as f32,
                    ..normal
                });
            }
            self.context.DrawBitmap(
                &self.sprite.as_ref().unwrap().2,
                Some(&dst),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
            self.context.SetTransform(&normal);
            self.context.DrawBitmap(
                &self.label,
                None,
                title_opacity.clamp(0.0, 1.0),
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
            self.context.EndDraw(None, None)?;
            self.swap.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}
