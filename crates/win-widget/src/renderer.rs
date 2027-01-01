//! Direct2D로 위젯을 그린다. 좌표는 배율 1 기준이고 실제 픽셀 변환은 렌더 타깃의 DPI에 맡긴다.

use crate::state::{device_id, ActiveNode, Node, Snapshots, Update};
use nody_pulse_core::i18n::{Lang, Text};
use nody_pulse_core::model::{InstalledModel, LlmState, NodeSnapshot};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

const LEFT: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_LEADING;
const CENTER: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_CENTER;
const RIGHT: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_TRAILING;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitAction {
    DragHeader,
    ToggleCompact,
    TogglePin,
    ToggleLock,
    HideToTray,
    OpenSettings,
    ApplyUpdate,
    SelectNode(ActiveNode),
    OpenModels,
    OpenDevices,
    CloseSheet,
    PickModel(InstalledModel),
    NextGpu,
    UnloadModel,
    ToggleOllama,
    /// 눌러도 아무 일이 없는 자리. 뒤에 깔린 영역이 눌리지 않게 막는다.
    Nothing,
}

/// 아래에서 올라오는 목록
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    None,
    Models,
    Devices,
}

impl Sheet {
    pub fn len(self, snaps: &Snapshots, node: ActiveNode) -> usize {
        match self {
            Self::None => 0,
            Self::Models => snaps.node(node).snap.llm.installed.len(),
            Self::Devices => snaps.remotes.len() + 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UiFlags {
    pub active_node: ActiveNode,
    pub compact: bool,
    pub pinned: bool,
    pub locked: bool,
    pub dark: bool,
    pub lang: Lang,
    pub sheet: Sheet,
    /// 목록에서 맨 위에 보이는 항목
    pub sheet_offset: usize,
    pub gpu_index: usize,
    pub hover_x: f32,
    pub hover_y: f32,
}

impl Default for UiFlags {
    fn default() -> Self {
        Self {
            active_node: ActiveNode::Local,
            compact: false,
            pinned: true,
            locked: false,
            dark: false,
            lang: Lang::En,
            sheet: Sheet::None,
            sheet_offset: 0,
            gpu_index: 0,
            hover_x: -1.0,
            hover_y: -1.0,
        }
    }
}

/// 목록에 한 번에 보이는 줄 수. 나머지는 휠로 넘긴다.
pub const SHEET_ROWS: usize = 5;
/// 이 수까지는 탭으로 나란히 두고, 넘으면 목록에서 고르게 한다.
const MAX_TABS: usize = 3;
const PAD: f32 = 12.0;
const HEADER_H: f32 = 48.0;
const BANNER_H: f32 = 52.0;
const TABS_H: f32 = 44.0;
const LLM_H: f32 = 150.0;
const METRIC_H: f32 = 112.0;
const FOOTER_H: f32 = 34.0;
const GAP: f32 = 8.0;
const COMPACT_LLM_H: f32 = 62.0;
const COMPACT_METRIC_H: f32 = 54.0;

/// 배율 1 기준 창 크기.
pub fn window_size(compact: bool, has_remote: bool, has_banner: bool) -> (f32, f32) {
    let extra = if has_remote { TABS_H } else { 0.0 } + if has_banner { BANNER_H } else { 0.0 };
    if compact {
        (288.0, HEADER_H + COMPACT_LLM_H + GAP + COMPACT_METRIC_H + PAD + extra)
    } else {
        (360.0, HEADER_H + LLM_H + GAP + METRIC_H + FOOTER_H + extra)
    }
}

/// 화면 모드별 색 (0xRRGGBB).
struct Palette {
    bg: u32,
    card: u32,
    text: u32,
    sub: u32,
    dim: u32,
    track: u32,
    thumb: u32,
    fill: u32,
    fill_hover: u32,
    accent: u32,
    accent_hover: u32,
    accent_soft: u32,
    accent_text: u32,
    danger: u32,
    good: u32,
    wait: u32,
    edge: u32,
}

const LIGHT: Palette = Palette {
    bg: 0xF1F3F6,
    card: 0xFFFFFF,
    text: 0x191F28,
    sub: 0x4E5866,
    dim: 0x616B79,
    track: 0xE3E7ED,
    thumb: 0xFFFFFF,
    fill: 0xECEFF3,
    fill_hover: 0xE0E4EA,
    accent: 0x1F6FF2,
    accent_hover: 0x185CCB,
    accent_soft: 0xE6F0FF,
    accent_text: 0x185CCB,
    danger: 0xD92D3A,
    good: 0x12A150,
    wait: 0xD98300,
    edge: 0xD5DAE1,
};

const DARK: Palette = Palette {
    bg: 0x15171B,
    card: 0x202329,
    text: 0xF3F5F8,
    sub: 0xAEB6C2,
    dim: 0x8C95A3,
    track: 0x202329,
    thumb: 0x3A3F49,
    fill: 0x2E323A,
    fill_hover: 0x3A3F49,
    accent: 0x2A6DE0,
    accent_hover: 0x3B7DEC,
    accent_soft: 0x1B2C4A,
    accent_text: 0x86B4FF,
    danger: 0xFF7A82,
    good: 0x35C773,
    wait: 0xF2A53A,
    edge: 0x343943,
};

/// Windows 10과 11에 모두 있는 Segoe MDL2 Assets 글리프
mod glyph {
    pub const SETTINGS: &str = "\u{E713}";
    pub const SHRINK: &str = "\u{E73F}";
    pub const EXPAND: &str = "\u{E740}";
    pub const PIN: &str = "\u{E718}";
    pub const PINNED: &str = "\u{E840}";
    pub const HIDE: &str = "\u{E921}";
    pub const CLOSE: &str = "\u{E711}";
    pub const CHECK: &str = "\u{E73E}";
    pub const DOWN: &str = "\u{E70D}";
}

struct Fonts {
    title: IDWriteTextFormat,
    model: IDWriteTextFormat,
    value: IDWriteTextFormat,
    body: IDWriteTextFormat,
    strong: IDWriteTextFormat,
    small: IDWriteTextFormat,
    /// 두 줄까지 이어지는 안내 문구
    notice: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

impl Fonts {
    fn new(lang: Lang) -> windows::core::Result<Self> {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        // DirectWrite가 로케일에 맞는 한글·일본어·중국어 글꼴로 자동 이어 그린다.
        let ui = w!("Segoe UI");
        let locale = HSTRING::from(lang.locale_tag());
        let (normal, semi) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        Ok(Self {
            title: make_format(&dw, ui, &locale, 14.0, semi)?,
            model: make_format(&dw, ui, &locale, 18.0, semi)?,
            value: make_format(&dw, ui, &locale, 21.0, semi)?,
            body: make_format(&dw, ui, &locale, 12.5, normal)?,
            strong: make_format(&dw, ui, &locale, 12.5, semi)?,
            small: make_format(&dw, ui, &locale, 11.5, normal)?,
            notice: {
                let fmt = make_format(&dw, ui, &locale, 11.5, normal)?;
                unsafe { fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)? };
                fmt
            },
            icon: make_format(&dw, w!("Segoe MDL2 Assets"), &locale, 12.0, normal)?,
        })
    }
}

fn make_format(
    dw: &IDWriteFactory,
    font: PCWSTR,
    locale: &HSTRING,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fmt = dw.CreateTextFormat(font, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, locale)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        // 칸보다 긴 글자는 잘라 내지 않고 말줄임표로 끝낸다.
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        fmt.SetTrimming(&trim, &dw.CreateEllipsisTrimmingSign(&fmt)?)?;
        Ok(fmt)
    }
}

pub struct PulseRenderer {
    d2d: ID2D1Factory,
    target: Option<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)>,
    fonts: Fonts,
    fonts_lang: Lang,
    hits: Vec<(D2D_RECT_F, HitAction)>,
}

impl PulseRenderer {
    pub fn new(lang: Lang) -> windows::core::Result<Self> {
        let d2d = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        Ok(Self { d2d, target: None, fonts: Fonts::new(lang)?, fonts_lang: lang, hits: Vec::with_capacity(24) })
    }

    fn ensure_target(
        &mut self,
        hwnd: HWND,
        (width, height): (u32, u32),
        scale: f32,
    ) -> windows::core::Result<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)> {
        let dpi = 96.0 * scale;
        unsafe {
            if let Some((rt, brush)) = &self.target {
                rt.Resize(&D2D_SIZE_U { width, height })?;
                rt.SetDpi(dpi, dpi);
                return Ok((rt.clone(), brush.clone()));
            }
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width, height },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self.d2d.CreateHwndRenderTarget(&props, &hwnd_props)?;
            let brush = rt.CreateSolidColorBrush(&color(0, 1.0), None)?;
            self.target = Some((rt.clone(), brush.clone()));
            Ok((rt, brush))
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<HitAction> {
        // 나중에 그린 것이 위에 있으므로 뒤에서부터 찾는다.
        self.hits.iter().rev().find(|(r, _)| contains(r, x, y)).map(|(_, a)| a.clone())
    }

    pub fn paint(
        &mut self,
        hwnd: HWND,
        size: (u32, u32),
        scale: f32,
        snaps: &Snapshots,
        flags: &mut UiFlags,
    ) -> windows::core::Result<()> {
        if self.fonts_lang != flags.lang {
            self.fonts = Fonts::new(flags.lang)?;
            self.fonts_lang = flags.lang;
        }
        let (rt, brush) = self.ensure_target(hwnd, size, scale).inspect_err(|_| self.target = None)?;
        let node = snaps.node(flags.active_node);
        flags.gpu_index %= node.snap.hw.gpus.len().max(1);
        flags.sheet_offset = flags.sheet_offset.min(flags.sheet.len(snaps, flags.active_node).saturating_sub(SHEET_ROWS));

        let mut ui = Ui {
            d2d: &self.d2d,
            rt: &rt,
            brush: &brush,
            fonts: &self.fonts,
            p: if flags.dark { &DARK } else { &LIGHT },
            t: flags.lang.text(),
            flags,
            w: size.0 as f32 / scale,
            h: size.1 as f32 / scale,
            hits: std::mem::take(&mut self.hits),
        };
        ui.hits.clear();
        let (drawn, ended) = unsafe {
            rt.BeginDraw();
            (ui.draw(snaps, node), rt.EndDraw(None, None))
        };
        self.hits = ui.hits;
        if ended.is_err() {
            self.target = None; // 그래픽 장치가 바뀌었다. 다음에 다시 만든다.
        }
        drawn
    }
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a }
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right, bottom }
}

fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn gb(mb: u64) -> f64 {
    mb as f64 / 1024.0
}

fn status(state: LlmState, p: &Palette, t: &Text) -> (&'static str, u32) {
    match state {
        LlmState::Loaded => (t.status_loaded, p.good),
        LlmState::Loading => (t.status_loading, p.accent),
        LlmState::Idle => (t.status_idle, p.wait),
        LlmState::Offline => (t.status_offline, p.dim),
    }
}

fn model_title(node: &NodeSnapshot, t: &Text) -> String {
    match node.llm.state {
        LlmState::Loaded => node.llm.active_title().unwrap_or_default(),
        LlmState::Loading => node.llm.active_model.clone().unwrap_or_default(),
        LlmState::Idle => t.no_loaded_model.to_string(),
        LlmState::Offline if !node.online => t.device_offline.to_string(),
        LlmState::Offline => t.no_llm_running.to_string(),
    }
}

/// 메모리와 유지 시각을 한 줄로 적는다.
fn model_detail(node: &Node, lang: Lang) -> String {
    let t = lang.text();
    let (node, error) = (&node.snap, &node.error);
    let llm = &node.llm;
    let memory = match (llm.vram_used_mb, node.hw.vram_total_mb) {
        (0, _) if llm.state == LlmState::Offline && node.online => return t.searching_servers.into(),
        (0, _) if llm.state == LlmState::Offline => return error.clone().unwrap_or_else(|| t.waiting_response.into()),
        (0, _) => return lang.installed_count(llm.installed.len()),
        (used, Some(total)) if total > 0 => format!("VRAM {:.1} / {:.1}GB", gb(used), gb(total)),
        (used, _) => format!("VRAM {:.1}GB", gb(used)),
    };
    match llm.ttl_label.strip_prefix('~') {
        Some(until) => format!("{memory}  ·  {}", lang.until_time(until)),
        None => memory,
    }
}

/// 한 번 그리는 동안 쓰는 도구 묶음.
struct Ui<'a> {
    d2d: &'a ID2D1Factory,
    rt: &'a ID2D1HwndRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    fonts: &'a Fonts,
    p: &'static Palette,
    t: &'static Text,
    flags: &'a UiFlags,
    w: f32,
    h: f32,
    hits: Vec<(D2D_RECT_F, HitAction)>,
}

impl Ui<'_> {
    unsafe fn paint_with(&self, rgb: u32, a: f32) -> &ID2D1SolidColorBrush {
        self.brush.SetColor(&color(rgb, a));
        self.brush
    }

    unsafe fn round(&self, r: D2D_RECT_F, radius: f32, rgb: u32) {
        let shape = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        self.rt.FillRoundedRectangle(&shape, self.paint_with(rgb, 1.0));
    }

    unsafe fn text(&self, font: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, rgb: u32, align: DWRITE_TEXT_ALIGNMENT) {
        let _ = font.SetTextAlignment(align);
        let wide: Vec<u16> = s.encode_utf16().collect();
        let brush = self.paint_with(rgb, 1.0);
        self.rt.DrawText(&wide, font, &r, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }

    fn hovered(&self, r: &D2D_RECT_F) -> bool {
        contains(r, self.flags.hover_x, self.flags.hover_y)
    }

    fn hit(&mut self, r: D2D_RECT_F, action: HitAction) {
        self.hits.push((r, action));
    }

    unsafe fn button(&mut self, r: D2D_RECT_F, label: &str, primary: bool, action: HitAction) {
        let (bg, hover, fg) = if primary {
            (self.p.accent, self.p.accent_hover, 0xFFFFFF)
        } else {
            (self.p.fill, self.p.fill_hover, self.p.text)
        };
        self.round(r, 10.0, if self.hovered(&r) { hover } else { bg });
        self.text(&self.fonts.strong, label, r, fg, CENTER);
        self.hit(r, action);
    }

    unsafe fn draw(&mut self, snaps: &Snapshots, node: &Node) -> windows::core::Result<()> {
        self.rt.Clear(Some(&color(self.p.bg, 1.0)));
        let mut y = HEADER_H;
        if snaps.update != Update::None {
            self.banner(y, &snaps.update);
            y += BANNER_H;
        }
        if !snaps.remotes.is_empty() {
            self.tabs(y, snaps);
            y += TABS_H;
        }
        if self.flags.compact {
            self.llm_compact(y, node);
            self.metrics(y + COMPACT_LLM_H + GAP, node)?;
        } else {
            self.llm(y, node);
            self.metrics(y + LLM_H + GAP, node)?;
            self.footer(snaps, &node.snap);
            match self.flags.sheet {
                Sheet::None => {}
                Sheet::Models => self.model_sheet(&node.snap),
                Sheet::Devices => self.device_sheet(snaps),
            }
        }
        self.header();

        // 밝은 배경화면 위에서도 창 경계가 보이게 한다.
        let edge = D2D1_ROUNDED_RECT { rect: rect(0.5, 0.5, self.w - 0.5, self.h - 0.5), radiusX: 8.0, radiusY: 8.0 };
        self.rt.DrawRoundedRectangle(&edge, self.paint_with(self.p.edge, 1.0), 1.0, None);
        Ok(())
    }

    unsafe fn header(&mut self) {
        self.hit(rect(0.0, 0.0, self.w, HEADER_H), HitAction::DragHeader);
        self.text(&self.fonts.title, "Nody Pulse", rect(PAD + 4.0, 0.0, 130.0, HEADER_H), self.p.text, LEFT);

        let (compact, pinned, t) = (self.flags.compact, self.flags.pinned, self.t);
        let items = [
            (glyph::HIDE, t.hide, false, HitAction::HideToTray),
            (if pinned { glyph::PINNED } else { glyph::PIN }, if pinned { t.unpin } else { t.pin }, pinned, HitAction::TogglePin),
            (if compact { glyph::EXPAND } else { glyph::SHRINK }, if compact { t.expand } else { t.compact }, false, HitAction::ToggleCompact),
            (glyph::SETTINGS, t.settings, false, HitAction::OpenSettings),
        ];
        let mut tip = None;
        for (i, (icon, label, on, action)) in items.into_iter().enumerate() {
            let right = self.w - 10.0 - i as f32 * 32.0;
            let r = rect(right - 30.0, 9.0, right, 39.0);
            if self.hovered(&r) {
                self.round(r, 8.0, self.p.fill_hover);
                tip = Some((right, label));
            }
            self.text(&self.fonts.icon, icon, r, if on { self.p.accent_text } else { self.p.sub }, CENTER);
            self.hit(r, action);
        }
        // 아이콘만으로는 뜻을 알기 어려워 올려 두면 이름을 보여 준다.
        if let Some((right, label)) = tip {
            let width = label.chars().map(|c| if c == ' ' { 4.0 } else if c.is_ascii() { 7.0 } else { 11.5 }).sum::<f32>() + 20.0;
            let left = (right - 15.0 - width / 2.0).min(self.w - 8.0 - width).max(8.0);
            let r = rect(left, 43.0, left + width, 67.0);
            self.round(r, 7.0, self.p.text);
            self.text(&self.fonts.small, label, r, self.p.card, CENTER);
        }
    }

    unsafe fn banner(&mut self, y: f32, update: &Update) {
        let lang = self.flags.lang;
        let (text, button) = match update {
            Update::Ready(tag) => (lang.update_ready(tag), self.t.restart),
            Update::Manual(tag) => (lang.update_manual(tag), self.t.download),
            Update::None => return,
        };
        self.round(rect(PAD, y, self.w - PAD, y + BANNER_H - GAP), 12.0, self.p.accent_soft);
        let split = self.w - PAD - 102.0;
        self.text(&self.fonts.strong, &text, rect(PAD + 14.0, y, split - 6.0, y + 44.0), self.p.accent_text, LEFT);
        self.button(rect(split, y + 7.0, self.w - PAD - 7.0, y + 37.0), button, true, HitAction::ApplyUpdate);
    }

    unsafe fn tabs(&mut self, y: f32, snaps: &Snapshots) {
        let track = rect(PAD, y, self.w - PAD, y + TABS_H - GAP);
        let middle = (track.top + track.bottom) / 2.0;
        let nodes = devices(snaps);
        if nodes.len() > MAX_TABS {
            let Some((_, now)) = nodes.iter().find(|(id, _)| *id == self.flags.active_node).or(nodes.first()) else { return };
            let hover = self.hovered(&track);
            self.round(track, 11.0, if hover { self.p.fill_hover } else { self.p.track });
            self.dot(PAD + 18.0, middle, 3.5, if now.snap.online { self.p.good } else { self.p.dim });
            self.text(&self.fonts.strong, &now.snap.name, rect(PAD + 32.0, track.top, self.w - 134.0, track.bottom), self.p.text, LEFT);
            let count = self.flags.lang.devices_bar_count(nodes.len());
            self.text(&self.fonts.small, &count, rect(self.w - 134.0, track.top, self.w - PAD - 32.0, track.bottom), self.p.sub, RIGHT);
            self.text(&self.fonts.icon, glyph::DOWN, rect(self.w - PAD - 28.0, track.top, self.w - PAD - 10.0, track.bottom), self.p.sub, CENTER);
            self.hit(track, HitAction::OpenDevices);
            return;
        }
        self.round(track, 11.0, self.p.track);
        let width = (track.right - track.left) / nodes.len() as f32;
        for (i, (id, node)) in nodes.iter().enumerate() {
            let left = track.left + width * i as f32;
            let r = rect(left + 3.0, track.top + 3.0, left + width - 3.0, track.bottom - 3.0);
            let on = self.flags.active_node == *id;
            if on {
                self.round(r, 9.0, self.p.thumb);
            }
            let c = if on { self.p.text } else { self.p.sub };
            self.text(&self.fonts.strong, &node.snap.name, rect(r.left + 16.0, r.top, r.right - 16.0, r.bottom), c, CENTER);
            if *id != ActiveNode::Local {
                self.dot(r.right - 10.0, middle, 3.0, if node.snap.online { self.p.good } else { self.p.dim });
            }
            self.hit(r, HitAction::SelectNode(*id));
        }
    }

    unsafe fn dot(&self, x: f32, y: f32, radius: f32, rgb: u32) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: radius, radiusY: radius };
        self.rt.FillEllipse(&e, self.paint_with(rgb, 1.0));
    }

    /// 상태 점과 글자, 오른쪽 끝에 서버 이름.
    unsafe fn status_line(&self, y: f32, node: &NodeSnapshot) {
        let (label, c) = status(node.llm.state, self.p, self.t);
        let (l, r) = (PAD + 16.0, self.w - PAD - 16.0);
        self.dot(l + 4.0, y + 9.0, 4.0, c);
        self.text(&self.fonts.small, label, rect(l + 15.0, y, l + 115.0, y + 18.0), self.p.sub, LEFT);
        self.text(&self.fonts.small, node.llm.servers(), rect(l + 115.0, y, r, y + 18.0), self.p.dim, RIGHT);
    }

    unsafe fn llm(&mut self, y: f32, node: &Node) {
        let snap = &node.snap;
        self.round(rect(PAD, y, self.w - PAD, y + LLM_H), 14.0, self.p.card);
        self.status_line(y + 14.0, snap);
        let (l, r) = (PAD + 16.0, self.w - PAD - 16.0);
        self.text(&self.fonts.model, &model_title(snap, self.t), rect(l, y + 36.0, r, y + 62.0), self.p.text, LEFT);
        match node.notice() {
            Some(notice) => self.text(&self.fonts.notice, notice, rect(l, y + 62.0, r, y + 95.0), self.p.danger, LEFT),
            None if node.error.is_some() => {
                let why = model_detail(node, self.flags.lang);
                self.text(&self.fonts.notice, &why, rect(l, y + 62.0, r, y + 95.0), self.p.sub, LEFT)
            }
            None => self.text(&self.fonts.body, &model_detail(node, self.flags.lang), rect(l, y + 65.0, r, y + 83.0), self.p.sub, LEFT),
        }

        let (top, bottom) = (y + 98.0, y + 134.0);
        let full = rect(l, top, r, bottom);
        let local = self.flags.active_node == ActiveNode::Local;
        match snap.llm.state {
            LlmState::Offline if local => self.button(full, self.t.start_ollama, true, HitAction::ToggleOllama),
            LlmState::Offline => self.button(full, self.t.open_conn_settings, false, HitAction::OpenSettings),
            LlmState::Loading => {
                self.round(full, 10.0, self.p.fill);
                self.text(&self.fonts.strong, self.t.please_wait, full, self.p.dim, CENTER);
            }
            LlmState::Loaded if snap.llm.can_unload() => {
                let split = r - 96.0;
                self.button(rect(l, top, split - GAP, bottom), self.t.change_model, true, HitAction::OpenModels);
                self.button(rect(split, top, r, bottom), self.t.unload, false, HitAction::UnloadModel);
            }
            _ => self.button(full, self.t.select_model, true, HitAction::OpenModels),
        }
    }

    unsafe fn llm_compact(&mut self, y: f32, node: &Node) {
        self.round(rect(PAD, y, self.w - PAD, y + COMPACT_LLM_H), 14.0, self.p.card);
        self.status_line(y + 10.0, &node.snap);
        let title = rect(PAD + 16.0, y + 30.0, self.w - PAD - 16.0, y + 52.0);
        match node.notice() {
            Some(notice) => self.text(&self.fonts.body, notice, title, self.p.danger, LEFT),
            None => self.text(&self.fonts.title, &model_title(&node.snap, self.t), title, self.p.text, LEFT),
        }
    }

    unsafe fn metrics(&mut self, y: f32, node: &Node) -> windows::core::Result<()> {
        let (hw, history) = (&node.snap.hw, &node.history);
        let index = self.flags.gpu_index;
        let gpu = hw.gpus.get(index).cloned().unwrap_or_default();
        let gpu_detail = match (gpu.temp_c, gpu.vram_used_mb, gpu.vram_total_mb) {
            (Some(t), Some(v), _) => format!("{t}°C · {:.1}GB", gb(v)),
            (Some(t), None, _) => format!("{t}°C"),
            // 내장 GPU는 전용 메모리가 거의 없어 적지 않는다.
            (None, Some(v), Some(total)) if total >= 512 => format!("{:.1} / {:.0}GB", gb(v), gb(total)),
            _ if hw.gpus.is_empty() => self.t.not_detected.to_string(),
            _ => String::new(),
        };
        let gpu_label = match hw.gpus.len() {
            0 | 1 => "GPU".to_string(),
            n => format!("GPU {}/{n}", index + 1),
        };
        let cores = self.flags.lang.cores(&hw.cpu_sub);
        let memory = if hw.ram_total_mb > 0 {
            format!("{:.1} / {:.0}GB", gb(hw.ram_used_mb), gb(hw.ram_total_mb))
        } else {
            String::new()
        };
        let cells = [
            ("CPU".to_string(), Some(hw.cpu_pct), cores, history.points(|s| Some(s.cpu))),
            (self.t.memory.to_string(), Some(hw.ram_pct), memory, history.points(|s| Some(s.ram))),
            (gpu_label, gpu.pct, gpu_detail, history.points(|s| s.gpus.get(index).copied().flatten())),
        ];

        let width = (self.w - PAD * 2.0 - GAP * 2.0) / 3.0;
        for (i, (label, pct, detail, points)) in cells.iter().enumerate() {
            let x = PAD + i as f32 * (width + GAP);
            let (l, r) = (x + 12.0, x + width - 8.0);
            let value = pct.map_or("–".to_string(), |p| format!("{p}%"));
            let value_color = if pct.is_some() { self.p.text } else { self.p.dim };
            if self.flags.compact {
                self.round(rect(x, y, x + width, y + COMPACT_METRIC_H), 12.0, self.p.card);
                self.text(&self.fonts.small, label, rect(l, y + 7.0, r, y + 23.0), self.p.dim, LEFT);
                self.text(&self.fonts.title, &value, rect(l, y + 25.0, r, y + 45.0), value_color, LEFT);
            } else {
                let card = rect(x, y, x + width, y + METRIC_H);
                self.round(card, 14.0, self.p.card);
                self.text(&self.fonts.small, label, rect(l, y + 10.0, r, y + 26.0), self.p.dim, LEFT);
                self.text(&self.fonts.value, &value, rect(l, y + 26.0, r, y + 52.0), value_color, LEFT);
                self.graph(rect(l, y + 58.0, x + width - 12.0, y + 82.0), points)?;
                self.text(&self.fonts.small, detail, rect(l, y + 87.0, r, y + 104.0), self.p.dim, LEFT);
            }
            if i == 2 && hw.gpus.len() > 1 {
                let bottom = y + if self.flags.compact { COMPACT_METRIC_H } else { METRIC_H };
                self.hit(rect(x, y, x + width, bottom), HitAction::NextGpu);
            }
        }
        Ok(())
    }

    /// 최근 5분 그래프. 점은 0~1로 정규화되어 있고 x=1이 지금이다.
    unsafe fn graph(&self, r: D2D_RECT_F, points: &[(f32, f32)]) -> windows::core::Result<()> {
        let base = (D2D_POINT_2F { x: r.left, y: r.bottom }, D2D_POINT_2F { x: r.right, y: r.bottom });
        self.rt.DrawLine(base.0, base.1, self.paint_with(self.p.fill, 1.0), 1.0, None);
        let at: Vec<_> = points
            .iter()
            .map(|p| D2D_POINT_2F { x: r.left + (r.right - r.left) * p.0, y: r.bottom - (r.bottom - r.top) * p.1 })
            .collect();
        let (Some(first), Some(last)) = (at.first(), at.last()) else { return Ok(()) };

        let area = self.d2d.CreatePathGeometry()?;
        let sink = area.Open()?;
        sink.BeginFigure(D2D_POINT_2F { x: first.x, y: r.bottom }, D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLines(&at);
        sink.AddLine(D2D_POINT_2F { x: last.x, y: r.bottom });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        self.rt.FillGeometry(&area, self.paint_with(self.p.accent, 0.14), None);

        let line = self.d2d.CreatePathGeometry()?;
        let sink = line.Open()?;
        sink.BeginFigure(*first, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLines(&at);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        self.rt.DrawGeometry(&line, self.paint_with(self.p.accent, 1.0), 1.6, None);
        Ok(())
    }

    unsafe fn footer(&self, snaps: &Snapshots, node: &NodeSnapshot) {
        let (top, bottom) = (self.h - FOOTER_H, self.h);
        let own = format!(
            "v{}  ·  {} {:.0}MB",
            env!("CARGO_PKG_VERSION"),
            self.t.widget_label,
            snaps.local.snap.self_ram_kb as f64 / 1024.0
        );
        self.text(&self.fonts.small, &own, rect(PAD + 4.0, top, 185.0, bottom), self.p.dim, LEFT);
        if let Some(gpu) = node.hw.gpus.get(self.flags.gpu_index) {
            self.text(&self.fonts.small, &gpu.name, rect(185.0, top, self.w - PAD - 4.0, bottom), self.p.dim, RIGHT);
        }
    }

    unsafe fn model_sheet(&mut self, node: &NodeSnapshot) {
        let models = &node.llm.installed;
        let several_servers = models.iter().any(|m| m.provider != models[0].provider);
        let rows = models.iter().map(|m| {
            let size = m.size_gb_str();
            let info = if several_servers { format!("{}  ·  {size}", m.provider.label()) } else { size };
            let selected = node.llm.is_loaded(m);
            Row {
                dot: None,
                label: m.name.clone(),
                info: if selected { self.t.status_loaded.into() } else { info },
                selected,
                action: HitAction::PickModel(m.clone()),
            }
        });
        let info_w = if several_servers { 134.0 } else { 76.0 };
        let count = self.flags.lang.sheet_installed_count(models.len());
        self.sheet(self.t.select_model, &count, self.t.no_switchable_models, rows.collect(), info_w);
    }

    /// 장비마다 지금 쓰는 모델과 사용률을 한눈에 보여 준다.
    unsafe fn device_sheet(&mut self, snaps: &Snapshots) {
        let rows = devices(snaps).into_iter().map(|(id, node)| {
            let (snap, hw) = (&node.snap, &node.snap.hw);
            let usage = hw.gpu_pct.map_or(format!("CPU {}%", hw.cpu_pct), |p| format!("GPU {p}%"));
            let info = match snap.llm.state {
                _ if !snap.online => self.t.disconnected.to_string(),
                LlmState::Loaded => format!("{}  ·  {usage}", snap.llm.active_title().unwrap_or_default()),
                state => format!("{}  ·  {usage}", status(state, self.p, self.t).0),
            };
            Row {
                dot: Some(if snap.online { status(snap.llm.state, self.p, self.t).1 } else { self.p.dim }),
                label: snap.name.clone(),
                info,
                selected: id == self.flags.active_node,
                action: HitAction::SelectNode(id),
            }
        });
        let rows: Vec<_> = rows.collect();
        let count = self.flags.lang.devices_short_count(rows.len());
        self.sheet(self.t.select_device, &count, "", rows, 190.0);
    }

    /// 아래에서 올라온 목록. 바깥을 누르면 닫힌다.
    unsafe fn sheet(&mut self, title: &str, count: &str, empty: &str, items: Vec<Row>, info_w: f32) {
        let content = rect(0.0, HEADER_H, self.w, self.h);
        self.rt.FillRectangle(&content, self.paint_with(0x000000, if self.flags.dark { 0.55 } else { 0.38 }));
        self.hits.clear();
        self.hit(content, HitAction::CloseSheet);

        let total = items.len();
        let top = sheet_top(self.h, total);
        // 아래쪽 모서리는 창 밖으로 내보내 창의 둥근 모서리와 겹치지 않게 한다.
        self.round(rect(0.0, top, self.w, self.h + 20.0), 16.0, self.p.card);
        self.hit(rect(0.0, top, self.w, self.h), HitAction::Nothing);

        self.text(&self.fonts.title, title, rect(20.0, top + 8.0, 120.0, top + 44.0), self.p.text, LEFT);
        self.text(&self.fonts.small, count, rect(120.0, top + 8.0, self.w - 54.0, top + 44.0), self.p.dim, RIGHT);
        let close = rect(self.w - 46.0, top + 11.0, self.w - 16.0, top + 41.0);
        if self.hovered(&close) {
            self.round(close, 8.0, self.p.fill_hover);
        }
        self.text(&self.fonts.icon, glyph::CLOSE, close, self.p.sub, CENTER);
        self.hit(close, HitAction::CloseSheet);

        let first = top + SHEET_HEAD;
        if items.is_empty() {
            self.text(&self.fonts.body, empty, rect(20.0, first, self.w - 20.0, first + ROW_H), self.p.dim, LEFT);
        }
        for (i, row) in items.into_iter().skip(self.flags.sheet_offset).take(SHEET_ROWS).enumerate() {
            let y = first + i as f32 * ROW_H;
            let r = rect(10.0, y, self.w - 10.0, y + ROW_H - 2.0);
            if row.selected {
                self.round(r, 10.0, self.p.accent_soft);
            } else if self.hovered(&r) {
                self.round(r, 10.0, self.p.fill);
            }
            let mut left = 22.0;
            if let Some(c) = row.dot {
                self.dot(left + 3.5, y + 19.0, 3.5, c);
                left += 16.0;
            }
            let (font, label_c, info_c, right) = if row.selected {
                (&self.fonts.strong, self.p.accent_text, self.p.accent_text, self.w - 44.0)
            } else {
                (&self.fonts.body, self.p.text, self.p.dim, self.w - 24.0)
            };
            let split = right - info_w;
            self.text(font, &row.label, rect(left, r.top, split - 6.0, r.bottom), label_c, LEFT);
            self.text(&self.fonts.small, &row.info, rect(split, r.top, right, r.bottom), info_c, RIGHT);
            if row.selected {
                self.text(&self.fonts.icon, glyph::CHECK, rect(self.w - 40.0, r.top, self.w - 22.0, r.bottom), info_c, CENTER);
            }
            self.hit(r, row.action);
        }
        if total > SHEET_ROWS {
            let track = SHEET_ROWS as f32 * ROW_H - 2.0;
            let bar = track * SHEET_ROWS as f32 / total as f32;
            let at = first + track * self.flags.sheet_offset as f32 / total as f32;
            self.round(rect(self.w - 7.0, at, self.w - 4.0, at + bar), 1.5, self.p.fill_hover);
        }
    }
}

struct Row {
    dot: Option<u32>,
    label: String,
    info: String,
    selected: bool,
    action: HitAction,
}

/// 이 PC와 등록한 장비를 화면에 보이는 순서대로.
fn devices(snaps: &Snapshots) -> Vec<(ActiveNode, &Node)> {
    let remotes = snaps.remotes.iter().map(|(d, n)| (ActiveNode::Remote(device_id(d)), n));
    std::iter::once((ActiveNode::Local, &snaps.local)).chain(remotes).collect()
}

const SHEET_HEAD: f32 = 50.0;
const ROW_H: f32 = 40.0;

fn sheet_top(height: f32, rows: usize) -> f32 {
    height - (SHEET_HEAD + rows.clamp(1, SHEET_ROWS) as f32 * ROW_H + 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_fits_below_the_header() {
        let (_, h) = window_size(false, false, false);
        assert!(sheet_top(h, 99) >= HEADER_H);
    }

    /// 글자색과 바탕의 명도 대비가 WCAG AA(4.5:1)를 넘는지 확인한다.
    #[test]
    fn text_colors_meet_contrast() {
        let lum = |c: u32| {
            let f = |s: u32| {
                let v = ((c >> s) & 0xFF) as f64 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
        };
        let ratio = |a: u32, b: u32| {
            let (a, b) = (lum(a), lum(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for (name, p) in [("light", &LIGHT), ("dark", &DARK)] {
            for (what, fg, bg) in [
                ("text", p.text, p.card), ("sub", p.sub, p.card), ("dim", p.dim, p.card), ("dim on bg", p.dim, p.bg),
                ("tab", p.sub, p.track), ("selected tab", p.text, p.thumb), ("danger", p.danger, p.card), ("accent", p.accent_text, p.accent_soft),
                ("button", 0xFFFFFF, p.accent), ("wait", p.text, p.fill),
            ] {
                let r = ratio(fg, bg);
                assert!(r >= 4.5, "{name} {what}: {r:.2}");
            }
        }
    }
}
