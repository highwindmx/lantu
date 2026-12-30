//! FP16 Direct2D canvas inside a child window. Everything here is linear and
//! premultiplied, so HDR photos keep their highlights above SDR white.
use anyhow::{Result, ensure};
use glass_codec::Photo;
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Default, Debug)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);

impl Rect {
    fn raw(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.0,
            top: self.1,
            right: self.0 + self.2,
            bottom: self.1 + self.3,
        }
    }
}

fn props(opts: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
        bitmapOptions: opts,
        ..Default::default()
    }
}

pub struct Bitmap {
    pub w: f32,
    pub h: f32,
    tiles: Vec<(Rect, ID2D1Bitmap1)>,
}

impl Bitmap {
    // Animation decoders hand back complete canvases. Reuse the GPU tiles
    // between frames instead of reallocating them.
    pub fn update(&mut self, photo: &Photo) -> Result<()> {
        ensure!(
            (self.w, self.h) == (photo.w as f32, photo.h as f32)
                && photo.pixels.len() == photo.w as usize * photo.h as usize,
            "动画帧尺寸不一致"
        );
        for (r, tile) in &self.tiles {
            let offset = r.1 as usize * photo.w as usize + r.0 as usize;
            unsafe {
                tile.CopyFromMemory(None, photo.pixels[offset..].as_ptr().cast(), photo.w * 8)?;
            }
        }
        Ok(())
    }
}

pub struct Canvas {
    _comp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual,
    swap: IDXGISwapChain1,
    dc: ID2D1DeviceContext,
    back: Option<ID2D1Bitmap1>,
    dims: (u32, u32),
    pub dpi: f32,
}

impl Canvas {
    pub fn new(hwnd: isize) -> Result<Self> {
        unsafe {
            let mut dev = None;
            let create = |driver, dev: &mut Option<ID3D11Device>| {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(dev),
                    None,
                    None,
                )
            };
            create(D3D_DRIVER_TYPE_HARDWARE, &mut dev)
                .or_else(|_| create(D3D_DRIVER_TYPE_WARP, &mut dev))?;
            let dev = dev.unwrap();
            let dx: IDXGIDevice = dev.cast()?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&dx)?;
            let f: IDXGIFactory2 = CreateDXGIFactory1()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 1,
                Height: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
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
            let swap = f.CreateSwapChainForComposition(&dev, &desc, None)?;
            swap.cast::<IDXGISwapChain3>()?
                .SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709)?;
            let root = comp.CreateVisual()?;
            root.SetContent(&swap)?;
            let target = comp.CreateTargetForHwnd(HWND(hwnd as _), true)?;
            target.SetRoot(&root)?;
            comp.Commit()?;
            let dc = D2D1CreateDevice(&dx, None)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            Ok(Self {
                _comp: comp,
                _target: target,
                _root: root,
                swap,
                dc,
                back: None,
                dims: (0, 0),
                dpi: 1.,
            })
        }
    }

    pub fn begin(&mut self, w: u32, h: u32, dpi: f32) -> Result<()> {
        unsafe {
            if self.dims != (w, h) {
                self.dc.SetTarget(None);
                self.back = None;
                self.swap
                    .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                let surface: IDXGISurface = self.swap.GetBuffer(0)?;
                let target = self.dc.CreateBitmapFromDxgiSurface(
                    &surface,
                    Some(&props(
                        D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    )),
                )?;
                self.dc.SetTarget(&target);
                self.back = Some(target);
                self.dims = (w, h);
            }
            self.dpi = dpi;
            self.dc.SetDpi(96. * dpi, 96. * dpi);
            self.dc.BeginDraw();
            self.dc.Clear(None);
        }
        Ok(())
    }

    pub fn end(&self) -> Result<()> {
        unsafe {
            self.dc.EndDraw(None, None)?;
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }

    pub fn upload(&self, im: &Photo) -> Result<Bitmap> {
        let mut tiles = vec![];
        unsafe {
            let max = self.dc.GetMaximumBitmapSize().min(8192);
            for y in (0..im.h).step_by(max as usize) {
                for x in (0..im.w).step_by(max as usize) {
                    let (w, h) = ((im.w - x).min(max), (im.h - y).min(max));
                    let p = &im.pixels[(y * im.w + x) as usize];
                    let bmp = self.dc.CreateBitmap(
                        D2D_SIZE_U { width: w, height: h },
                        Some(bytemuck::bytes_of(p).as_ptr().cast()),
                        im.w * 8,
                        &props(D2D1_BITMAP_OPTIONS_NONE),
                    )?;
                    tiles.push((Rect(x as _, y as _, w as _, h as _), bmp));
                }
            }
        }
        Ok(Bitmap {
            w: im.w as _,
            h: im.h as _,
            tiles,
        })
    }

    pub fn photo(&self, b: &Bitmap, (cx, cy): (f32, f32), scale: f32, turn: i32) {
        let actual = (scale * self.dpi - 1.).abs() < 0.00001;
        let snap = |p: f32, n: f32| ((p * self.dpi - n / 2.).round() + n / 2.) / self.dpi;
        let (cx, cy) = if actual {
            let (w, h) = if turn % 2 == 0 {
                (b.w, b.h)
            } else {
                (b.h, b.w)
            };
            (snap(cx, w), snap(cy, h))
        } else {
            (cx, cy)
        };
        unsafe {
            self.dc.SetTransform(&Matrix3x2::rotation_around(
                turn as f32 * 90.,
                Vector2 { X: cx, Y: cy },
            ));
            let x = cx - b.w * scale / 2.;
            let y = cy - b.h * scale / 2.;
            for (r, t) in &b.tiles {
                let dest = Rect(x + r.0 * scale, y + r.1 * scale, r.2 * scale, r.3 * scale);
                let filter = if actual {
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else if scale * self.dpi < 0.65 {
                    D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR
                } else {
                    D2D1_INTERPOLATION_MODE_LINEAR
                };
                self.dc
                    .DrawBitmap(t, Some(&dest.raw()), 1., filter, None, None);
            }
            self.dc.SetTransform(&Matrix3x2::identity());
        }
    }
}

// Sample the desktop HDR path once per window so SDR content and photos share
// the same white level.
pub fn display(hwnd: isize) -> (f32, f32) {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    unsafe {
        let mon = MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST);
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            for i in 0..16 {
                let Ok(a) = factory.EnumAdapters1(i) else {
                    break;
                };
                for n in 0..32 {
                    let Ok(out) = a.EnumOutputs(n) else { break };
                    if let Ok(desc) = out.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1())
                        && desc.Monitor == mon
                        && desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
                    {
                        return (
                            if desc.MaxLuminance >= 200. {
                                desc.MaxLuminance.min(10000.)
                            } else {
                                1000.
                            },
                            sdr_white(desc.DeviceName),
                        );
                    }
                }
            }
        }
        (80., 1.)
    }
}

// Match the per-output Windows "SDR content brightness" setting on an HDR desktop.
fn sdr_white(name: [u16; 32]) -> f32 {
    use windows::Win32::Devices::Display::*;
    unsafe {
        let mut n = 0;
        let mut m = 0;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).is_err() {
            return 1.;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n,
            paths.as_mut_ptr(),
            &mut m,
            modes.as_mut_ptr(),
            None,
        )
        .is_err()
        {
            return 1.;
        }
        for path in &paths[..n as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 || src.viewGdiDeviceName != name {
                continue;
            }
            let mut level = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut level.header) == 0 {
                return (level.SDRWhiteLevel as f32 / 1000.).clamp(1., 10.);
            }
        }
    }
    1.
}
