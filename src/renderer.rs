use crate::config::{Config, EdgeSide};
use crate::icons::{extract_icon_bgra, IconRgba};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::mpsc::{self, Receiver, Sender};
use windows::core::{Interface, Result, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    None,
    Handle,
    AddCatButton,
    PinButton,
    SideButton,
    Tab(usize),
    Item(usize),
    PanelBody,
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl LayoutRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    pub fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

pub struct UiLayout {
    pub panel_rect: LayoutRect,
    pub handle_rect: LayoutRect,
    pub add_cat_rect: LayoutRect,
    pub pin_rect: LayoutRect,
    pub side_rect: LayoutRect,
    pub tabs_bar_rect: LayoutRect,
    pub grid_clip_rect: LayoutRect,
    pub tab_rects: Vec<LayoutRect>,
    pub item_rects: Vec<LayoutRect>,
    pub max_scroll: f32,
    pub content_height: f32,
}

/// Visual state passed into each frame so tab indicator and content page animate smoothly
/// with zero extra offscreen textures or memory overhead.
pub struct AnimState {
    pub progress: f32,       // panel expand/collapse 0..1
    pub scroll_y: f32,       // damped scroll offset
    pub pill_x: f32,         // relative to panel_rect.x
    pub pill_y: f32,         // relative to panel_rect.y
    pub pill_w: f32,         // sliding pill width
    pub page_offset_x: f32,  // horizontal slide offset in DIPs during category switch
    pub page_opacity: f32,   // fade-in opacity 0..1 during category switch
    pub drag_item: Option<usize>,
    pub drag_pos: (f32, f32),
    pub drop_insert_idx: Option<usize>,
    pub drop_tab_idx: Option<usize>,
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub struct Renderer {
    _d3d: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    _dwrite: IDWriteFactory,
    fmt_title: IDWriteTextFormat,
    fmt_tab: IDWriteTextFormat,
    fmt_label: IDWriteTextFormat,
    fmt_hint: IDWriteTextFormat,
    _dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    target_bitmap: Option<ID2D1Bitmap1>,
    brush: ID2D1SolidColorBrush,
    icon_cache: HashMap<String, Option<ID2D1Bitmap1>>,
    icon_pending: HashSet<String>,
    icon_req_tx: Sender<(String, Option<String>)>,
    icon_res_rx: Receiver<(String, Option<IconRgba>)>,
    bg_image_cache: Option<(String, u32, u32, ID2D1Bitmap1)>,
    pub width_px: u32,
    pub height_px: u32,
    pub dpi: f32,
}

impl Renderer {
    pub fn new(hwnd: HWND, width_px: u32, height_px: u32, dpi: f32) -> Result<Self> {
        unsafe {
            let mut d3d_device = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )?;
            let d3d = d3d_device.unwrap();
            let dxgi_device: IDXGIDevice = d3d.cast()?;
            let dxgi_adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width_px.max(16),
                Height: height_px.max(16),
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
            let swap_chain = dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &desc, None)?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetDpi(dpi, dpi);

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let font_name = to_wide("Microsoft YaHei UI");
            let locale = to_wide("zh-cn");

            let fmt_title = dwrite.CreateTextFormat(
                PCWSTR(font_name.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                16.0,
                PCWSTR(locale.as_ptr()),
            )?;
            fmt_title.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            fmt_title.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt_title.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;

            let fmt_tab = dwrite.CreateTextFormat(
                PCWSTR(font_name.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                11.5,
                PCWSTR(locale.as_ptr()),
            )?;
            fmt_tab.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt_tab.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt_tab.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;

            let fmt_label = dwrite.CreateTextFormat(
                PCWSTR(font_name.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                10.8,
                PCWSTR(locale.as_ptr()),
            )?;
            fmt_label.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt_label.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            fmt_label.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            if let Ok(ellipsis) = dwrite.CreateEllipsisTrimmingSign(&fmt_label) {
                let _ = fmt_label.SetTrimming(&trimming, &ellipsis);
            }

            let fmt_hint = dwrite.CreateTextFormat(
                PCWSTR(font_name.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.5,
                PCWSTR(locale.as_ptr()),
            )?;
            fmt_hint.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt_hint.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let brush = d2d_ctx.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None)?;

            // Single lightweight background worker thread for async 48x48 icon decoding
            // so the 120Hz UI animation thread NEVER stalls on disk/COM/EXE icon I/O.
            let (icon_req_tx, req_rx) = mpsc::channel::<(String, Option<String>)>();
            let (res_tx, icon_res_rx) = mpsc::channel::<(String, Option<IconRgba>)>();
            let _ = std::thread::Builder::new()
                .name("edgeshelf-icons".to_string())
                .spawn(move || {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    while let Ok((path, custom)) = req_rx.recv() {
                        let rgba = extract_icon_bgra(&path, custom.as_deref(), 48);
                        if res_tx.send((path, rgba)).is_err() {
                            break;
                        }
                    }
                    CoUninitialize();
                });

            let mut renderer = Self {
                _d3d: d3d,
                _d2d_factory: d2d_factory,
                _d2d_device: d2d_device,
                d2d_ctx,
                _dwrite: dwrite,
                fmt_title,
                fmt_tab,
                fmt_label,
                fmt_hint,
                _dcomp_device: dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                swap_chain,
                target_bitmap: None,
                brush,
                icon_cache: HashMap::new(),
                icon_pending: HashSet::new(),
                icon_req_tx,
                icon_res_rx,
                bg_image_cache: None,
                width_px,
                height_px,
                dpi,
            };
            renderer.rebuild_target()?;
            Ok(renderer)
        }
    }

    fn rebuild_target(&mut self) -> Result<()> {
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.target_bitmap = None;
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self.d2d_ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.d2d_ctx.SetTarget(&bmp);
            self.target_bitmap = Some(bmp);
            Ok(())
        }
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi: f32) -> Result<()> {
        if width_px == self.width_px && height_px == self.height_px && (dpi - self.dpi).abs() < 0.1
        {
            return Ok(());
        }
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.target_bitmap = None;
            self.width_px = width_px.max(16);
            self.height_px = height_px.max(16);
            self.dpi = dpi;
            self.d2d_ctx.SetDpi(dpi, dpi);
            self.swap_chain.ResizeBuffers(
                2,
                self.width_px,
                self.height_px,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            self.rebuild_target()?;
            Ok(())
        }
    }

    pub fn compute_layout(&self, cfg: &Config, progress: f32, scroll_y: f32) -> UiLayout {
        let scale = 96.0 / self.dpi;
        let w_dip = self.width_px as f32 * scale;
        let h_dip = self.height_px as f32 * scale;

        let panel_w = cfg.panel_width.max(260.0);
        let margin = 10.0;
        let handle_thickness = cfg.edge_strip_width.max(5.0);

        let (panel_rect, handle_rect) = match cfg.side {
            EdgeSide::Left => {
                let handle_h = 120.0_f32.min(h_dip * 0.36);
                let panel_x =
                    -panel_w + progress * (panel_w + margin) - (1.0 - progress) * 4.0;
                (
                    LayoutRect {
                        x: panel_x,
                        y: margin,
                        w: panel_w,
                        h: (h_dip - margin * 2.0).max(200.0),
                    },
                    LayoutRect {
                        x: 0.0,
                        y: (h_dip - handle_h) * 0.5,
                        w: handle_thickness,
                        h: handle_h,
                    },
                )
            }
            EdgeSide::Right => {
                let handle_h = 120.0_f32.min(h_dip * 0.36);
                let panel_x = w_dip + 4.0 - progress * (panel_w + margin + 4.0);
                (
                    LayoutRect {
                        x: panel_x,
                        y: margin,
                        w: panel_w,
                        h: (h_dip - margin * 2.0).max(200.0),
                    },
                    LayoutRect {
                        x: w_dip - handle_thickness,
                        y: (h_dip - handle_h) * 0.5,
                        w: handle_thickness,
                        h: handle_h,
                    },
                )
            }
            EdgeSide::Top => {
                let panel_h = (h_dip - margin * 2.0).max(200.0);
                let panel_y =
                    -panel_h + progress * (panel_h + margin) - (1.0 - progress) * 4.0;
                let handle_w = 136.0_f32.min(w_dip * 0.5);
                (
                    LayoutRect {
                        x: margin,
                        y: panel_y,
                        w: (w_dip - margin * 2.0).max(240.0),
                        h: panel_h,
                    },
                    LayoutRect {
                        x: (w_dip - handle_w) * 0.5,
                        y: 0.0,
                        w: handle_w,
                        h: handle_thickness,
                    },
                )
            }
        };

        let pad = 14.0;
        let btn_size = 26.0;
        let side_rect = LayoutRect {
            x: panel_rect.x + panel_rect.w - pad - btn_size,
            y: panel_rect.y + 13.0,
            w: btn_size,
            h: btn_size,
        };
        let pin_rect = LayoutRect {
            x: side_rect.x - btn_size - 6.0,
            y: panel_rect.y + 13.0,
            w: btn_size,
            h: btn_size,
        };
        let add_cat_rect = LayoutRect {
            x: pin_rect.x - btn_size - 6.0,
            y: panel_rect.y + 13.0,
            w: btn_size,
            h: btn_size,
        };

        // Category tabs with smart multi-row wrapping
        let tabs_start_x = panel_rect.x + pad;
        let tabs_max_w = panel_rect.w - pad * 2.0;
        let tabs_y0 = panel_rect.y + 52.0;
        let gap_x = 5.0;
        let gap_y = 5.0;
        let tab_h = 26.0;
        let mut cur_x = tabs_start_x;
        let mut cur_y = tabs_y0;
        let mut tab_rects = Vec::with_capacity(cfg.categories.len());

        for cat in &cfg.categories {
            let char_units: f32 = cat
                .name
                .chars()
                .map(|c| if c.is_ascii() { 7.5 } else { 13.0 })
                .sum();
            let est_w = (char_units + 18.0).clamp(44.0, tabs_max_w);
            if cur_x > tabs_start_x && cur_x + est_w > tabs_start_x + tabs_max_w + 0.5 {
                cur_x = tabs_start_x;
                cur_y += tab_h + gap_y;
            }
            tab_rects.push(LayoutRect {
                x: cur_x,
                y: cur_y,
                w: est_w,
                h: tab_h,
            });
            cur_x += est_w + gap_x;
        }
        let tabs_bottom = cur_y + tab_h;
        let tabs_bar_rect = LayoutRect {
            x: tabs_start_x,
            y: tabs_y0,
            w: tabs_max_w,
            h: tabs_bottom - tabs_y0,
        };

        // Scrollable 3-column app icon grid
        let grid_y = tabs_bottom + 18.0;
        let grid_h = (panel_rect.y + panel_rect.h - 14.0 - grid_y).max(60.0);
        let grid_clip_rect = LayoutRect {
            x: panel_rect.x + 6.0,
            y: grid_y,
            w: panel_rect.w - 12.0,
            h: grid_h,
        };

        let cols = 3;
        let cell_gap = 6.0;
        let cell_w = (tabs_max_w - cell_gap * (cols as f32 - 1.0)) / cols as f32;
        let cell_h = 88.0;
        let active_items = cfg
            .categories
            .get(cfg.active_category)
            .map(|c| c.items.len())
            .unwrap_or(0);
        let rows = if active_items == 0 {
            0
        } else {
            (active_items + cols - 1) / cols
        };
        let content_height = if rows == 0 {
            0.0
        } else {
            rows as f32 * cell_h + (rows as f32 - 1.0) * cell_gap + 6.0
        };
        let max_scroll = (content_height - grid_h).max(0.0);
        let clamped_scroll = scroll_y.clamp(0.0, max_scroll);

        let mut item_rects = Vec::with_capacity(active_items);
        for i in 0..active_items {
            let col = i % cols;
            let row = i / cols;
            item_rects.push(LayoutRect {
                x: panel_rect.x + pad + col as f32 * (cell_w + cell_gap),
                y: grid_y + row as f32 * (cell_h + cell_gap) - clamped_scroll,
                w: cell_w,
                h: cell_h,
            });
        }

        UiLayout {
            panel_rect,
            handle_rect,
            add_cat_rect,
            pin_rect,
            side_rect,
            tabs_bar_rect,
            grid_clip_rect,
            tab_rects,
            item_rects,
            max_scroll,
            content_height,
        }
    }

    pub fn hit_test(
        &self,
        cfg: &Config,
        progress: f32,
        scroll_y: f32,
        dip_x: f32,
        dip_y: f32,
    ) -> HitTarget {
        let layout = self.compute_layout(cfg, progress, scroll_y);
        if progress > 0.15 {
            if layout.add_cat_rect.contains(dip_x, dip_y) {
                return HitTarget::AddCatButton;
            }
            if layout.pin_rect.contains(dip_x, dip_y) {
                return HitTarget::PinButton;
            }
            if layout.side_rect.contains(dip_x, dip_y) {
                return HitTarget::SideButton;
            }
            for (i, r) in layout.tab_rects.iter().enumerate() {
                if r.contains(dip_x, dip_y) {
                    return HitTarget::Tab(i);
                }
            }
            if layout.grid_clip_rect.contains(dip_x, dip_y) {
                for (i, r) in layout.item_rects.iter().enumerate() {
                    if r.contains(dip_x, dip_y) {
                        return HitTarget::Item(i);
                    }
                }
            }
            if layout.panel_rect.contains(dip_x, dip_y) {
                return HitTarget::PanelBody;
            }
        }
        if layout.handle_rect.contains(dip_x, dip_y) {
            return HitTarget::Handle;
        }
        HitTarget::None
    }

    /// Queues any uncached icons for background extraction (non-blocking, 0ms UI impact).
    /// Also pre-warms all categories cleanly (90 icons @ 48x48 = only ~0.8 MB total).
    pub fn queue_icons(&mut self, cfg: &Config) {
        // Queue active category first for instant visual priority
        if let Some(cat) = cfg.categories.get(cfg.active_category) {
            for it in &cat.items {
                if !self.icon_cache.contains_key(&it.path) && !self.icon_pending.contains(&it.path)
                {
                    self.icon_pending.insert(it.path.clone());
                    let _ = self.icon_req_tx.send((it.path.clone(), it.icon.clone()));
                }
            }
        }
        // Then queue remaining categories in background so future switches are 100% instant
        for (ci, cat) in cfg.categories.iter().enumerate() {
            if ci == cfg.active_category {
                continue;
            }
            for it in &cat.items {
                if !self.icon_cache.contains_key(&it.path) && !self.icon_pending.contains(&it.path)
                {
                    self.icon_pending.insert(it.path.clone());
                    let _ = self.icon_req_tx.send((it.path.clone(), it.icon.clone()));
                }
            }
        }
    }

    /// Uploads completed background-decoded icons to Direct2D bitmaps (fast, <0.2ms).
    /// Returns `(uploaded_any, still_pending)`.
    pub fn poll_loaded_icons(&mut self) -> (bool, bool) {
        let mut uploaded = false;
        // Upload up to 6 decoded icons per tick to stay well under 120Hz budget
        for _ in 0..6 {
            let Ok((path, rgba_opt)) = self.icon_res_rx.try_recv() else {
                break;
            };
            self.icon_pending.remove(&path);
            let bmp = rgba_opt.and_then(|rgba| unsafe {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                    ..Default::default()
                };
                self.d2d_ctx
                    .CreateBitmap(
                        D2D_SIZE_U {
                            width: rgba.width,
                            height: rgba.height,
                        },
                        Some(rgba.pixels.as_ptr() as *const _),
                        rgba.width * 4,
                        &props,
                    )
                    .ok()
            });
            self.icon_cache.insert(path, bmp);
            uploaded = true;
        }
        (uploaded, !self.icon_pending.is_empty())
    }

    pub fn invalidate_icon(&mut self, path: &str) {
        self.icon_cache.remove(path);
        self.icon_pending.remove(path);
    }

    /// Loads, aspect-crops, scales to panel size, and bakes rounded corners ONCE on CPU/WIC
    /// so every 120Hz frame is a single plain DrawBitmap call with ZERO per-frame CreateLayer overhead!
    fn ensure_bg_image(&mut self, path: Option<&str>, target_w: u32, target_h: u32) {
        let Some(p) = path.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            self.bg_image_cache = None;
            return;
        };
        let tw = target_w.clamp(120, 520);
        let th = target_h.clamp(160, 960);
        if let Some((ref cached_path, cw, ch, _)) = self.bg_image_cache {
            if cached_path == p && cw.abs_diff(tw) <= 8 && ch.abs_diff(th) <= 8 {
                return;
            }
        }
        self.bg_image_cache = None;
        unsafe {
            let Ok(wic) = CoCreateInstance::<_, IWICImagingFactory>(
                &CLSID_WICImagingFactory,
                None,
                CLSCTX_INPROC_SERVER,
            ) else {
                return;
            };
            let wide = to_wide(p);
            let Ok(decoder) = wic.CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            ) else {
                return;
            };
            let Ok(frame) = decoder.GetFrame(0) else {
                return;
            };
            let mut src_w = 0u32;
            let mut src_h = 0u32;
            if frame.GetSize(&mut src_w, &mut src_h).is_err() || src_w == 0 || src_h == 0 {
                return;
            }

            // Compute Cover-scaled dimensions so even a 4K wallpaper is scaled down to ~400x800 (<1.2 MB)
            let img_aspect = src_w as f32 / src_h as f32;
            let box_aspect = tw as f32 / th as f32;
            let (sw, sh) = if img_aspect > box_aspect {
                (((th as f32 * img_aspect).round() as u32).max(tw), th)
            } else {
                (tw, ((tw as f32 / img_aspect).round() as u32).max(th))
            };

            let Ok(scaler) = wic.CreateBitmapScaler() else {
                return;
            };
            if scaler
                .Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant)
                .is_err()
            {
                return;
            }
            let Ok(converter) = wic.CreateFormatConverter() else {
                return;
            };
            if converter
                .Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .is_err()
            {
                return;
            }

            let src_stride = sw * 4;
            let mut scaled = vec![0u8; (src_stride * sh) as usize];
            if converter
                .CopyPixels(std::ptr::null(), src_stride, &mut scaled)
                .is_err()
            {
                return;
            }

            // Center-crop to (tw, th) and bake anti-aliased 18px rounded-corner alpha mask ONCE
            let off_x = (sw - tw) / 2;
            let off_y = (sh - th) / 2;
            let mut cropped = vec![0u8; (tw * th * 4) as usize];
            let r = 18.0_f32;
            for y in 0..th {
                let sy = y + off_y;
                for x in 0..tw {
                    let sx = x + off_x;
                    let si = (sy * sw + sx) as usize * 4;
                    let di = (y * tw + x) as usize * 4;

                    // Signed distance for rounded rect corner anti-aliasing
                    let fx = x as f32 + 0.5;
                    let fy = y as f32 + 0.5;
                    let dx = (r - fx).max(0.0).max(fx - (tw as f32 - r));
                    let dy = (r - fy).max(0.0).max(fy - (th as f32 - r));
                    let cov = if dx > 0.0 && dy > 0.0 {
                        let dist = (dx * dx + dy * dy).sqrt();
                        (r + 0.5 - dist).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };

                    if cov <= 0.0 {
                        continue;
                    }
                    if cov >= 1.0 {
                        cropped[di..di + 4].copy_from_slice(&scaled[si..si + 4]);
                    } else {
                        cropped[di] = (scaled[si] as f32 * cov) as u8;
                        cropped[di + 1] = (scaled[si + 1] as f32 * cov) as u8;
                        cropped[di + 2] = (scaled[si + 2] as f32 * cov) as u8;
                        cropped[di + 3] = (scaled[si + 3] as f32 * cov) as u8;
                    }
                }
            }

            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                ..Default::default()
            };
            if let Ok(bmp) = self.d2d_ctx.CreateBitmap(
                D2D_SIZE_U {
                    width: tw,
                    height: th,
                },
                Some(cropped.as_ptr() as *const _),
                tw * 4,
                &props,
            ) {
                self.bg_image_cache = Some((p.to_string(), tw, th, bmp));
            }
        }
    }

    pub fn render(
        &mut self,
        cfg: &Config,
        anim: &AnimState,
        hover: HitTarget,
    ) -> Result<()> {
        let layout = self.compute_layout(cfg, anim.progress, anim.scroll_y);
        self.ensure_bg_image(
            cfg.bg_image.as_deref(),
            layout.panel_rect.w.round() as u32,
            layout.panel_rect.h.round() as u32,
        );

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.SetTransform(&Matrix3x2::identity());
            self.d2d_ctx.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

            // 1. Collapsed slim edge handle pill
            let handle_alpha = (1.0 - anim.progress * 1.6).clamp(0.0, 1.0);
            if handle_alpha > 0.02 {
                let hovered = matches!(hover, HitTarget::Handle);
                let fill_a = if hovered { 0.92 } else { 0.56 } * handle_alpha;
                self.brush.SetColor(&color(0.36, 0.68, 1.0, fill_a));
                let radius = layout.handle_rect.w.min(layout.handle_rect.h) * 0.5;
                let rr = D2D1_ROUNDED_RECT {
                    rect: layout.handle_rect.to_d2d(),
                    radiusX: radius,
                    radiusY: radius,
                };
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.brush);
            }

            // 2. Expanded panel — customizable background color & opacity (adapts text for light/dark themes)
            let panel_alpha = anim.progress.clamp(0.0, 1.0);
            if panel_alpha > 0.01 {
                let pr = layout.panel_rect;
                let (bg_r, bg_g, bg_b) = cfg.parse_bg_rgb();
                let bg_op = cfg.bg_opacity.clamp(0.15, 1.0);
                let is_light = cfg.is_light_bg();
                let outer_rr = D2D1_ROUNDED_RECT {
                    rect: pr.to_d2d(),
                    radiusX: 18.0,
                    radiusY: 18.0,
                };

                // Custom background base (color + optional pre-scaled pre-rounded background image)
                self.brush
                    .SetColor(&color(bg_r, bg_g, bg_b, bg_op * panel_alpha));
                self.d2d_ctx.FillRoundedRectangle(&outer_rr, &self.brush);

                if let Some((_, _, _, ref bg_bmp)) = self.bg_image_cache {
                    // Single fast DrawBitmap call — ZERO CreateLayer or geometry allocation per frame!
                    self.d2d_ctx.DrawBitmap(
                        bg_bmp,
                        Some(&pr.to_d2d()),
                        bg_op * panel_alpha,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                    // Subtle readability scrim over custom image
                    self.brush
                        .SetColor(&color(bg_r, bg_g, bg_b, 0.34 * panel_alpha));
                    self.d2d_ctx.FillRoundedRectangle(&outer_rr, &self.brush);
                }

                // Subtle elevated header tint
                let hdr_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: pr.x + 1.0,
                        top: pr.y + 1.0,
                        right: pr.x + pr.w - 1.0,
                        bottom: (layout.tabs_bar_rect.y + layout.tabs_bar_rect.h + 10.0)
                            .min(pr.y + pr.h - 2.0),
                    },
                    radiusX: 17.0,
                    radiusY: 17.0,
                };
                if is_light {
                    self.brush
                        .SetColor(&color(0.0, 0.0, 0.0, 0.045 * panel_alpha));
                } else {
                    self.brush
                        .SetColor(&color(1.0, 1.0, 1.0, 0.045 * panel_alpha));
                }
                self.d2d_ctx.FillRoundedRectangle(&hdr_rect, &self.brush);

                // Crisp hairline outer rim
                let rim_c = if is_light { 0.0 } else { 1.0 };
                let rim_a = if is_light { 0.12 } else { 0.12 };
                self.brush
                    .SetColor(&color(rim_c, rim_c, rim_c, rim_a * panel_alpha));
                self.d2d_ctx
                    .DrawRoundedRectangle(&outer_rr, &self.brush, 1.0, None);

                let (fg_r, fg_g, fg_b) = if is_light {
                    (0.10, 0.12, 0.16)
                } else {
                    (0.94, 0.96, 0.98)
                };

                // Header title + count badge
                let active_cat = cfg.categories.get(cfg.active_category);
                let active_cat_name = active_cat.map(|c| c.name.as_str()).unwrap_or("EdgeShelf");
                let count = active_cat.map(|c| c.items.len()).unwrap_or(0);
                let title_str = format!("{active_cat_name}  ·  {count}");
                let title_wide = to_wide(&title_str);
                let title_rect = D2D_RECT_F {
                    left: pr.x + 16.0,
                    top: pr.y + 12.0,
                    right: layout.add_cat_rect.x - 8.0,
                    bottom: pr.y + 40.0,
                };
                self.brush
                    .SetColor(&color(fg_r, fg_g, fg_b, 0.98 * panel_alpha));
                self.d2d_ctx.DrawText(
                    &title_wide[..title_wide.len() - 1],
                    &self.fmt_title,
                    &title_rect,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Header buttons
                let draw_hdr_btn = |ctx: &ID2D1DeviceContext,
                                    brush: &ID2D1SolidColorBrush,
                                    rect: LayoutRect,
                                    text: &str,
                                    active: bool,
                                    hovered: bool| {
                    let bg_a = if active {
                        0.28
                    } else if hovered {
                        0.16
                    } else {
                        0.06
                    };
                    let btn_base = if is_light { 0.0 } else { 1.0 };
                    brush.SetColor(&color(
                        if active { 0.24 } else { btn_base },
                        if active { 0.54 } else { btn_base },
                        if active { 0.96 } else { btn_base },
                        bg_a * panel_alpha,
                    ));
                    let rr = D2D1_ROUNDED_RECT {
                        rect: rect.to_d2d(),
                        radiusX: 7.0,
                        radiusY: 7.0,
                    };
                    ctx.FillRoundedRectangle(&rr, brush);
                    let w = to_wide(text);
                    brush.SetColor(&color(
                        if active { 0.24 } else { fg_r },
                        if active { 0.56 } else { fg_g },
                        if active { 0.98 } else { fg_b },
                        0.96 * panel_alpha,
                    ));
                    ctx.DrawText(
                        &w[..w.len() - 1],
                        &self.fmt_tab,
                        &rect.to_d2d(),
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                };

                draw_hdr_btn(
                    &self.d2d_ctx,
                    &self.brush,
                    layout.add_cat_rect,
                    "+",
                    false,
                    matches!(hover, HitTarget::AddCatButton),
                );
                draw_hdr_btn(
                    &self.d2d_ctx,
                    &self.brush,
                    layout.pin_rect,
                    if cfg.pinned { "●" } else { "○" },
                    cfg.pinned,
                    matches!(hover, HitTarget::PinButton),
                );
                draw_hdr_btn(
                    &self.d2d_ctx,
                    &self.brush,
                    layout.side_rect,
                    match cfg.side {
                        EdgeSide::Left => "→",
                        EdgeSide::Right => "↑",
                        EdgeSide::Top => "←",
                    },
                    false,
                    matches!(hover, HitTarget::SideButton),
                );

                // Subtle inactive pill backgrounds for all tabs (plus drag drop highlight)
                for (i, tab_r) in layout.tab_rects.iter().enumerate() {
                    let tab_hover = matches!(hover, HitTarget::Tab(idx) if idx == i);
                    let is_drop_target = anim.drop_tab_idx == Some(i) && i != cfg.active_category;
                    let bg_a = if is_drop_target {
                        0.42
                    } else if tab_hover {
                        0.12
                    } else {
                        0.05
                    };
                    if is_drop_target {
                        self.brush.SetColor(&color(0.24, 0.72, 0.98, bg_a * panel_alpha));
                    } else {
                        let tab_base = if is_light { 0.0 } else { 1.0 };
                        self.brush
                            .SetColor(&color(tab_base, tab_base, tab_base, bg_a * panel_alpha));
                    }
                    let rr = D2D1_ROUNDED_RECT {
                        rect: tab_r.to_d2d(),
                        radiusX: 8.0,
                        radiusY: 8.0,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&rr, &self.brush);
                    if is_drop_target {
                        self.brush
                            .SetColor(&color(0.55, 0.88, 1.0, 0.9 * panel_alpha));
                        self.d2d_ctx
                            .DrawRoundedRectangle(&rr, &self.brush, 1.2, None);
                    }
                }

                // Spring-animated sliding active tab pill (iOS segmented control feel!)
                if !layout.tab_rects.is_empty() {
                    let pill_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pr.x + anim.pill_x,
                            top: pr.y + anim.pill_y,
                            right: pr.x + anim.pill_x + anim.pill_w,
                            bottom: pr.y + anim.pill_y + 26.0,
                        },
                        radiusX: 8.0,
                        radiusY: 8.0,
                    };
                    self.brush
                        .SetColor(&color(0.24, 0.54, 0.96, 0.92 * panel_alpha));
                    self.d2d_ctx.FillRoundedRectangle(&pill_rr, &self.brush);
                    self.brush
                        .SetColor(&color(0.66, 0.84, 1.0, 0.45 * panel_alpha));
                    self.d2d_ctx
                        .DrawRoundedRectangle(&pill_rr, &self.brush, 0.8, None);
                }

                // Tab text labels on top of sliding pill
                for (i, tab_r) in layout.tab_rects.iter().enumerate() {
                    let active = i == cfg.active_category;
                    let name = cfg
                        .categories
                        .get(i)
                        .map(|c| c.name.as_str())
                        .unwrap_or("");
                    let wname = to_wide(name);
                    if active {
                        self.brush.SetColor(&color(1.0, 1.0, 1.0, panel_alpha));
                    } else if is_light {
                        self.brush
                            .SetColor(&color(0.22, 0.25, 0.32, 0.88 * panel_alpha));
                    } else {
                        self.brush
                            .SetColor(&color(0.72, 0.76, 0.84, 0.88 * panel_alpha));
                    }
                    self.d2d_ctx.DrawText(
                        &wname[..wname.len() - 1],
                        &self.fmt_tab,
                        &tab_r.to_d2d(),
                        &self.brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Hairline divider
                let div_y = layout.tabs_bar_rect.y + layout.tabs_bar_rect.h + 10.0;
                self.brush
                    .SetColor(&color(1.0, 1.0, 1.0, 0.075 * panel_alpha));
                self.d2d_ctx.DrawLine(
                    D2D_POINT_2F { x: pr.x, y: div_y },
                    D2D_POINT_2F { x: pr.x + pr.w, y: div_y },
                    &self.brush,
                    1.0,
                    None,
                );

                // Clipped scrollable app grid with smooth slide + fade page transition
                let content_alpha = (panel_alpha * anim.page_opacity).clamp(0.0, 1.0);
                let items = active_cat.map(|c| c.items.as_slice()).unwrap_or(&[]);
                self.d2d_ctx.PushAxisAlignedClip(
                    &layout.grid_clip_rect.to_d2d(),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );

                if items.is_empty() {
                    let hint = to_wide("拖入 .lnk / .exe / 文件夹\n右键分类标签可重命名/删除");
                    let hint_rect = D2D_RECT_F {
                        left: pr.x + 18.0 + anim.page_offset_x,
                        top: layout.grid_clip_rect.y + 36.0,
                        right: pr.x + pr.w - 18.0 + anim.page_offset_x,
                        bottom: layout.grid_clip_rect.y + 180.0,
                    };
                    self.brush
                        .SetColor(&color(0.68, 0.72, 0.80, 0.72 * content_alpha));
                    self.d2d_ctx.DrawText(
                        &hint[..hint.len() - 1],
                        &self.fmt_hint,
                        &hint_rect,
                        &self.brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                } else {
                    for (i, item) in items.iter().enumerate() {
                        let Some(base_cell) = layout.item_rects.get(i) else {
                            continue;
                        };
                        let cell = LayoutRect {
                            x: base_cell.x + anim.page_offset_x,
                            y: base_cell.y,
                            w: base_cell.w,
                            h: base_cell.h,
                        };
                        if cell.y + cell.h < layout.grid_clip_rect.y - 8.0
                            || cell.y > layout.grid_clip_rect.y + layout.grid_clip_rect.h + 8.0
                        {
                            continue;
                        }
                        let is_dragged_source = anim.drag_item == Some(i);
                        let item_alpha = if is_dragged_source {
                            content_alpha * 0.28
                        } else {
                            content_alpha
                        };
                        let is_hover = !is_dragged_source
                            && anim.drag_item.is_none()
                            && matches!(hover, HitTarget::Item(idx) if idx == i);
                        if is_hover {
                            let hc = if is_light { 0.0 } else { 1.0 };
                            self.brush
                                .SetColor(&color(hc, hc, hc, 0.085 * item_alpha));
                            let rr = D2D1_ROUNDED_RECT {
                                rect: cell.to_d2d(),
                                radiusX: 12.0,
                                radiusY: 12.0,
                            };
                            self.d2d_ctx.FillRoundedRectangle(&rr, &self.brush);
                            self.brush
                                .SetColor(&color(hc, hc, hc, 0.08 * item_alpha));
                            self.d2d_ctx
                                .DrawRoundedRectangle(&rr, &self.brush, 0.8, None);
                        }

                        let icon_size = if is_hover { 42.0 } else { 38.0 };
                        let icon_x = cell.x + (cell.w - icon_size) * 0.5;
                        let icon_y = cell.y + 8.0 + if is_hover { -2.0 } else { 0.0 };
                        let icon_rect = D2D_RECT_F {
                            left: icon_x,
                            top: icon_y,
                            right: icon_x + icon_size,
                            bottom: icon_y + icon_size,
                        };
                        if let Some(Some(bmp)) = self.icon_cache.get(&item.path) {
                            self.d2d_ctx.DrawBitmap(
                                bmp,
                                Some(&icon_rect),
                                item_alpha,
                                D2D1_INTERPOLATION_MODE_LINEAR,
                                None,
                                None,
                            );
                        } else {
                            // Subtle placeholder tile while icon loads incrementally
                            self.brush
                                .SetColor(&color(0.18, 0.21, 0.28, 0.85 * item_alpha));
                            let badge = D2D1_ROUNDED_RECT {
                                rect: icon_rect,
                                radiusX: 10.0,
                                radiusY: 10.0,
                            };
                            self.d2d_ctx.FillRoundedRectangle(&badge, &self.brush);
                        }

                        // Up to 2 wrapped lines with character ellipsis trimming so names never clip left/right
                        let label_rect = D2D_RECT_F {
                            left: cell.x + 5.0,
                            top: cell.y + 52.0,
                            right: cell.x + cell.w - 5.0,
                            bottom: cell.y + cell.h - 4.0,
                        };
                        let label_wide = to_wide(&item.name);
                        self.brush
                            .SetColor(&color(fg_r, fg_g, fg_b, 0.94 * item_alpha));
                        self.d2d_ctx.DrawText(
                            &label_wide[..label_wide.len() - 1],
                            &self.fmt_label,
                            &label_rect,
                            &self.brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
                // Draw glowing insertion indicator while dragging within the grid
                if anim.drag_item.is_some() && anim.drop_tab_idx.is_none() {
                    if let Some(ins_idx) = anim.drop_insert_idx {
                        if let Some(cell) = layout.item_rects.get(ins_idx) {
                            let bar = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: cell.x - 4.0,
                                    top: cell.y + 8.0,
                                    right: cell.x - 1.0,
                                    bottom: cell.y + 54.0,
                                },
                                radiusX: 1.5,
                                radiusY: 1.5,
                            };
                            self.brush.SetColor(&color(0.32, 0.72, 1.0, 0.95));
                            self.d2d_ctx.FillRoundedRectangle(&bar, &self.brush);
                        }
                    }
                }
                self.d2d_ctx.PopAxisAlignedClip();

                // Floating lifted icon following cursor during drag
                if let Some(drag_idx) = anim.drag_item {
                    if let Some(it) = items.get(drag_idx) {
                        let (mx, my) = anim.drag_pos;
                        let sz = 46.0;
                        let ir = D2D_RECT_F {
                            left: mx - sz * 0.5,
                            top: my - sz * 0.5,
                            right: mx + sz * 0.5,
                            bottom: my + sz * 0.5,
                        };
                        if let Some(Some(bmp)) = self.icon_cache.get(&it.path) {
                            self.d2d_ctx.DrawBitmap(
                                bmp,
                                Some(&ir),
                                0.92,
                                D2D1_INTERPOLATION_MODE_LINEAR,
                                None,
                                None,
                            );
                        }
                    }
                }

                // Slim scrollbar indicator
                if layout.max_scroll > 1.0 && layout.content_height > 0.0 {
                    let track_h = layout.grid_clip_rect.h - 6.0;
                    let thumb_h = (track_h * (layout.grid_clip_rect.h / layout.content_height))
                        .clamp(24.0, track_h);
                    let ratio = (anim.scroll_y / layout.max_scroll).clamp(0.0, 1.0);
                    let thumb_y = layout.grid_clip_rect.y + 3.0 + (track_h - thumb_h) * ratio;
                    let bar_rect = D2D_RECT_F {
                        left: pr.x + pr.w - 6.0,
                        top: thumb_y,
                        right: pr.x + pr.w - 3.0,
                        bottom: thumb_y + thumb_h,
                    };
                    self.brush
                        .SetColor(&color(1.0, 1.0, 1.0, 0.22 * panel_alpha));
                    let rr = D2D1_ROUNDED_RECT {
                        rect: bar_rect,
                        radiusX: 1.5,
                        radiusY: 1.5,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&rr, &self.brush);
                }
            }

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
            Ok(())
        }
    }
}
