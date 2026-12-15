use crate::backdrop::BackdropCapture;
use crate::config::{is_autostart_enabled, to_wide_null, AppConfig, GlassTheme, HotkeyMode, TabKind, ViewMode};
use crate::files::FileItem;
use crate::hotkey::format_hotkey;
use crate::icons::IconCache;
use std::ffi::CString;
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1Image,
    ID2D1RenderTarget, ID2D1SolidColorBrush, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_ROUNDED_RECT, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC,
    D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
    DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

pub const SHADOW_MARGIN: f32 = 14.0;
const HLSL_SRC: &str = include_str!("glass_shader.hlsl");

#[repr(C)]
#[derive(Clone, Copy)]
struct GlassParams {
    resolution: [f32; 2],
    mouse: [f32; 2],
    corner_radius: f32,
    refraction: f32,
    aberration: f32,
    blur_px: f32,
    slide_offset_px: f32,
    is_dark: f32,
    dpi_scale: f32,
    shadow_margin: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BlurParams {
    texel_size: [f32; 2],
    blur_dir: [f32; 2],
    blur_scale: f32,
    _pad: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HitAction {
    HeaderBack,
    TogglePin,
    ToggleViewMode,
    ToggleSettings,
    SelectTab(usize),
    AddTabMenu,
    FocusSearch,
    ClearSearch,
    FileItem(usize),
    FileAreaBackground,
    OpenCurrentFolder,
    ChangeCurrentFolder,
    // Settings actions
    PresetHotkeyDoubleCtrl,
    RecordCustomHotkey,
    SetTheme(GlassTheme),
    SliderBlur(UiRect),
    SliderRefraction(UiRect),
    SliderAberration(UiRect),
    SliderRadius(UiRect),
    ToggleAutostart,
    AddFolderTab,
    ResetGlassDefaults,
}

#[derive(Debug, Clone)]
pub struct HitBox {
    pub rect: UiRect,
    pub action: HitAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    Blur,
    Refraction,
    Aberration,
    Radius,
}

pub struct UiFrameState<'a> {
    pub config: &'a AppConfig,
    pub items: &'a [&'a FileItem],
    pub settings_open: bool,
    pub subpath_label: Option<&'a str>,
    pub search_query: &'a str,
    pub search_focused: bool,
    pub scroll_offset: f32,
    pub settings_scroll: f32,
    pub max_scroll: f32,
    pub selected_index: Option<usize>,
    pub hovered_index: Option<usize>,
    pub hovered_tab: Option<usize>,
    pub hovered_header_btn: Option<usize>,
    pub renaming_index: Option<usize>,
    pub renaming_tab: Option<usize>,
    pub rename_buffer: &'a str,
    pub recording_hotkey: bool,
    pub hotkey_error: Option<&'a str>,
    pub status_toast: Option<&'a str>,
    pub mouse_dip: (f32, f32),
    pub slide_offset_px: f32,
}

struct ShaderBytecode {
    vs: Vec<u8>,
    ps_blur: Vec<u8>,
    ps_glass: Vec<u8>,
}

struct GpuSurface {
    width_px: u32,
    height_px: u32,
    swapchain: IDXGISwapChain1,
    backbuffer_rtv: ID3D11RenderTargetView,
    blur_temp_tex: ID3D11Texture2D,
    blur_temp_rtv: ID3D11RenderTargetView,
    blur_temp_srv: ID3D11ShaderResourceView,
    blur_out_tex: ID3D11Texture2D,
    blur_out_rtv: ID3D11RenderTargetView,
    blur_out_srv: ID3D11ShaderResourceView,
    d2d_ctx: ID2D1DeviceContext,
}

pub struct GlassRenderer {
    hwnd: HWND,
    shaders: ShaderBytecode,
    d3d_device: ID3D11Device,
    d3d_ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps_blur: ID3D11PixelShader,
    ps_glass: ID3D11PixelShader,
    cb_glass: ID3D11Buffer,
    cb_blur: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
    dcomp_target: IDCompositionTarget,
    dcomp_visual: IDCompositionVisual,
    d2d_device: ID2D1Device,
    dwrite_factory: IDWriteFactory,
    font_title: IDWriteTextFormat,
    font_body: IDWriteTextFormat,
    font_small: IDWriteTextFormat,
    font_center_small: IDWriteTextFormat,
    surface: Option<GpuSurface>,
    backdrop_tex: Option<ID3D11Texture2D>,
    backdrop_srv: Option<ID3D11ShaderResourceView>,
    pub hit_boxes: Vec<HitBox>,
    pub content_rect: UiRect,
    pub last_max_scroll: f32,
    pub last_settings_max_scroll: f32,
}

impl GlassRenderer {
    pub fn new(hwnd: HWND) -> windows::core::Result<Self> {
        let shaders = compile_all_shaders()?;

        unsafe {
            let mut device = None;
            let mut ctx = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
            let d3d_device = device.unwrap();
            let d3d_ctx = ctx.unwrap();

            let mut vs = None;
            d3d_device.CreateVertexShader(&shaders.vs, None, Some(&mut vs))?;
            let vs = vs.unwrap();

            let mut ps_blur = None;
            d3d_device.CreatePixelShader(&shaders.ps_blur, None, Some(&mut ps_blur))?;
            let ps_blur = ps_blur.unwrap();

            let mut ps_glass = None;
            d3d_device.CreatePixelShader(&shaders.ps_glass, None, Some(&mut ps_glass))?;
            let ps_glass = ps_glass.unwrap();

            let cb_glass = create_dynamic_cb(&d3d_device, std::mem::size_of::<GlassParams>() as u32)?;
            let cb_blur = create_dynamic_cb(&d3d_device, std::mem::size_of::<BlurParams>() as u32)?;

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            d3d_device.CreateSamplerState(&samp_desc, Some(&mut sampler))?;
            let sampler = sampler.unwrap();

            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let dxgi_factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;

            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let font_title = create_text_format(
                &dwrite_factory,
                15.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            )?;
            let font_body = create_text_format(
                &dwrite_factory,
                13.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            )?;
            let font_small = create_text_format(
                &dwrite_factory,
                11.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            )?;
            let font_center_small = create_text_format(
                &dwrite_factory,
                11.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                true,
            )?;

            Ok(Self {
                hwnd,
                shaders,
                d3d_device,
                d3d_ctx,
                vs,
                ps_blur,
                ps_glass,
                cb_glass,
                cb_blur,
                sampler,
                dxgi_factory,
                dcomp_device,
                dcomp_target,
                dcomp_visual,
                d2d_device,
                dwrite_factory,
                font_title,
                font_body,
                font_small,
                font_center_small,
                surface: None,
                backdrop_tex: None,
                backdrop_srv: None,
                hit_boxes: Vec::new(),
                content_rect: UiRect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                },
                last_max_scroll: 0.0,
                last_settings_max_scroll: 0.0,
            })
        }
    }

    pub fn set_backdrop(&mut self, capture: &BackdropCapture) -> windows::core::Result<()> {
        let (tex, srv) = crate::backdrop::upload_backdrop_srv(&self.d3d_device, capture)?;
        self.backdrop_tex = Some(tex);
        self.backdrop_srv = Some(srv);
        Ok(())
    }

    /// Drops heavy swapchain, render targets, and backdrop textures when hidden so idle GPU=0% and RAM stays minimal.
    pub fn suspend_gpu(&mut self, icon_cache: &mut IconCache) {
        icon_cache.clear();
        self.backdrop_srv = None;
        self.backdrop_tex = None;
        if self.surface.is_some() {
            unsafe {
                let _ = self.dcomp_visual.SetContent(None);
                let _ = self.dcomp_device.Commit();
            }
            self.surface = None;
        }
    }

    fn ensure_surface(&mut self, width_px: u32, height_px: u32) -> windows::core::Result<()> {
        if let Some(ref s) = self.surface {
            if s.width_px == width_px && s.height_px == height_px {
                return Ok(());
            }
        }

        // Release old surface first
        unsafe {
            let _ = self.dcomp_visual.SetContent(None);
            let _ = self.dcomp_device.Commit();
        }
        self.surface = None;

        let w = width_px.max(64);
        let h = height_px.max(64);

        unsafe {
            let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swapchain =
                self.dxgi_factory
                    .CreateSwapChainForComposition(&self.d3d_device, &swap_desc, None)?;
            let backbuffer: ID3D11Texture2D = swapchain.GetBuffer(0)?;
            let mut backbuffer_rtv = None;
            self.d3d_device
                .CreateRenderTargetView(&backbuffer, None, Some(&mut backbuffer_rtv))?;
            let backbuffer_rtv = backbuffer_rtv.unwrap();

            let bw = (w / 2).max(1);
            let bh = (h / 2).max(1);
            let (blur_temp_tex, blur_temp_rtv, blur_temp_srv) =
                create_rt_texture(&self.d3d_device, bw, bh)?;
            let (blur_out_tex, blur_out_rtv, blur_out_srv) =
                create_rt_texture(&self.d3d_device, bw, bh)?;

            let d2d_ctx = self
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;

            self.dcomp_visual.SetContent(&swapchain)?;
            self.dcomp_device.Commit()?;

            self.surface = Some(GpuSurface {
                width_px: w,
                height_px: h,
                swapchain,
                backbuffer_rtv,
                blur_temp_tex,
                blur_temp_rtv,
                blur_temp_srv,
                blur_out_tex,
                blur_out_rtv,
                blur_out_srv,
                d2d_ctx,
            });
        }
        Ok(())
    }

    pub fn render(
        &mut self,
        width_px: u32,
        height_px: u32,
        dpi_scale: f32,
        state: &UiFrameState<'_>,
        icon_cache: &mut IconCache,
    ) -> windows::core::Result<()> {
        let _ = &self.shaders;
        self.ensure_surface(width_px, height_px)?;

        let is_dark = state.config.effective_is_dark();
        let w_dip = width_px as f32 / dpi_scale;
        let h_dip = height_px as f32 / dpi_scale;

        self.hit_boxes.clear();

        unsafe {
            let surf = self.surface.as_ref().unwrap();
            let ctx = &self.d3d_ctx;

            let bw = (width_px / 2).max(1);
            let bh = (height_px / 2).max(1);
            let vp_blur = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: bw as f32,
                Height: bh as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width_px as f32,
                Height: height_px as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            ctx.RSSetViewports(Some(&[vp_blur]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));

            // Pass 1: Two-stage separable Gaussian blur on half-res backdrop texture (-75% VRAM/bandwidth)
            if let Some(ref raw_srv) = self.backdrop_srv {
                let blur_scale = (state.config.glass.blur_px * dpi_scale) / 11.0;
                // Horizontal pass: raw -> blur_temp
                update_cb(
                    ctx,
                    &self.cb_blur,
                    &BlurParams {
                        texel_size: [1.0 / bw as f32, 1.0 / bh as f32],
                        blur_dir: [1.0, 0.0],
                        blur_scale,
                        _pad: [0.0; 3],
                    },
                );
                ctx.OMSetRenderTargets(Some(&[Some(surf.blur_temp_rtv.clone())]), None);
                ctx.PSSetShader(&self.ps_blur, None);
                ctx.PSSetConstantBuffers(1, Some(&[Some(self.cb_blur.clone())]));
                ctx.PSSetShaderResources(0, Some(&[Some(raw_srv.clone())]));
                ctx.Draw(3, 0);

                // Vertical pass: blur_temp -> blur_out
                update_cb(
                    ctx,
                    &self.cb_blur,
                    &BlurParams {
                        texel_size: [1.0 / bw as f32, 1.0 / bh as f32],
                        blur_dir: [0.0, 1.0],
                        blur_scale,
                        _pad: [0.0; 3],
                    },
                );
                ctx.OMSetRenderTargets(Some(&[Some(surf.blur_out_rtv.clone())]), None);
                ctx.PSSetShaderResources(0, Some(&[Some(surf.blur_temp_srv.clone())]));
                ctx.Draw(3, 0);
            } else {
                let clear = if is_dark {
                    [0.08, 0.10, 0.14, 1.0]
                } else {
                    [0.85, 0.90, 0.96, 1.0]
                };
                ctx.ClearRenderTargetView(&surf.blur_out_rtv, &clear);
            }

            // Pass 2: Liquid Glass fragment shader -> full-res swapchain backbuffer
            ctx.RSSetViewports(Some(&[vp]));
            ctx.ClearRenderTargetView(&surf.backbuffer_rtv, &[0.0, 0.0, 0.0, 0.0]);
            ctx.OMSetRenderTargets(Some(&[Some(surf.backbuffer_rtv.clone())]), None);

            update_cb(
                ctx,
                &self.cb_glass,
                &GlassParams {
                    resolution: [width_px as f32, height_px as f32],
                    mouse: [state.mouse_dip.0 * dpi_scale, state.mouse_dip.1 * dpi_scale],
                    corner_radius: state.config.glass.corner_radius * dpi_scale,
                    refraction: state.config.glass.refraction,
                    aberration: state.config.glass.chromatic_aberration,
                    blur_px: state.config.glass.blur_px,
                    slide_offset_px: state.slide_offset_px,
                    is_dark: if is_dark { 1.0 } else { 0.0 },
                    dpi_scale,
                    shadow_margin: SHADOW_MARGIN * dpi_scale,
                },
            );
            ctx.PSSetShader(&self.ps_glass, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb_glass.clone())]));
            let srvs = [
                self.backdrop_srv.clone(),
                Some(surf.blur_out_srv.clone()),
            ];
            ctx.PSSetShaderResources(0, Some(&srvs));
            ctx.Draw(3, 0);

            // Unbind shader resources & RTV before Direct2D draws onto backbuffer
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.OMSetRenderTargets(None, None);

            let backbuffer: IDXGISurface = surf.swapchain.GetBuffer(0)?;
            let d2d_ctx = surf.d2d_ctx.clone();
            let swapchain = surf.swapchain.clone();

            // Pass 3: Direct2D + DirectWrite UI overlay
            let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * dpi_scale,
                dpiY: 96.0 * dpi_scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let d2d_target_bmp: ID2D1Bitmap1 =
                d2d_ctx.CreateBitmapFromDxgiSurface(&backbuffer, Some(&bmp_props))?;
            let target_img: ID2D1Image = d2d_target_bmp.cast()?;
            d2d_ctx.SetTarget(&target_img);
            d2d_ctx.SetDpi(96.0 * dpi_scale, 96.0 * dpi_scale);

            let rt: ID2D1RenderTarget = d2d_ctx.cast()?;
            d2d_ctx.BeginDraw();
            self.draw_ui(&rt, w_dip, h_dip, state, icon_cache, is_dark)?;
            d2d_ctx.EndDraw(None, None)?;
            d2d_ctx.SetTarget(None);

            let _ = swapchain.Present(1, DXGI_PRESENT(0));
        }

        Ok(())
    }

    unsafe fn draw_ui(
        &mut self,
        ctx: &ID2D1RenderTarget,
        w_dip: f32,
        h_dip: f32,
        state: &UiFrameState<'_>,
        icon_cache: &mut IconCache,
        is_dark: bool,
    ) -> windows::core::Result<()> {
        let pal = Palette::for_theme(is_dark);
        let brush_text = ctx.CreateSolidColorBrush(&pal.text_primary, None)?;
        let brush_muted = ctx.CreateSolidColorBrush(&pal.text_muted, None)?;
        let brush_accent = ctx.CreateSolidColorBrush(&pal.accent, None)?;
        let brush_pill = ctx.CreateSolidColorBrush(&pal.pill_bg, None)?;
        let brush_pill_hover = ctx.CreateSolidColorBrush(&pal.pill_hover, None)?;
        let brush_pill_active = ctx.CreateSolidColorBrush(&pal.pill_active, None)?;
        let brush_border = ctx.CreateSolidColorBrush(&pal.border_subtle, None)?;
        let brush_accent_border = ctx.CreateSolidColorBrush(&pal.accent_border, None)?;
        let brush_danger = ctx.CreateSolidColorBrush(&pal.danger, None)?;

        let pad = 16.0;
        let card = UiRect {
            x: SHADOW_MARGIN,
            y: SHADOW_MARGIN,
            w: (w_dip - SHADOW_MARGIN * 2.0).max(120.0),
            h: (h_dip - SHADOW_MARGIN * 2.0).max(120.0),
        };
        let inner_x = card.x + pad;
        let inner_w = card.w - pad * 2.0;

        // Subtle vertical left-edge & horizontal top/bottom resize grip indicators
        let grip_rect = UiRect {
            x: card.x + 5.0,
            y: card.y + card.h * 0.5 - 19.0,
            w: 3.0,
            h: 38.0,
        };
        fill_round(ctx, grip_rect, 1.5, &brush_border, None);

        let top_grip_rect = UiRect {
            x: card.x + card.w * 0.5 - 19.0,
            y: card.y + 4.5,
            w: 38.0,
            h: 3.0,
        };
        fill_round(ctx, top_grip_rect, 1.5, &brush_border, None);

        let bottom_grip_rect = UiRect {
            x: card.x + card.w * 0.5 - 19.0,
            y: card.y + card.h - 7.5,
            w: 38.0,
            h: 3.0,
        };
        fill_round(ctx, bottom_grip_rect, 1.5, &brush_border, None);

        // 1. Unified Compact Top Bar (Tabs on left in Files mode; Back + Title in Settings mode)
        let header_y = card.y + 14.0;
        let header_h = 32.0;

        // Right header icon buttons: Pin, ViewMode, Settings
        let btn_size = 30.0;
        let btn_gap = 6.0;
        let settings_btn = UiRect {
            x: inner_x + inner_w - btn_size,
            y: header_y + 1.0,
            w: btn_size,
            h: btn_size,
        };
        let view_btn = UiRect {
            x: settings_btn.x - btn_size - btn_gap,
            y: header_y + 1.0,
            w: btn_size,
            h: btn_size,
        };
        let pin_btn = UiRect {
            x: view_btn.x - btn_size - btn_gap,
            y: header_y + 1.0,
            w: btn_size,
            h: btn_size,
        };

        // Pin button
        let pin_active = state.config.pinned;
        let pin_bg = if pin_active {
            &brush_pill_active
        } else if state.hovered_header_btn == Some(0) {
            &brush_pill_hover
        } else {
            &brush_pill
        };
        fill_round(
            ctx,
            pin_btn,
            10.0,
            pin_bg,
            Some((if pin_active { &brush_accent_border } else { &brush_border }, 1.0)),
        );
        draw_pin_icon(
            ctx,
            pin_btn,
            if pin_active { &brush_accent } else { &brush_text },
        );
        self.hit_boxes.push(HitBox {
            rect: pin_btn,
            action: HitAction::TogglePin,
        });

        // View mode toggle
        let view_bg = if state.hovered_header_btn == Some(1) {
            &brush_pill_hover
        } else {
            &brush_pill
        };
        fill_round(ctx, view_btn, 10.0, view_bg, Some((&brush_border, 1.0)));
        draw_view_icon(ctx, view_btn, state.config.view_mode, &brush_text);
        self.hit_boxes.push(HitBox {
            rect: view_btn,
            action: HitAction::ToggleViewMode,
        });

        // Settings tune button
        let set_bg = if state.settings_open {
            &brush_pill_active
        } else if state.hovered_header_btn == Some(2) {
            &brush_pill_hover
        } else {
            &brush_pill
        };
        fill_round(
            ctx,
            settings_btn,
            10.0,
            set_bg,
            Some((
                if state.settings_open {
                    &brush_accent_border
                } else {
                    &brush_border
                },
                1.0,
            )),
        );
        draw_tune_icon(
            ctx,
            settings_btn,
            if state.settings_open {
                &brush_accent
            } else {
                &brush_text
            },
        );
        self.hit_boxes.push(HitBox {
            rect: settings_btn,
            action: HitAction::ToggleSettings,
        });

        if state.settings_open {
            let back_rect = UiRect {
                x: inner_x,
                y: header_y + 1.0,
                w: 30.0,
                h: 30.0,
            };
            let bg = if back_rect.contains(state.mouse_dip.0, state.mouse_dip.1) {
                &brush_pill_hover
            } else {
                &brush_pill
            };
            fill_round(ctx, back_rect, 10.0, bg, Some((&brush_border, 1.0)));
            draw_back_arrow(ctx, back_rect, &brush_text);
            self.hit_boxes.push(HitBox {
                rect: back_rect,
                action: HitAction::HeaderBack,
            });
            let title_rect = UiRect {
                x: inner_x + 38.0,
                y: header_y,
                w: (pin_btn.x - (inner_x + 46.0)).max(60.0),
                h: header_h,
            };
            draw_text_single(ctx, &self.font_title, "设置", title_rect, &brush_text);

            let cursor_y = header_y + header_h + 12.0;
            self.draw_settings_view(
                ctx,
                inner_x,
                cursor_y,
                inner_w,
                card.y + card.h - 16.0 - cursor_y,
                state,
                &brush_text,
                &brush_muted,
                &brush_accent,
                &brush_pill,
                &brush_pill_hover,
                &brush_pill_active,
                &brush_border,
                &brush_accent_border,
                &brush_danger,
            )?;
            if let Some(toast) = state.status_toast {
                let toast_rect = UiRect {
                    x: inner_x + 16.0,
                    y: card.y + card.h - 44.0,
                    w: inner_w - 32.0,
                    h: 28.0,
                };
                fill_round(
                    ctx,
                    toast_rect,
                    14.0,
                    &brush_pill_active,
                    Some((&brush_accent_border, 1.0)),
                );
                draw_text_centered(ctx, &self.font_small, toast, toast_rect, &brush_text);
            }
            return Ok(());
        }

        // Left side of top bar in Files mode: Tab pills + '+' button
        let tab_h = 30.0;
        let mut tx = inner_x;
        if state.subpath_label.is_some() {
            let back_rect = UiRect {
                x: tx,
                y: header_y + 1.0,
                w: 30.0,
                h: 30.0,
            };
            let bg = if back_rect.contains(state.mouse_dip.0, state.mouse_dip.1) {
                &brush_pill_hover
            } else {
                &brush_pill
            };
            fill_round(ctx, back_rect, 10.0, bg, Some((&brush_border, 1.0)));
            draw_back_arrow(ctx, back_rect, &brush_text);
            self.hit_boxes.push(HitBox {
                rect: back_rect,
                action: HitAction::HeaderBack,
            });
            tx += 36.0;
        }

        let max_tab_right = pin_btn.x - 38.0;
        for (i, tab) in state.config.tabs.iter().enumerate() {
            let is_renaming_tab = state.renaming_tab == Some(i);
            let display_name = if is_renaming_tab {
                state.rename_buffer
            } else {
                tab.name.as_str()
            };
            let label_w = Self::measure_text_width_impl(
                &self.dwrite_factory,
                &self.font_small,
                display_name,
            )
            .clamp(36.0, 110.0);
            let pill_w = label_w + 20.0;
            if tx + pill_w > max_tab_right && i > 0 {
                break;
            }
            let rect = UiRect {
                x: tx,
                y: header_y + 1.0,
                w: pill_w,
                h: tab_h,
            };
            let is_active = i == state.config.active_tab_index;
            let is_hover = state.hovered_tab == Some(i);
            let bg = if is_active || is_renaming_tab {
                &brush_pill_active
            } else if is_hover {
                &brush_pill_hover
            } else {
                &brush_pill
            };
            let border = if is_active || is_renaming_tab {
                &brush_accent_border
            } else {
                &brush_border
            };
            fill_round(ctx, rect, 15.0, bg, Some((border, 1.0)));

            let text_rect = UiRect {
                x: rect.x + 8.0,
                y: rect.y,
                w: rect.w - 16.0,
                h: rect.h,
            };
            draw_text_centered(
                ctx,
                &self.font_small,
                display_name,
                text_rect,
                if is_active || is_renaming_tab {
                    &brush_text
                } else {
                    &brush_muted
                },
            );
            self.hit_boxes.push(HitBox {
                rect,
                action: HitAction::SelectTab(i),
            });
            tx += pill_w + 6.0;
        }

        // '+' Add tab button
        let add_tab_rect = UiRect {
            x: tx.min(pin_btn.x - 36.0),
            y: header_y + 1.0,
            w: 30.0,
            h: tab_h,
        };
        let add_bg = if add_tab_rect.contains(state.mouse_dip.0, state.mouse_dip.1) {
            &brush_pill_hover
        } else {
            &brush_pill
        };
        fill_round(ctx, add_tab_rect, 15.0, add_bg, Some((&brush_border, 1.0)));
        draw_text_centered(ctx, &self.font_body, "+", add_tab_rect, &brush_text);
        self.hit_boxes.push(HitBox {
            rect: add_tab_rect,
            action: HitAction::AddTabMenu,
        });

        let mut cursor_y = header_y + header_h + 10.0;

        // 3. Search Bar
        let search_rect = UiRect {
            x: inner_x,
            y: cursor_y,
            w: inner_w,
            h: 34.0,
        };
        let search_border = if state.search_focused {
            &brush_accent_border
        } else {
            &brush_border
        };
        fill_round(ctx, search_rect, 12.0, &brush_pill, Some((search_border, 1.0)));
        draw_search_icon(
            ctx,
            UiRect {
                x: search_rect.x + 10.0,
                y: search_rect.y + 8.0,
                w: 18.0,
                h: 18.0,
            },
            &brush_muted,
        );

        let clear_w = if state.search_query.is_empty() { 0.0 } else { 26.0 };
        let search_text_rect = UiRect {
            x: search_rect.x + 34.0,
            y: search_rect.y,
            w: (search_rect.w - 42.0 - clear_w).max(40.0),
            h: search_rect.h,
        };
        if state.search_query.is_empty() {
            let ph = if state.search_focused {
                "输入关键词筛选..."
            } else {
                "搜索当前标签文件... (Ctrl+F)"
            };
            draw_text_single(ctx, &self.font_small, ph, search_text_rect, &brush_muted);
        } else {
            draw_text_single(
                ctx,
                &self.font_body,
                state.search_query,
                search_text_rect,
                &brush_text,
            );
        }

        if state.search_focused {
            let text_w = if state.search_query.is_empty() {
                0.0
            } else {
                Self::measure_text_width_impl(
                    &self.dwrite_factory,
                    &self.font_body,
                    state.search_query,
                )
                .min(search_text_rect.w - 2.0)
            };
            let cx = search_text_rect.x + text_w + 1.5;
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx,
                    y: search_rect.y + 8.0,
                },
                D2D_POINT_2F {
                    x: cx,
                    y: search_rect.y + search_rect.h - 8.0,
                },
                &brush_accent,
                1.5,
                None,
            );
        }

        if !state.search_query.is_empty() {
            let clear_rect = UiRect {
                x: search_rect.x + search_rect.w - 28.0,
                y: search_rect.y + 5.0,
                w: 24.0,
                h: 24.0,
            };
            draw_text_centered(ctx, &self.font_body, "×", clear_rect, &brush_muted);
            self.hit_boxes.push(HitBox {
                rect: clear_rect,
                action: HitAction::ClearSearch,
            });
        }
        self.hit_boxes.push(HitBox {
            rect: search_rect,
            action: HitAction::FocusSearch,
        });

        cursor_y += 34.0 + 10.0;

        // 4. File Content Area (reserving sleek footer bar at bottom)
        let footer_h = 26.0;
        let content_h = (card.y + card.h - 14.0 - footer_h - 6.0 - cursor_y).max(60.0);
        let content_rect = UiRect {
            x: inner_x,
            y: cursor_y,
            w: inner_w,
            h: content_h,
        };
        self.content_rect = content_rect;

        // Clip file list/grid to content_rect
        ctx.PushAxisAlignedClip(&content_rect.to_d2d(), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        if state.items.is_empty() {
            let empty_msg = match state
                .config
                .tabs
                .get(state.config.active_tab_index)
                .map(|t| &t.kind)
            {
                Some(TabKind::Virtual { .. }) if state.search_query.is_empty() => {
                    "盒子还是空的\n拖入文件或文件夹，或按 Ctrl+V 粘贴截图"
                }
                _ if !state.search_query.is_empty() => "没有匹配的文件",
                _ => "此文件夹为空\n拖入文件将移动到这里，或按 Ctrl+V 粘贴截图",
            };
            let msg_rect = UiRect {
                x: content_rect.x + 16.0,
                y: content_rect.y + content_rect.h * 0.36,
                w: content_rect.w - 32.0,
                h: 64.0,
            };
            draw_text_wrapped_center(ctx, &self.font_center_small, empty_msg, msg_rect, &brush_muted);
            self.last_max_scroll = 0.0;
        } else {
            match state.config.view_mode {
                ViewMode::Grid => {
                    let icon_sz = state.config.icon_size;
                    let min_cell_w = icon_sz + 36.0;
                    let cols = ((content_rect.w - 8.0) / min_cell_w).floor().max(2.0) as usize;
                    let gap = 6.0;
                    let cell_w = ((content_rect.w - 8.0) - gap * (cols as f32 - 1.0)) / cols as f32;
                    let cell_h = icon_sz + 46.0;

                    let rows = (state.items.len() + cols - 1) / cols;
                    let total_h = rows as f32 * (cell_h + gap);
                    self.last_max_scroll = (total_h - content_rect.h).max(0.0);

                    for (idx, item) in state.items.iter().enumerate() {
                        let r = idx / cols;
                        let c = idx % cols;
                        let x = content_rect.x + c as f32 * (cell_w + gap);
                        let y = content_rect.y + r as f32 * (cell_h + gap) - state.scroll_offset;

                        if y + cell_h < content_rect.y || y > content_rect.y + content_rect.h {
                            continue;
                        }

                        let cell_rect = UiRect {
                            x,
                            y,
                            w: cell_w,
                            h: cell_h,
                        };
                        let is_selected = state.selected_index == Some(idx);
                        let is_hovered = state.hovered_index == Some(idx);
                        if is_selected {
                            fill_round(
                                ctx,
                                cell_rect,
                                12.0,
                                &brush_pill_active,
                                Some((&brush_accent_border, 1.2)),
                            );
                        } else if is_hovered {
                            fill_round(
                                ctx,
                                cell_rect,
                                12.0,
                                &brush_pill_hover,
                                Some((&brush_border, 1.0)),
                            );
                        }

                        let icon_rect = UiRect {
                            x: x + (cell_w - icon_sz) * 0.5,
                            y: y + 8.0,
                            w: icon_sz,
                            h: icon_sz,
                        };
                        if let Some(bmp) =
                            icon_cache.get_bitmap(ctx, &item.path, item.is_dir, item.exists)
                        {
                            ctx.DrawBitmap(
                                &bmp,
                                Some(&icon_rect.to_d2d()),
                                if item.exists { 1.0 } else { 0.45 },
                                windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                None,
                            );
                        }

                        let label_rect = UiRect {
                            x: x + 4.0,
                            y: y + icon_sz + 11.0,
                            w: cell_w - 8.0,
                            h: 32.0,
                        };
                        if state.renaming_index == Some(idx) {
                            fill_round(
                                ctx,
                                label_rect,
                                6.0,
                                &brush_pill_active,
                                Some((&brush_accent_border, 1.0)),
                            );
                            draw_text_centered(
                                ctx,
                                &self.font_small,
                                state.rename_buffer,
                                label_rect,
                                &brush_text,
                            );
                        } else {
                            draw_text_wrapped_center(
                                ctx,
                                &self.font_center_small,
                                &item.name,
                                label_rect,
                                if item.exists { &brush_text } else { &brush_muted },
                            );
                        }

                        self.hit_boxes.push(HitBox {
                            rect: cell_rect,
                            action: HitAction::FileItem(idx),
                        });
                    }
                }
                ViewMode::List => {
                    let row_h = (state.config.icon_size * 0.64).clamp(32.0, 52.0);
                    let gap = 4.0;
                    let total_h = state.items.len() as f32 * (row_h + gap);
                    self.last_max_scroll = (total_h - content_rect.h).max(0.0);

                    for (idx, item) in state.items.iter().enumerate() {
                        let y = content_rect.y + idx as f32 * (row_h + gap) - state.scroll_offset;
                        if y + row_h < content_rect.y || y > content_rect.y + content_rect.h {
                            continue;
                        }
                        let row_rect = UiRect {
                            x: content_rect.x,
                            y,
                            w: content_rect.w - 8.0,
                            h: row_h,
                        };
                        let is_selected = state.selected_index == Some(idx);
                        let is_hovered = state.hovered_index == Some(idx);
                        if is_selected {
                            fill_round(
                                ctx,
                                row_rect,
                                10.0,
                                &brush_pill_active,
                                Some((&brush_accent_border, 1.2)),
                            );
                        } else if is_hovered {
                            fill_round(
                                ctx,
                                row_rect,
                                10.0,
                                &brush_pill_hover,
                                Some((&brush_border, 1.0)),
                            );
                        }

                        let icon_sz = row_h - 10.0;
                        let icon_rect = UiRect {
                            x: row_rect.x + 8.0,
                            y: row_rect.y + 5.0,
                            w: icon_sz,
                            h: icon_sz,
                        };
                        if let Some(bmp) =
                            icon_cache.get_bitmap(ctx, &item.path, item.is_dir, item.exists)
                        {
                            ctx.DrawBitmap(
                                &bmp,
                                Some(&icon_rect.to_d2d()),
                                if item.exists { 1.0 } else { 0.45 },
                                windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                None,
                            );
                        }

                        let size_w = 68.0;
                        let name_rect = UiRect {
                            x: icon_rect.x + icon_sz + 10.0,
                            y: row_rect.y,
                            w: (row_rect.w - icon_sz - size_w - 24.0).max(40.0),
                            h: row_rect.h,
                        };
                        if state.renaming_index == Some(idx) {
                            fill_round(
                                ctx,
                                name_rect,
                                6.0,
                                &brush_pill_active,
                                Some((&brush_accent_border, 1.0)),
                            );
                            draw_text_single(
                                ctx,
                                &self.font_body,
                                state.rename_buffer,
                                name_rect,
                                &brush_text,
                            );
                        } else {
                            draw_text_single(
                                ctx,
                                &self.font_body,
                                &item.name,
                                name_rect,
                                if item.exists { &brush_text } else { &brush_muted },
                            );
                        }

                        let size_rect = UiRect {
                            x: row_rect.x + row_rect.w - size_w - 8.0,
                            y: row_rect.y,
                            w: size_w,
                            h: row_rect.h,
                        };
                        draw_text_right(
                            ctx,
                            &self.font_small,
                            &item.formatted_size(),
                            size_rect,
                            &brush_muted,
                        );

                        self.hit_boxes.push(HitBox {
                            rect: row_rect,
                            action: HitAction::FileItem(idx),
                        });
                    }
                }
            }

            // Thin glass scrollbar
            if self.last_max_scroll > 1.0 {
                let ratio = (content_rect.h / (content_rect.h + self.last_max_scroll)).clamp(0.12, 1.0);
                let thumb_h = (content_rect.h * ratio).max(26.0);
                let scroll_t = (state.scroll_offset / self.last_max_scroll).clamp(0.0, 1.0);
                let thumb_y = content_rect.y + scroll_t * (content_rect.h - thumb_h);
                let sb_rect = UiRect {
                    x: content_rect.x + content_rect.w - 4.0,
                    y: thumb_y,
                    w: 3.5,
                    h: thumb_h,
                };
                fill_round(ctx, sb_rect, 2.0, &brush_border, None);
            }
        }

        ctx.PopAxisAlignedClip();

        self.hit_boxes.push(HitBox {
            rect: content_rect,
            action: HitAction::FileAreaBackground,
        });

        // 5. Sleek Minimal Footer Bar
        let footer_y = card.y + card.h - 12.0 - footer_h;
        let count_str = if state.items.is_empty() {
            "空".to_string()
        } else {
            format!("{} 项", state.items.len())
        };
        draw_text_single(
            ctx,
            &self.font_small,
            &count_str,
            UiRect {
                x: inner_x + 2.0,
                y: footer_y,
                w: 80.0,
                h: footer_h,
            },
            &brush_muted,
        );

        let open_btn = UiRect {
            x: inner_x + inner_w - 64.0,
            y: footer_y + 1.0,
            w: 64.0,
            h: 24.0,
        };
        fill_round(
            ctx,
            open_btn,
            10.0,
            if open_btn.contains(state.mouse_dip.0, state.mouse_dip.1) {
                &brush_pill_hover
            } else {
                &brush_pill
            },
            Some((&brush_border, 0.8)),
        );
        draw_text_centered(ctx, &self.font_small, "打开目录", open_btn, &brush_muted);
        self.hit_boxes.push(HitBox {
            rect: open_btn,
            action: HitAction::OpenCurrentFolder,
        });

        let change_btn = UiRect {
            x: open_btn.x - 70.0,
            y: footer_y + 1.0,
            w: 64.0,
            h: 24.0,
        };
        fill_round(
            ctx,
            change_btn,
            10.0,
            if change_btn.contains(state.mouse_dip.0, state.mouse_dip.1) {
                &brush_pill_hover
            } else {
                &brush_pill
            },
            Some((&brush_border, 0.8)),
        );
        draw_text_centered(ctx, &self.font_small, "更改目录", change_btn, &brush_muted);
        self.hit_boxes.push(HitBox {
            rect: change_btn,
            action: HitAction::ChangeCurrentFolder,
        });

        // Subtle status toast above footer if present
        if let Some(toast) = state.status_toast {
            let toast_rect = UiRect {
                x: inner_x + 16.0,
                y: footer_y - 34.0,
                w: inner_w - 32.0,
                h: 28.0,
            };
            fill_round(
                ctx,
                toast_rect,
                14.0,
                &brush_pill_active,
                Some((&brush_accent_border, 1.0)),
            );
            draw_text_centered(ctx, &self.font_small, toast, toast_rect, &brush_text);
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_settings_view(
        &mut self,
        ctx: &ID2D1RenderTarget,
        x: f32,
        start_y: f32,
        w: f32,
        avail_h: f32,
        state: &UiFrameState<'_>,
        brush_text: &ID2D1SolidColorBrush,
        brush_muted: &ID2D1SolidColorBrush,
        brush_accent: &ID2D1SolidColorBrush,
        brush_pill: &ID2D1SolidColorBrush,
        brush_pill_hover: &ID2D1SolidColorBrush,
        brush_pill_active: &ID2D1SolidColorBrush,
        brush_border: &ID2D1SolidColorBrush,
        brush_accent_border: &ID2D1SolidColorBrush,
        brush_danger: &ID2D1SolidColorBrush,
    ) -> windows::core::Result<()> {
        let clip_rect = UiRect {
            x: x - 2.0,
            y: start_y,
            w: w + 4.0,
            h: avail_h.max(40.0),
        };
        ctx.PushAxisAlignedClip(
            &clip_rect.to_d2d(),
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );

        let mut y = start_y - state.settings_scroll;

        // Section 1: Hotkey (Double Ctrl + Custom Record)
        let hk_label = format!("全局唤出热键（当前: {}）", format_hotkey(&state.config.hotkey));
        draw_text_single(
            ctx,
            &self.font_small,
            &hk_label,
            UiRect { x, y, w, h: 20.0 },
            brush_muted,
        );
        y += 24.0;

        let hk_pill_w = (w - 6.0) / 2.0;
        let is_dbl_ctrl = state.config.hotkey.mode == HotkeyMode::DoubleCtrl;

        let dbl_rect = UiRect {
            x,
            y,
            w: hk_pill_w,
            h: 32.0,
        };
        let dbl_bg = if is_dbl_ctrl {
            brush_pill_active
        } else if dbl_rect.contains(state.mouse_dip.0, state.mouse_dip.1) {
            brush_pill_hover
        } else {
            brush_pill
        };
        fill_round(
            ctx,
            dbl_rect,
            10.0,
            dbl_bg,
            Some((if is_dbl_ctrl { brush_accent_border } else { brush_border }, 1.0)),
        );
        draw_text_centered(ctx, &self.font_small, "双击 Ctrl（默认）", dbl_rect, brush_text);
        push_clipped_hit(
            &mut self.hit_boxes,
            clip_rect,
            dbl_rect,
            HitAction::PresetHotkeyDoubleCtrl,
        );

        let rec_rect = UiRect {
            x: x + hk_pill_w + 6.0,
            y,
            w: hk_pill_w,
            h: 32.0,
        };
        let is_custom = !is_dbl_ctrl;
        let rec_label = if state.recording_hotkey {
            "请按下按键... (Esc 取消)"
        } else if is_custom {
            "重新录制自定义"
        } else {
            "自定义快捷键"
        };
        let rec_bg = if state.recording_hotkey || is_custom {
            brush_pill_active
        } else if rec_rect.contains(state.mouse_dip.0, state.mouse_dip.1) {
            brush_pill_hover
        } else {
            brush_pill
        };
        fill_round(
            ctx,
            rec_rect,
            10.0,
            rec_bg,
            Some((
                if state.recording_hotkey || is_custom {
                    brush_accent_border
                } else {
                    brush_border
                },
                1.0,
            )),
        );
        draw_text_centered(ctx, &self.font_small, rec_label, rec_rect, brush_text);
        push_clipped_hit(
            &mut self.hit_boxes,
            clip_rect,
            rec_rect,
            HitAction::RecordCustomHotkey,
        );
        y += 38.0;

        if let Some(err) = state.hotkey_error {
            draw_text_single(
                ctx,
                &self.font_small,
                err,
                UiRect { x, y, w, h: 18.0 },
                brush_danger,
            );
            y += 20.0;
        } else {
            y += 4.0;
        }

        // Section 2: Glass Theme
        draw_text_single(
            ctx,
            &self.font_small,
            "液态玻璃主题",
            UiRect { x, y, w, h: 20.0 },
            brush_muted,
        );
        y += 24.0;

        let pill_w = (w - 12.0) / 3.0;
        let themes = [
            ("跟随系统", GlassTheme::System),
            ("清透冰晶", GlassTheme::Light),
            ("深邃暗玻璃", GlassTheme::Dark),
        ];
        for (i, (label, theme)) in themes.into_iter().enumerate() {
            let r = UiRect {
                x: x + i as f32 * (pill_w + 6.0),
                y,
                w: pill_w,
                h: 30.0,
            };
            let active = state.config.glass.theme == theme;
            let bg = if active {
                brush_pill_active
            } else if r.contains(state.mouse_dip.0, state.mouse_dip.1) {
                brush_pill_hover
            } else {
                brush_pill
            };
            fill_round(
                ctx,
                r,
                10.0,
                bg,
                Some((if active { brush_accent_border } else { brush_border }, 1.0)),
            );
            draw_text_centered(ctx, &self.font_small, label, r, brush_text);
            push_clipped_hit(&mut self.hit_boxes, clip_rect, r, HitAction::SetTheme(theme));
        }
        y += 40.0;

        // Section 3: Real-time Liquid Glass Shader Sliders (Width & height adjusted by dragging edges)
        draw_text_single(
            ctx,
            &self.font_small,
            "液态玻璃调参（左/上/下边缘可拖拽调宽高）",
            UiRect { x, y, w, h: 20.0 },
            brush_muted,
        );
        y += 24.0;

        let g = &state.config.glass;
        let sliders: [(&str, String, f32, fn(UiRect) -> HitAction); 4] = [
            (
                "模糊强度",
                format!("{:.0} px", g.blur_px),
                g.blur_px / 40.0,
                HitAction::SliderBlur,
            ),
            (
                "边缘折射",
                format!("{:.0}%", g.refraction * 100.0),
                g.refraction,
                HitAction::SliderRefraction,
            ),
            (
                "RGB 色散",
                format!("{:.0}%", g.chromatic_aberration * 100.0),
                g.chromatic_aberration,
                HitAction::SliderAberration,
            ),
            (
                "卡片圆角",
                format!("{:.0} px", g.corner_radius),
                (g.corner_radius - 8.0) / 28.0,
                HitAction::SliderRadius,
            ),
        ];

        for (label, val_str, norm, action_fn) in sliders {
            draw_text_single(
                ctx,
                &self.font_small,
                label,
                UiRect {
                    x,
                    y,
                    w: w * 0.6,
                    h: 18.0,
                },
                brush_text,
            );
            draw_text_right(
                ctx,
                &self.font_small,
                &val_str,
                UiRect {
                    x: x + w * 0.5,
                    y,
                    w: w * 0.5,
                    h: 18.0,
                },
                brush_muted,
            );
            y += 20.0;

            let track_hit = UiRect {
                x,
                y: y - 4.0,
                w,
                h: 22.0,
            };
            let track_vis = UiRect {
                x,
                y: y + 4.0,
                w,
                h: 6.0,
            };
            fill_round(ctx, track_vis, 3.0, brush_pill, Some((brush_border, 0.8)));

            let t = norm.clamp(0.0, 1.0);
            let fill_w = (w * t).max(6.0);
            fill_round(
                ctx,
                UiRect {
                    x,
                    y: y + 4.0,
                    w: fill_w,
                    h: 6.0,
                },
                3.0,
                brush_accent,
                None,
            );

            let knob_x = x + t * (w - 14.0);
            let knob = UiRect {
                x: knob_x,
                y,
                w: 14.0,
                h: 14.0,
            };
            fill_round(
                ctx,
                knob,
                7.0,
                brush_text,
                Some((brush_accent_border, 1.5)),
            );

            push_clipped_hit(&mut self.hit_boxes, clip_rect, track_hit, action_fn(track_hit));
            y += 26.0;
        }

        y += 6.0;

        // Section 4: Autostart & Tab Management
        let auto_on = is_autostart_enabled();
        let auto_row = UiRect { x, y, w, h: 34.0 };
        fill_round(
            ctx,
            auto_row,
            10.0,
            if auto_row.contains(state.mouse_dip.0, state.mouse_dip.1) {
                brush_pill_hover
            } else {
                brush_pill
            },
            Some((brush_border, 1.0)),
        );
        draw_text_single(
            ctx,
            &self.font_body,
            "开机自动启动（托盘低内存常驻）",
            UiRect {
                x: x + 12.0,
                y,
                w: w - 70.0,
                h: 34.0,
            },
            brush_text,
        );
        let sw_rect = UiRect {
            x: x + w - 50.0,
            y: y + 7.0,
            w: 38.0,
            h: 20.0,
        };
        fill_round(
            ctx,
            sw_rect,
            10.0,
            if auto_on { brush_accent } else { brush_pill_active },
            Some((brush_border, 1.0)),
        );
        let dot = UiRect {
            x: if auto_on {
                sw_rect.x + 20.0
            } else {
                sw_rect.x + 2.0
            },
            y: sw_rect.y + 2.0,
            w: 16.0,
            h: 16.0,
        };
        fill_round(ctx, dot, 8.0, brush_text, None);
        push_clipped_hit(
            &mut self.hit_boxes,
            clip_rect,
            auto_row,
            HitAction::ToggleAutostart,
        );
        y += 42.0;

        // Linked folder for current tab
        draw_text_single(
            ctx,
            &self.font_small,
            "当前抽屉关联文件夹（拖入即移动至此）",
            UiRect { x, y, w, h: 20.0 },
            brush_muted,
        );
        y += 22.0;

        let cur_folder = match state
            .config
            .tabs
            .get(state.config.active_tab_index)
            .map(|t| &t.kind)
        {
            Some(TabKind::RealFolder { path }) => path.as_str(),
            _ => "未关联",
        };
        let folder_row = UiRect { x, y, w, h: 34.0 };
        fill_round(
            ctx,
            folder_row,
            10.0,
            if folder_row.contains(state.mouse_dip.0, state.mouse_dip.1) {
                brush_pill_hover
            } else {
                brush_pill
            },
            Some((brush_border, 1.0)),
        );
        draw_text_single(
            ctx,
            &self.font_small,
            cur_folder,
            UiRect {
                x: x + 12.0,
                y,
                w: (w - 64.0).max(40.0),
                h: 34.0,
            },
            brush_text,
        );
        draw_text_right(
            ctx,
            &self.font_small,
            "更改",
            UiRect {
                x: x + w - 48.0,
                y,
                w: 36.0,
                h: 34.0,
            },
            brush_accent,
        );
        push_clipped_hit(
            &mut self.hit_boxes,
            clip_rect,
            folder_row,
            HitAction::ChangeCurrentFolder,
        );
        y += 42.0;

        let btn_folder = UiRect {
            x,
            y,
            w,
            h: 32.0,
        };
        fill_round(
            ctx,
            btn_folder,
            10.0,
            if btn_folder.contains(state.mouse_dip.0, state.mouse_dip.1) {
                brush_pill_hover
            } else {
                brush_pill
            },
            Some((brush_border, 1.0)),
        );
        draw_text_centered(ctx, &self.font_small, "+ 链接新文件夹分组", btn_folder, brush_text);
        push_clipped_hit(
            &mut self.hit_boxes,
            clip_rect,
            btn_folder,
            HitAction::AddFolderTab,
        );
        y += 40.0;

        let reset_btn = UiRect {
            x,
            y,
            w,
            h: 28.0,
        };
        fill_round(
            ctx,
            reset_btn,
            10.0,
            if reset_btn.contains(state.mouse_dip.0, state.mouse_dip.1) {
                brush_pill_hover
            } else {
                brush_pill
            },
            Some((brush_border, 1.0)),
        );
        draw_text_centered(ctx, &self.font_small, "恢复默认玻璃效果参数", reset_btn, brush_muted);
        push_clipped_hit(
            &mut self.hit_boxes,
            clip_rect,
            reset_btn,
            HitAction::ResetGlassDefaults,
        );
        y += 32.0;

        let total_h = (y + state.settings_scroll) - start_y;
        self.last_settings_max_scroll = (total_h - clip_rect.h).max(0.0);

        if self.last_settings_max_scroll > 1.0 {
            let ratio = (clip_rect.h / (clip_rect.h + self.last_settings_max_scroll)).clamp(0.15, 1.0);
            let thumb_h = (clip_rect.h * ratio).max(24.0);
            let scroll_t = (state.settings_scroll / self.last_settings_max_scroll).clamp(0.0, 1.0);
            let thumb_y = clip_rect.y + scroll_t * (clip_rect.h - thumb_h);
            let sb_rect = UiRect {
                x: x + w - 2.0,
                y: thumb_y,
                w: 3.0,
                h: thumb_h,
            };
            fill_round(ctx, sb_rect, 1.5, brush_border, None);
        }

        ctx.PopAxisAlignedClip();

        Ok(())
    }

    fn measure_text_width_impl(factory: &IDWriteFactory, fmt: &IDWriteTextFormat, text: &str) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = factory.CreateTextLayout(&wide, fmt, 2000.0, 40.0) {
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.widthIncludingTrailingWhitespace;
                }
            }
        }
        (text.len() as f32) * 7.5
    }
}

fn push_clipped_hit(
    hit_boxes: &mut Vec<HitBox>,
    clip: UiRect,
    rect: UiRect,
    action: HitAction,
) {
    let y0 = rect.y.max(clip.y);
    let y1 = (rect.y + rect.h).min(clip.y + clip.h);
    if y1 > y0 {
        hit_boxes.push(HitBox {
            rect: UiRect {
                x: rect.x,
                y: y0,
                w: rect.w,
                h: y1 - y0,
            },
            action,
        });
    }
}

struct Palette {
    text_primary: D2D1_COLOR_F,
    text_muted: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    pill_bg: D2D1_COLOR_F,
    pill_hover: D2D1_COLOR_F,
    pill_active: D2D1_COLOR_F,
    border_subtle: D2D1_COLOR_F,
    accent_border: D2D1_COLOR_F,
    danger: D2D1_COLOR_F,
}

impl Palette {
    fn for_theme(is_dark: bool) -> Self {
        if is_dark {
            Self {
                text_primary: rgba(0.96, 0.98, 1.0, 0.96),
                text_muted: rgba(0.76, 0.82, 0.90, 0.72),
                accent: rgba(0.35, 0.78, 1.0, 0.95),
                pill_bg: rgba(1.0, 1.0, 1.0, 0.08),
                pill_hover: rgba(1.0, 1.0, 1.0, 0.16),
                pill_active: rgba(0.35, 0.78, 1.0, 0.24),
                border_subtle: rgba(1.0, 1.0, 1.0, 0.18),
                accent_border: rgba(0.45, 0.84, 1.0, 0.65),
                danger: rgba(1.0, 0.45, 0.45, 0.95),
            }
        } else {
            Self {
                text_primary: rgba(0.08, 0.11, 0.16, 0.94),
                text_muted: rgba(0.22, 0.28, 0.38, 0.72),
                accent: rgba(0.04, 0.52, 0.95, 0.95),
                pill_bg: rgba(1.0, 1.0, 1.0, 0.34),
                pill_hover: rgba(1.0, 1.0, 1.0, 0.54),
                pill_active: rgba(0.16, 0.62, 1.0, 0.22),
                border_subtle: rgba(1.0, 1.0, 1.0, 0.55),
                accent_border: rgba(0.08, 0.56, 0.98, 0.65),
                danger: rgba(0.84, 0.18, 0.22, 0.95),
            }
        }
    }
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

unsafe fn fill_round(
    ctx: &ID2D1RenderTarget,
    rect: UiRect,
    radius: f32,
    fill: &ID2D1SolidColorBrush,
    stroke: Option<(&ID2D1SolidColorBrush, f32)>,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: rect.to_d2d(),
        radiusX: radius,
        radiusY: radius,
    };
    ctx.FillRoundedRectangle(&rr, fill);
    if let Some((sb, sw)) = stroke {
        ctx.DrawRoundedRectangle(&rr, sb, sw, None);
    }
}

unsafe fn draw_text_single(
    ctx: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    rect: UiRect,
    brush: &ID2D1SolidColorBrush,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    ctx.DrawText(
        &wide,
        fmt,
        &rect.to_d2d(),
        brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
        DWRITE_MEASURING_MODE_NATURAL,
    );
}

unsafe fn draw_text_centered(
    ctx: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    rect: UiRect,
    brush: &ID2D1SolidColorBrush,
) {
    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text_single(ctx, fmt, text, rect, brush);
    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
}

unsafe fn draw_text_right(
    ctx: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    rect: UiRect,
    brush: &ID2D1SolidColorBrush,
) {
    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
    draw_text_single(ctx, fmt, text, rect, brush);
    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
}

unsafe fn draw_text_wrapped_center(
    ctx: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    rect: UiRect,
    brush: &ID2D1SolidColorBrush,
) {
    draw_text_single(ctx, fmt, text, rect, brush);
}

unsafe fn draw_back_arrow(ctx: &ID2D1RenderTarget, r: UiRect, b: &ID2D1SolidColorBrush) {
    let cx = r.x + r.w * 0.5;
    let cy = r.y + r.h * 0.5;
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 5.0, y: cy },
        D2D_POINT_2F { x: cx - 5.0, y: cy },
        b,
        1.8,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.0, y: cy },
        D2D_POINT_2F { x: cx, y: cy - 5.0 },
        b,
        1.8,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.0, y: cy },
        D2D_POINT_2F { x: cx, y: cy + 5.0 },
        b,
        1.8,
        None,
    );
}

unsafe fn draw_pin_icon(ctx: &ID2D1RenderTarget, r: UiRect, b: &ID2D1SolidColorBrush) {
    let cx = r.x + r.w * 0.5;
    let cy = r.y + r.h * 0.5;
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 4.0, y: cy - 5.0 },
        D2D_POINT_2F { x: cx + 4.0, y: cy - 5.0 },
        b,
        1.8,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.0, y: cy + 1.0 },
        D2D_POINT_2F { x: cx + 5.0, y: cy + 1.0 },
        b,
        1.8,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 3.0, y: cy - 5.0 },
        D2D_POINT_2F { x: cx - 3.0, y: cy + 1.0 },
        b,
        1.5,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 3.0, y: cy - 5.0 },
        D2D_POINT_2F { x: cx + 3.0, y: cy + 1.0 },
        b,
        1.5,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 1.0 },
        D2D_POINT_2F { x: cx, y: cy + 7.0 },
        b,
        1.8,
        None,
    );
}

unsafe fn draw_view_icon(
    ctx: &ID2D1RenderTarget,
    r: UiRect,
    mode: ViewMode,
    b: &ID2D1SolidColorBrush,
) {
    let cx = r.x + r.w * 0.5;
    let cy = r.y + r.h * 0.5;
    match mode {
        ViewMode::Grid => {
            // Show List icon to indicate toggling to list, or 4 squares
            for (dx, dy) in [(-5.0, -5.0), (1.0, -5.0), (-5.0, 1.0), (1.0, 1.0)] {
                let sq = D2D_RECT_F {
                    left: cx + dx,
                    top: cy + dy,
                    right: cx + dx + 4.0,
                    bottom: cy + dy + 4.0,
                };
                ctx.DrawRectangle(&sq, b, 1.4, None);
            }
        }
        ViewMode::List => {
            for dy in [-4.5, 0.0, 4.5] {
                ctx.DrawLine(
                    D2D_POINT_2F { x: cx - 6.0, y: cy + dy },
                    D2D_POINT_2F { x: cx + 6.0, y: cy + dy },
                    b,
                    1.6,
                    None,
                );
            }
        }
    }
}

/// Modern 3-bar Control-Center style sliders icon for Settings.
unsafe fn draw_tune_icon(ctx: &ID2D1RenderTarget, r: UiRect, b: &ID2D1SolidColorBrush) {
    let cx = r.x + r.w * 0.5;
    let cy = r.y + r.h * 0.5;
    let bars = [(-4.5_f32, -2.2_f32), (0.0_f32, 2.5_f32), (4.5_f32, -1.0_f32)];
    for (dy, knob_dx) in bars {
        let y = cy + dy;
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - 6.0, y },
            D2D_POINT_2F { x: cx + 6.0, y },
            b,
            1.5,
            None,
        );
        let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: cx + knob_dx,
                y,
            },
            radiusX: 2.0,
            radiusY: 2.0,
        };
        ctx.FillEllipse(&ell, b);
    }
}

unsafe fn draw_search_icon(ctx: &ID2D1RenderTarget, r: UiRect, b: &ID2D1SolidColorBrush) {
    let cx = r.x + r.w * 0.42;
    let cy = r.y + r.h * 0.42;
    let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: cx, y: cy },
        radiusX: 4.5,
        radiusY: 4.5,
    };
    ctx.DrawEllipse(&ell, b, 1.5, None);
    ctx.DrawLine(
        D2D_POINT_2F {
            x: cx + 3.4,
            y: cy + 3.4,
        },
        D2D_POINT_2F {
            x: cx + 7.0,
            y: cy + 7.0,
        },
        b,
        1.7,
        None,
    );
}

unsafe fn create_text_format(
    factory: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    para: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT,
    wrap: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let font_name = to_wide_null("Microsoft YaHei UI");
    let locale = to_wide_null("zh-CN");
    let fmt = factory.CreateTextFormat(
        PCWSTR(font_name.as_ptr()),
        None,
        weight,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        PCWSTR(locale.as_ptr()),
    )?;
    fmt.SetTextAlignment(align)?;
    fmt.SetParagraphAlignment(para)?;
    fmt.SetWordWrapping(if wrap {
        DWRITE_WORD_WRAPPING_WRAP
    } else {
        DWRITE_WORD_WRAPPING_NO_WRAP
    })?;
    let sign = factory.CreateEllipsisTrimmingSign(&fmt)?;
    fmt.SetTrimming(
        &DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        },
        &sign,
    )?;
    Ok(fmt)
}

unsafe fn create_dynamic_cb(device: &ID3D11Device, byte_width: u32) -> windows::core::Result<ID3D11Buffer> {
    let aligned = (byte_width + 15) & !15;
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: aligned,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buf = None;
    device.CreateBuffer(&desc, None, Some(&mut buf))?;
    Ok(buf.unwrap())
}

unsafe fn update_cb<T: Copy>(ctx: &ID3D11DeviceContext, buf: &ID3D11Buffer, data: &T) {
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    if ctx
        .Map(buf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
        .is_ok()
    {
        std::ptr::copy_nonoverlapping(data as *const T as *const u8, mapped.pData as *mut u8, std::mem::size_of::<T>());
        ctx.Unmap(buf, 0);
    }
}

unsafe fn create_rt_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> windows::core::Result<(
    ID3D11Texture2D,
    ID3D11RenderTargetView,
    ID3D11ShaderResourceView,
)> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut tex = None;
    device.CreateTexture2D(&desc, None, Some(&mut tex))?;
    let tex = tex.unwrap();

    let mut rtv = None;
    device.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
    let mut srv = None;
    device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
    Ok((tex, rtv.unwrap(), srv.unwrap()))
}

fn compile_all_shaders() -> windows::core::Result<ShaderBytecode> {
    let vs = compile_shader("VSMain", "vs_5_0")?;
    let ps_blur = compile_shader("PSBlur", "ps_5_0")?;
    let ps_glass = compile_shader("PSLiquidGlass", "ps_5_0")?;
    Ok(ShaderBytecode {
        vs,
        ps_blur,
        ps_glass,
    })
}

fn compile_shader(entry: &str, target: &str) -> windows::core::Result<Vec<u8>> {
    let entry_c = CString::new(entry).unwrap();
    let target_c = CString::new(target).unwrap();
    let mut blob: Option<ID3DBlob> = None;
    let mut err_blob: Option<ID3DBlob> = None;
    unsafe {
        let res = D3DCompile(
            HLSL_SRC.as_ptr() as *const std::ffi::c_void,
            HLSL_SRC.len(),
            None,
            None,
            None,
            PCSTR(entry_c.as_ptr() as *const u8),
            PCSTR(target_c.as_ptr() as *const u8),
            1 << 15, // D3DCOMPILE_OPTIMIZATION_LEVEL3
            0,
            &mut blob,
            Some(&mut err_blob),
        );
        if let Err(e) = res {
            if let Some(eb) = err_blob {
                let ptr = eb.GetBufferPointer() as *const u8;
                let len = eb.GetBufferSize();
                let msg = String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len));
                eprintln!("HLSL compile error ({entry}): {msg}");
            }
            return Err(e);
        }
        let b = blob.unwrap();
        let ptr = b.GetBufferPointer() as *const u8;
        let len = b.GetBufferSize();
        Ok(std::slice::from_raw_parts(ptr, len).to_vec())
    }
}
