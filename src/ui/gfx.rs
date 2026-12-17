use crate::ui::theme::{with_alpha, ThemePalette};
use std::collections::HashMap;
use windows::core::{Interface, HSTRING};
use windows::Foundation::TimeSpan;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBitmapInterpolationMode, CompositionStretch, Compositor, ContainerVisual,
    SpriteVisual,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1Shadow, D2D1CreateFactory, ID2D1Bitmap, ID2D1Bitmap1, ID2D1Brush, ID2D1Device,
    ID2D1DeviceContext, ID2D1Effect, ID2D1Factory1, ID2D1GradientStopCollection, ID2D1Image,
    ID2D1Layer, ID2D1LinearGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEBUG_LEVEL_NONE, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PRIMITIVE_BLEND_COPY,
    D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT,
    D2D1_PROPERTY_TYPE_VECTOR4, D2D1_ROUNDED_RECT, D2D1_SHADOW_OPTIMIZATION_QUALITY,
    D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION, D2D1_SHADOW_PROP_COLOR,
    D2D1_SHADOW_PROP_OPTIMIZATION,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteInlineObject,
    IDWriteTextFormat, IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, IDXGISwapChain2,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::{Matrix3x2, Vector2};

#[inline]
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w: w.max(0.0),
            h: h.max(0.0),
        }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
    pub fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
    pub fn inset(&self, d: f32) -> Self {
        Self::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Center,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontKind {
    Title,
    Body,
    BodyStrong,
    Caption,
    CaptionStrong,
    Mono,
    Icon,
}

pub struct TransformOpacityGuard {
    prev_transform: Matrix3x2,
    changed_transform: bool,
    layer: Option<ID2D1Layer>,
}

#[derive(Clone)]
pub struct ShadowSlice {
    bmp: ID2D1Bitmap,
    pad: f32,
    cut: f32,
    tex_w: f32,
}

pub struct Gfx {
    pub dc: ID2D1DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    frame_waitable: HANDLE,
    _d3d: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    _dq_controller: DispatcherQueueController,
    compositor: Compositor,
    _comp_target: DesktopWindowTarget,
    _root_visual: ContainerVisual,
    content_visual: SpriteVisual,
    dwrite: IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    formats: HashMap<(u8, u16), IDWriteTextFormat>,
    ellipsis_trim: IDWriteInlineObject,
    ui_font_text: &'static str,
    ui_font_display: &'static str,
    shadow_baked_dark: Option<bool>,
    shadow_card_r8: Option<ShadowSlice>,
    shadow_card_r4: Option<ShadowSlice>,
    pub dpi: f32,
    pub width_px: u32,
    pub height_px: u32,
}

impl Drop for Gfx {
    fn drop(&mut self) {
        if !self.frame_waitable.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.frame_waitable);
            }
        }
    }
}

fn create_d3d_device() -> windows::core::Result<ID3D11Device> {
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
    let mut device: Option<ID3D11Device> = None;
    let hw = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    };
    if hw.is_ok() {
        if let Some(d) = device {
            return Ok(d);
        }
    }
    let mut warp_dev: Option<ID3D11Device> = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut warp_dev),
            None,
            None,
        )?;
    }
    Ok(warp_dev.unwrap())
}

fn create_text_format(
    dwrite: &IDWriteFactory,
    family: &str,
    size: f32,
    semibold: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let fam = HSTRING::from(family);
    let loc = HSTRING::from("zh-CN");
    let weight = if semibold {
        DWRITE_FONT_WEIGHT_SEMI_BOLD
    } else {
        DWRITE_FONT_WEIGHT_NORMAL
    };
    unsafe {
        dwrite.CreateTextFormat(
            &fam,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &loc,
        )
    }
}

impl Gfx {
    pub fn new(hwnd: HWND, dpi: f32) -> windows::core::Result<Self> {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        let width_px = (rc.right - rc.left).max(1) as u32;
        let height_px = (rc.bottom - rc.top).max(1) as u32;

        let d3d = create_d3d_device()?;
        let dxgi_dev: IDXGIDevice = d3d.cast()?;
        let adapter: IDXGIAdapter = unsafe { dxgi_dev.GetAdapter()? };

        let opts = D2D1_FACTORY_OPTIONS {
            debugLevel: D2D1_DEBUG_LEVEL_NONE,
        };
        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opts))? };
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_dev)? };
        let dc = unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };

        let dxgi_factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };
        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width_px,
            Height: height_px,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 3,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
        };
        let swap_chain =
            unsafe { dxgi_factory.CreateSwapChainForComposition(&d3d, &sc_desc, None)? };
        let sc2: IDXGISwapChain2 = swap_chain.cast()?;
        unsafe {
            sc2.SetMaximumFrameLatency(1)?;
        }
        let frame_waitable = unsafe { sc2.GetFrameLatencyWaitableObject() };

        let dq_opts = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        let dq_controller = unsafe { CreateDispatcherQueueController(dq_opts)? };
        let compositor = Compositor::new()?;
        let desktop_interop: ICompositorDesktopInterop = compositor.cast()?;
        let comp_target = unsafe { desktop_interop.CreateDesktopWindowTarget(hwnd, false)? };
        let root_visual = compositor.CreateContainerVisual()?;
        root_visual.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        comp_target.SetRoot(&root_visual)?;

        let comp_interop: ICompositorInterop = compositor.cast()?;
        let comp_surface = unsafe { comp_interop.CreateCompositionSurfaceForSwapChain(&swap_chain)? };
        let surface_brush = compositor.CreateSurfaceBrushWithSurface(&comp_surface)?;
        surface_brush.SetStretch(CompositionStretch::Fill)?;
        surface_brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;

        let content_visual = compositor.CreateSpriteVisual()?;
        content_visual.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        content_visual.SetBrush(&surface_brush)?;
        root_visual.Children()?.InsertAtTop(&content_visual)?;

        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let has_font = |name: &str| -> bool {
            let mut coll: Option<IDWriteFontCollection> = None;
            if unsafe { dwrite.GetSystemFontCollection(&mut coll, false) }.is_err() {
                return false;
            }
            let Some(coll) = coll else { return false };
            let wname = HSTRING::from(name);
            let mut idx = 0u32;
            let mut exists = windows::core::BOOL::from(false);
            unsafe { coll.FindFamilyName(&wname, &mut idx, &mut exists).is_ok() && exists.as_bool() }
        };
        let ui_font_text = if has_font("Segoe UI Variable Text") {
            "Segoe UI Variable Text"
        } else if has_font("Segoe UI Variable") {
            "Segoe UI Variable"
        } else {
            "Microsoft YaHei UI"
        };
        let ui_font_display = if has_font("Segoe UI Variable Display") {
            "Segoe UI Variable Display"
        } else {
            ui_font_text
        };

        let base_fmt = create_text_format(&dwrite, ui_font_text, 14.0, false)?;
        let ellipsis_trim = unsafe { dwrite.CreateEllipsisTrimmingSign(&base_fmt)? };
        let brush = unsafe {
            dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                },
                None,
            )?
        };

        let mut gfx = Self {
            dc,
            swap_chain,
            frame_waitable,
            _d3d: d3d,
            _d2d_factory: d2d_factory,
            _d2d_device: d2d_device,
            _dq_controller: dq_controller,
            compositor,
            _comp_target: comp_target,
            _root_visual: root_visual,
            content_visual,
            dwrite,
            brush,
            formats: HashMap::new(),
            ellipsis_trim,
            ui_font_text,
            ui_font_display,
            shadow_baked_dark: None,
            shadow_card_r8: None,
            shadow_card_r4: None,
            dpi,
            width_px,
            height_px,
        };
        gfx.bind_target(dpi)?;
        Ok(gfx)
    }

    pub fn play_reveal_animation(&self) {
        if let (Ok(anim), Ok(ease)) = (
            self.compositor.CreateScalarKeyFrameAnimation(),
            self.compositor.CreateCubicBezierEasingFunction(
                Vector2 { X: 0.1, Y: 0.9 },
                Vector2 { X: 0.2, Y: 1.0 },
            ),
        ) {
            let _ = anim.SetDuration(TimeSpan { Duration: 1_800_000 });
            let _ = anim.InsertKeyFrame(0.0, 0.0);
            let _ = anim.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease);
            let _ = self.content_visual.StartAnimation(&HSTRING::from("Opacity"), &anim);
        }
    }

    pub fn bind_target(&mut self, dpi: f32) -> windows::core::Result<()> {
        self.dpi = dpi;
        let surface: IDXGISurface = unsafe { self.swap_chain.GetBuffer(0)? };
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target: ID2D1Bitmap1 =
            unsafe { self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))? };
        unsafe {
            self.dc.SetTarget(&target);
            self.dc.SetDpi(dpi, dpi);
        }
        Ok(())
    }

    pub fn resize(&mut self, w_px: u32, h_px: u32, dpi: f32) -> windows::core::Result<()> {
        let w = w_px.max(1);
        let h = h_px.max(1);
        if w == self.width_px && h == self.height_px && (dpi - self.dpi).abs() < 0.1 {
            return Ok(());
        }
        self.width_px = w;
        self.height_px = h;
        unsafe {
            self.dc.SetTarget(None);
            self.swap_chain.ResizeBuffers(
                3,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
            )?;
        }
        self.bind_target(dpi)?;
        Ok(())
    }

    pub fn logical_size(&self) -> (f32, f32) {
        let scale = (self.dpi / 96.0).max(0.5);
        (self.width_px as f32 / scale, self.height_px as f32 / scale)
    }

    pub fn begin_draw(&self) {
        unsafe {
            if !self.frame_waitable.is_invalid() {
                let _ = WaitForSingleObject(self.frame_waitable, 8);
            }
            self.dc.BeginDraw();
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn end_draw(&self) -> windows::core::Result<()> {
        unsafe {
            self.dc.EndDraw(None, None)?;
            self.swap_chain.Present(0, Default::default()).ok()?;
        }
        Ok(())
    }

    fn set_brush(&self, color: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&color);
        }
        &self.brush
    }

    pub fn fill_rect(&self, r: Rect, c: D2D1_COLOR_F) {
        if c.a <= 0.001 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let b = self.set_brush(c);
        unsafe {
            self.dc.FillRectangle(&r.d2d(), b);
        }
    }

    pub fn fill_round(&self, r: Rect, rad: f32, c: D2D1_COLOR_F) {
        if c.a <= 0.001 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: r.d2d(),
            radiusX: rad,
            radiusY: rad,
        };
        let b = self.set_brush(c);
        unsafe {
            self.dc.FillRoundedRectangle(&rr, b);
        }
    }

    pub fn stroke_round(&self, r: Rect, rad: f32, width: f32, c: D2D1_COLOR_F) {
        if c.a <= 0.001 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let inset = width * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect: r.inset(inset).d2d(),
            radiusX: (rad - inset).max(0.0),
            radiusY: (rad - inset).max(0.0),
        };
        let b = self.set_brush(c);
        unsafe {
            self.dc.DrawRoundedRectangle(&rr, b, width, None);
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, rad: f32, c: D2D1_COLOR_F) {
        if c.a <= 0.001 || rad <= 0.0 {
            return;
        }
        let b = self.set_brush(c);
        let ell = D2D1_ELLIPSE {
            point: pt(cx, cy),
            radiusX: rad,
            radiusY: rad,
        };
        unsafe {
            self.dc.FillEllipse(&ell, b);
        }
    }

    pub fn ensure_shadows(&mut self, is_dark: bool) {
        if self.shadow_baked_dark == Some(is_dark) {
            return;
        }
        let prev_target = unsafe { self.dc.GetTarget().ok() };
        unsafe {
            self.dc.SetDpi(96.0, 96.0);
            self.dc.SetTransform(&Matrix3x2::identity());
        }
        self.shadow_card_r8 = self.bake_shadow_slice(8.0, 7.0, 2.5, if is_dark { 0.24 } else { 0.08 });
        self.shadow_card_r4 = self.bake_shadow_slice(4.0, 6.0, 2.0, if is_dark { 0.22 } else { 0.07 });
        unsafe {
            self.dc.SetTarget(prev_target.as_ref());
            self.dc.SetDpi(self.dpi, self.dpi);
        }
        self.shadow_baked_dark = Some(is_dark);
    }

    fn bake_shadow_slice(&self, rad: f32, sigma: f32, dy: f32, alpha: f32) -> Option<ShadowSlice> {
        let pad = (sigma * 3.5).ceil() + dy.ceil() + 4.0;
        let core = (rad * 2.0 + 16.0).ceil();
        let tex_w = pad * 2.0 + core;
        let tex_u = tex_w as u32;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let shape_bmp: ID2D1Bitmap1 = unsafe {
            self.dc
                .CreateBitmap(D2D_SIZE_U { width: tex_u, height: tex_u }, None, 0, &props)
                .ok()?
        };
        let baked_bmp: ID2D1Bitmap1 = unsafe {
            self.dc
                .CreateBitmap(D2D_SIZE_U { width: tex_u, height: tex_u }, None, 0, &props)
                .ok()?
        };
        let shape_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: pad,
                top: pad,
                right: pad + core,
                bottom: pad + core,
            },
            radiusX: rad,
            radiusY: rad,
        };
        unsafe {
            self.dc.SetTarget(&shape_bmp);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let wb = self.set_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
            self.dc.FillRoundedRectangle(&shape_rr, wb);
            self.dc.EndDraw(None, None).ok()?;
        }
        let effect: ID2D1Effect = unsafe { self.dc.CreateEffect(&CLSID_D2D1Shadow).ok()? };
        let shape_img: ID2D1Image = shape_bmp.cast().ok()?;
        let col_vec: [f32; 4] = [0.0, 0.0, 0.0, alpha];
        let col_bytes: [u8; 16] = unsafe { std::mem::transmute(col_vec) };
        let opt_val: u32 = D2D1_SHADOW_OPTIMIZATION_QUALITY.0 as u32;
        unsafe {
            effect.SetInput(0, &shape_img, false);
            effect
                .SetValue(
                    D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    &sigma.to_le_bytes(),
                )
                .ok()?;
            effect
                .SetValue(
                    D2D1_SHADOW_PROP_COLOR.0 as u32,
                    D2D1_PROPERTY_TYPE_VECTOR4,
                    &col_bytes,
                )
                .ok()?;
            effect
                .SetValue(
                    D2D1_SHADOW_PROP_OPTIMIZATION.0 as u32,
                    D2D1_PROPERTY_TYPE_ENUM,
                    &opt_val.to_le_bytes(),
                )
                .ok()?;
        }
        let out_img: ID2D1Image = unsafe { effect.GetOutput().ok()? };
        unsafe {
            self.dc.SetTarget(&baked_bmp);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let off = pt(0.0, dy);
            self.dc.DrawImage(
                &out_img,
                Some(&off),
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
            let clear_b = self.set_brush(D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 });
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            self.dc.FillRoundedRectangle(&shape_rr, clear_b);
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            self.dc.EndDraw(None, None).ok()?;
        }
        let bmp: ID2D1Bitmap = baked_bmp.cast().ok()?;
        Some(ShadowSlice {
            bmp,
            pad,
            cut: pad + rad.ceil(),
            tex_w,
        })
    }

    fn draw_shadow_9slice(&self, slice: &ShadowSlice, r: Rect, alpha: f32) {
        let alpha = alpha.clamp(0.0, 1.0);
        if alpha <= 0.001 || r.w <= 0.5 || r.h <= 0.5 {
            return;
        }
        let outer = Rect::new(
            r.x - slice.pad,
            r.y - slice.pad,
            r.w + slice.pad * 2.0,
            r.h + slice.pad * 2.0,
        );
        let c = slice.cut.min(outer.w * 0.5).min(outer.h * 0.5);
        let sc = slice.cut;
        let sw = slice.tex_w;
        let sx = [0.0, sc, sw - sc, sw];
        let sy = [0.0, sc, sw - sc, sw];
        let dx = [outer.x, outer.x + c, outer.right() - c, outer.right()];
        let dy = [outer.y, outer.y + c, outer.bottom() - c, outer.bottom()];
        for row in 0..3 {
            for col in 0..3 {
                if row == 1 && col == 1 {
                    continue;
                }
                if dx[col + 1] <= dx[col] + 0.05 || dy[row + 1] <= dy[row] + 0.05 {
                    continue;
                }
                let src = D2D_RECT_F {
                    left: sx[col],
                    top: sy[row],
                    right: sx[col + 1],
                    bottom: sy[row + 1],
                };
                let dst = D2D_RECT_F {
                    left: dx[col],
                    top: dy[row],
                    right: dx[col + 1],
                    bottom: dy[row + 1],
                };
                unsafe {
                    ID2D1RenderTarget::DrawBitmap(
                        &self.dc,
                        &slice.bmp,
                        Some(&dst),
                        alpha,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        Some(&src),
                    );
                }
            }
        }
    }

    pub fn draw_card(&self, r: Rect, rad: f32, pal: &ThemePalette, shadow: bool, alpha: f32) {
        if shadow {
            let slice = if rad >= 6.0 {
                self.shadow_card_r8.as_ref()
            } else {
                self.shadow_card_r4.as_ref()
            };
            if let Some(s) = slice {
                self.draw_shadow_9slice(s, r, alpha);
            }
        }
        self.fill_round(r.inset(0.5), (rad - 0.5).max(0.0), with_alpha(pal.card_bg, alpha));
        self.stroke_round(r, rad, 1.0, with_alpha(pal.card_border, alpha));
    }

    fn create_vertical_elevation_brush(&self, r: Rect, accent: bool, is_dark: bool) -> Option<ID2D1Brush> {
        let stops = if accent {
            if is_dark {
                [
                    D2D1_GRADIENT_STOP { position: 0.0, color: crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x14) },
                    D2D1_GRADIENT_STOP { position: 0.90, color: crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x14) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: crate::ui::theme::rgba(0x00, 0x00, 0x00, 0x24) },
                ]
            } else {
                [
                    D2D1_GRADIENT_STOP { position: 0.0, color: crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x14) },
                    D2D1_GRADIENT_STOP { position: 0.90, color: crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x14) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: crate::ui::theme::rgba(0x00, 0x00, 0x00, 0x66) },
                ]
            }
        } else if is_dark {
            [
                D2D1_GRADIENT_STOP { position: 0.0, color: crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x18) },
                D2D1_GRADIENT_STOP { position: 0.11, color: crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x12) },
                D2D1_GRADIENT_STOP { position: 1.0, color: crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x12) },
            ]
        } else {
            [
                D2D1_GRADIENT_STOP { position: 0.0, color: crate::ui::theme::rgba(0x00, 0x00, 0x00, 0x0F) },
                D2D1_GRADIENT_STOP { position: 0.89, color: crate::ui::theme::rgba(0x00, 0x00, 0x00, 0x0F) },
                D2D1_GRADIENT_STOP { position: 1.0, color: crate::ui::theme::rgba(0x00, 0x00, 0x00, 0x29) },
            ]
        };
        let coll: ID2D1GradientStopCollection = unsafe {
            ID2D1RenderTarget::CreateGradientStopCollection(
                &self.dc,
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
            .ok()?
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: pt(r.x, r.y),
            endPoint: pt(r.x, r.bottom().max(r.y + 1.0)),
        };
        let lgb: ID2D1LinearGradientBrush =
            unsafe { self.dc.CreateLinearGradientBrush(&props, None, &coll).ok()? };
        lgb.cast().ok()
    }

    pub fn stroke_control_elevation(&self, r: Rect, rad: f32, pal: &ThemePalette) {
        if let Some(brush) = self.create_vertical_elevation_brush(r, false, pal.is_dark) {
            let rr = D2D1_ROUNDED_RECT {
                rect: r.inset(0.5).d2d(),
                radiusX: (rad - 0.5).max(0.0),
                radiusY: (rad - 0.5).max(0.0),
            };
            unsafe {
                self.dc.DrawRoundedRectangle(&rr, &brush, 1.0, None);
            }
        } else {
            self.stroke_round(r, rad, 1.0, pal.control_border);
        }
    }

    pub fn stroke_accent_elevation(&self, r: Rect, rad: f32, pal: &ThemePalette) {
        if let Some(brush) = self.create_vertical_elevation_brush(r, true, pal.is_dark) {
            let rr = D2D1_ROUNDED_RECT {
                rect: r.inset(0.5).d2d(),
                radiusX: (rad - 0.5).max(0.0),
                radiusY: (rad - 0.5).max(0.0),
            };
            unsafe {
                self.dc.DrawRoundedRectangle(&rr, &brush, 1.0, None);
            }
        } else {
            self.stroke_round(r, rad, 1.0, crate::ui::theme::rgba(0xFF, 0xFF, 0xFF, 0x14));
        }
    }

    pub fn push_clip(&self, r: Rect) {
        unsafe {
            self.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.dc.PopAxisAlignedClip();
        }
    }

    pub fn push_transform_opacity(&self, bounds: Rect, dy: f32, alpha: f32) -> TransformOpacityGuard {
        let mut prev = Matrix3x2::identity();
        unsafe {
            self.dc.GetTransform(&mut prev);
        }
        let changed_transform = dy.abs() > 0.05;
        if changed_transform {
            let m = Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: prev.M31,
                M32: prev.M32 + dy,
            };
            unsafe {
                self.dc.SetTransform(&m);
            }
        }
        let layer = if alpha < 0.995 {
            unsafe { self.dc.CreateLayer(None).ok() }.inspect(|layer| {
                let params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: bounds.d2d(),
                    geometricMask: std::mem::ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: alpha.clamp(0.0, 1.0),
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                unsafe {
                    self.dc.PushLayer(&params, layer);
                }
            })
        } else {
            None
        };
        TransformOpacityGuard {
            prev_transform: prev,
            changed_transform,
            layer,
        }
    }

    pub fn pop_transform_opacity(&self, g: TransformOpacityGuard) {
        unsafe {
            if g.layer.is_some() {
                self.dc.PopLayer();
            }
            if g.changed_transform {
                self.dc.SetTransform(&g.prev_transform);
            }
        }
    }

    fn text_format(&mut self, kind: FontKind, custom_size: Option<f32>) -> IDWriteTextFormat {
        let disp = self.ui_font_display;
        let body = self.ui_font_text;
        let (family, default_sz, bold) = match kind {
            FontKind::Title => (disp, 26.0, true),
            FontKind::Body => (body, 14.0, false),
            FontKind::BodyStrong => (body, 14.0, true),
            FontKind::Caption => (body, 12.0, false),
            FontKind::CaptionStrong => (body, 12.0, true),
            FontKind::Mono => ("Consolas", 12.0, false),
            FontKind::Icon => ("Segoe Fluent Icons", 16.0, false),
        };
        let sz = custom_size.unwrap_or(default_sz);
        let key = (kind as u8, (sz * 10.0).round() as u16);
        if let Some(f) = self.formats.get(&key) {
            return f.clone();
        }
        let fmt = create_text_format(&self.dwrite, family, sz, bold)
            .unwrap_or_else(|_| create_text_format(&self.dwrite, "Microsoft YaHei UI", sz, bold).unwrap());
        self.formats.insert(key, fmt.clone());
        fmt
    }

    fn build_layout(
        &mut self,
        text: &str,
        kind: FontKind,
        custom_size: Option<f32>,
        max_w: f32,
        max_h: f32,
        halign: TextAlign,
        valign: VAlign,
        wrap: bool,
        ellipsis: bool,
    ) -> Option<(IDWriteTextLayout, f32, f32)> {
        let fmt = self.text_format(kind, custom_size);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, &fmt, max_w.max(1.0), max_h.max(1.0))
                .ok()?
        };
        unsafe {
            let _ = layout.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            let _ = layout.SetTextAlignment(match halign {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = layout.SetParagraphAlignment(match valign {
                VAlign::Top => DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                VAlign::Center => DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            });
            if ellipsis {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = layout.SetTrimming(&trim, &self.ellipsis_trim);
            }
            let mut metrics = DWRITE_TEXT_METRICS::default();
            let (mw, mh) = if layout.GetMetrics(&mut metrics).is_ok() {
                (metrics.widthIncludingTrailingWhitespace, metrics.height)
            } else {
                (0.0, 0.0)
            };
            Some((layout, mw, mh))
        }
    }

    pub fn measure_text(&mut self, text: &str, kind: FontKind, custom_size: Option<f32>, max_w: f32) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        self.build_layout(text, kind, custom_size, max_w, 2000.0, TextAlign::Left, VAlign::Top, false, false)
            .map(|(_, w, h)| (w, h))
            .unwrap_or((0.0, 0.0))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        text: &str,
        r: Rect,
        kind: FontKind,
        custom_size: Option<f32>,
        color: D2D1_COLOR_F,
        halign: TextAlign,
        valign: VAlign,
        wrap: bool,
        ellipsis: bool,
    ) {
        if text.is_empty() || color.a <= 0.001 || r.w <= 0.5 || r.h <= 0.5 {
            return;
        }
        let Some((layout, _, _)) =
            self.build_layout(text, kind, custom_size, r.w, r.h, halign, valign, wrap, ellipsis)
        else {
            return;
        };
        let b = self.set_brush(color);
        unsafe {
            self.dc.DrawTextLayout(
                pt(r.x, r.y),
                &layout,
                b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }

    pub fn draw_glyph(&mut self, ch: char, r: Rect, size: f32, color: D2D1_COLOR_F) {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        self.draw_text(
            s,
            r,
            FontKind::Icon,
            Some(size),
            color,
            TextAlign::Center,
            VAlign::Center,
            false,
            false,
        );
    }
}
