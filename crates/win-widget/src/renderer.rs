//! Direct2D로 위젯을 그린다. 좌표는 배율 1 기준이고 실제 픽셀 변환은 렌더 타깃의 DPI에 맡긴다.

use crate::draw::*;
use crate::state::{device_id, ActiveNode, Node, Snapshots, Update};
use nody_pulse_core::i18n::{Lang, Text};
use nody_pulse_core::model::{InstalledModel, LlmState, NodeSnapshot};
use nody_pulse_core::monitor::Sample;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush, D2D1_CAP_STYLE_ROUND,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_STROKE_STYLE_PROPERTIES, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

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
    CleanMemory,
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
const WIDTH: f32 = 368.0;
const COMPACT_WIDTH: f32 = 296.0;
const PAD: f32 = 14.0;
const GAP: f32 = 10.0;
pub const HEADER_H: f32 = 46.0;
const BANNER_H: f32 = 44.0 + GAP;
const TABS_H: f32 = 36.0 + GAP;
const METRIC_H: f32 = 124.0;
const MODEL_H: f32 = 46.0;
const COMPACT_METRIC_H: f32 = 58.0;
const COMPACT_MODEL_H: f32 = 38.0;
/// 간단히 보기에서 모델 줄 아래에 더 두는 여백
const COMPACT_FOOT: f32 = 4.0;

// 상자 안 여백과 버튼 너비
const CARD_PAD: f32 = 13.0;
const PILL_EDGE: f32 = 7.0;
/// 메모리 이름과 정리 버튼 사이에 반드시 두는 거리
const PILL_GAP: f32 = 6.0;
const START_W: f32 = 120.0;
const LOADING_W: f32 = 100.0;
const UNLOAD_W: f32 = 88.0;
const BANNER_BTN_W: f32 = 112.0;
const SHEET_TITLE_W: f32 = 190.0;

/// 배율 1 기준 창 크기. 목록을 펼친 동안에만 아래로 늘어난다.
pub fn window_size(flags: &UiFlags, snaps: &Snapshots) -> (f32, f32) {
    let extra = if snaps.remotes.is_empty() { 0.0 } else { TABS_H } + if snaps.update == Update::None { 0.0 } else { BANNER_H };
    if flags.compact {
        return (COMPACT_WIDTH, HEADER_H + COMPACT_METRIC_H + COMPACT_MODEL_H + COMPACT_FOOT + extra);
    }
    let base = HEADER_H + METRIC_H + GAP + MODEL_H + PAD + extra;
    let sheet = match flags.sheet {
        Sheet::None => 0.0,
        sheet => {
            let foot = sheet == Sheet::Models && snaps.node(flags.active_node).snap.llm.can_unload();
            HEADER_H + GAP + sheet_height(sheet.len(snaps, flags.active_node), foot)
        }
    };
    (WIDTH, base.max(sheet))
}

pub struct PulseRenderer {
    d2d: ID2D1Factory,
    target: Option<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)>,
    fonts: Fonts,
    fonts_lang: Lang,
    memory: MemoryHeader,
    /// 그래프 선의 둥근 끝
    stroke: ID2D1StrokeStyle,
    hits: Vec<(D2D_RECT_F, HitAction)>,
    /// 그래프 좌표. 그릴 때마다 새로 만들지 않고 다시 쓴다.
    graph_pts: Vec<D2D_POINT_2F>,
}

impl PulseRenderer {
    pub fn new(lang: Lang) -> windows::core::Result<Self> {
        let fonts = Fonts::new(lang)?;
        let round = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            ..Default::default()
        };
        let d2d: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        Ok(Self {
            stroke: unsafe { d2d.CreateStrokeStyle(&round, None)? },
            d2d,
            target: None,
            memory: memory_header(&fonts, lang.text()),
            fonts,
            fonts_lang: lang,
            hits: Vec::with_capacity(24),
            graph_pts: Vec::new(),
        })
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
            self.memory = memory_header(&self.fonts, flags.lang.text());
        }
        let (rt, brush) = self.ensure_target(hwnd, size, scale).inspect_err(|_| self.target = None)?;
        let node = snaps.node(flags.active_node);
        flags.gpu_index %= node.snap.hw.gpus.len().max(1);
        flags.sheet_offset = flags.sheet_offset.min(flags.sheet.len(snaps, flags.active_node).saturating_sub(SHEET_ROWS));

        let mut ui = Ui {
            c: Canvas { rt: &rt, brush: &brush, fonts: &self.fonts, p: if flags.dark { &DARK } else { &LIGHT } },
            d2d: &self.d2d,
            t: flags.lang.text(),
            flags,
            w: size.0 as f32 / scale,
            h: size.1 as f32 / scale,
            hits: std::mem::take(&mut self.hits),
            memory: self.memory,
            stroke: &self.stroke,
            pts: &mut self.graph_pts,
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
fn model_detail(node: &NodeSnapshot, lang: Lang) -> String {
    let memory = match (node.llm.vram_used_mb, node.hw.vram_total_mb) {
        (0, _) => String::new(),
        (used, Some(total)) if total > 0 => format!("VRAM {:.1} / {:.1}GB", gb(used), gb(total)),
        (used, _) => format!("VRAM {:.1}GB", gb(used)),
    };
    let until = node.llm.ttl_label.strip_prefix('~').map(|t| lang.until_time(t));
    [Some(memory), until].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ")
}

/// 메모리 상자 머리줄에 나란히 놓는 이름과 정리 버튼
#[derive(Debug, Clone, Copy)]
struct MemoryHeader {
    label: &'static str,
    pill_w: f32,
}

fn metric_width(window: f32) -> f32 {
    (window - PAD * 2.0 - GAP * 2.0) / 3.0
}

/// "Speicher"처럼 긴 이름이 버튼과 함께 들어가지 않으면 잘라 내지 않고 RAM으로 줄인다.
fn memory_header(fonts: &Fonts, t: &Text) -> MemoryHeader {
    let pill_w = (fonts.width(&fonts.tiny, t.clean) + 14.0).ceil().max(34.0);
    let room = metric_width(WIDTH) - CARD_PAD - PILL_GAP - pill_w - PILL_EDGE;
    MemoryHeader { label: if fonts.width(&fonts.small, t.memory) <= room { t.memory } else { "RAM" }, pill_w }
}

impl MemoryHeader {
    /// 왼쪽이 `x`, 위가 `y`인 상자에서 이름과 버튼이 놓이는 자리
    fn rects(self, x: f32, y: f32) -> (D2D_RECT_F, D2D_RECT_F) {
        let right = x + metric_width(WIDTH) - PILL_EDGE;
        let pill = rect(right - self.pill_w, y + 8.0, right, y + 30.0);
        (rect(x + CARD_PAD, y + 11.0, pill.left - PILL_GAP, y + 27.0), pill)
    }
}

/// 한 번 그리는 동안 쓰는 도구 묶음.
struct Ui<'a> {
    c: Canvas<'a>,
    d2d: &'a ID2D1Factory,
    t: &'static Text,
    flags: &'a UiFlags,
    w: f32,
    h: f32,
    hits: Vec<(D2D_RECT_F, HitAction)>,
    memory: MemoryHeader,
    stroke: &'a ID2D1StrokeStyle,
    pts: &'a mut Vec<D2D_POINT_2F>,
}

impl<'a> std::ops::Deref for Ui<'a> {
    type Target = Canvas<'a>;
    fn deref(&self) -> &Canvas<'a> {
        &self.c
    }
}

impl Ui<'_> {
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
            self.metrics(y, node)?;
            self.model_line(rect(PAD, y + COMPACT_METRIC_H, self.w - PAD, y + COMPACT_METRIC_H + COMPACT_MODEL_H), node);
        } else {
            self.metrics(y, node)?;
            let row = rect(PAD, y + METRIC_H + GAP, self.w - PAD, y + METRIC_H + GAP + MODEL_H);
            // 오류 문구는 밝은 바탕에서만 대비가 충분해 강조하지 않는다.
            let hover = node.notice().is_none() && self.hovered(&row);
            self.card(row, 14.0, if hover { self.p.fill_hover } else { self.p.card });
            self.model_line(row, node);
            match self.flags.sheet {
                Sheet::None => {}
                Sheet::Models => self.model_sheet(&node.snap),
                Sheet::Devices => self.device_sheet(snaps),
            }
        }
        self.header();

        // 밝은 배경화면 위에서도 창 경계가 보이게 한다.
        self.outline(rect(0.5, 0.5, self.w - 0.5, self.h - 0.5), 8.0, self.p.edge, 1.0);
        Ok(())
    }

    unsafe fn header(&mut self) {
        self.hit(rect(0.0, 0.0, self.w, HEADER_H), HitAction::DragHeader);
        self.text(&self.fonts.title, "Nody Pulse", rect(PAD + 2.0, 0.0, 150.0, HEADER_H), self.p.text, LEFT);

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
            let r = rect(right - 28.0, 9.0, right, 37.0);
            if self.hovered(&r) {
                self.round(r, 8.0, self.p.fill_hover);
                tip = Some((right, label));
            }
            self.text(&self.fonts.icon, icon, r, if on { self.p.accent_text } else { self.p.sub }, CENTER);
            self.hit(r, action);
        }
        // 아이콘만으로는 뜻을 알기 어려워 올려 두면 이름을 보여 준다.
        if let Some((right, label)) = tip {
            let width = self.fonts.width(&self.fonts.small, label).ceil() + 20.0;
            let left = (right - 14.0 - width / 2.0).min(self.w - 8.0 - width).max(8.0);
            let r = rect(left, 42.0, left + width, 66.0);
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
        let split = self.w - PAD - 7.0 - BANNER_BTN_W;
        self.text(&self.fonts.strong, &text, rect(PAD + CARD_PAD, y, split - 8.0, y + 44.0), self.p.accent_text, LEFT);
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
                self.card(r, 9.0, self.p.thumb);
            }
            let c = if on { self.p.text } else { self.p.sub };
            self.text(&self.fonts.strong, &node.snap.name, rect(r.left + 16.0, r.top, r.right - 16.0, r.bottom), c, CENTER);
            if *id != ActiveNode::Local {
                self.dot(r.right - 10.0, middle, 3.0, if node.snap.online { self.p.good } else { self.p.dim });
            }
            self.hit(r, HitAction::SelectNode(*id));
        }
    }

    /// 모델은 자주 볼 정보가 아니라서 한 줄로만 보여 주고, 누르면 목록을 연다.
    unsafe fn model_line(&mut self, r: D2D_RECT_F, node: &Node) {
        let snap = &node.snap;
        let state = snap.llm.state;
        let local = self.flags.active_node == ActiveNode::Local;
        let middle = (r.top + r.bottom) / 2.0;
        let compact = self.flags.compact;
        let left = r.left + if compact { 4.0 } else { 16.0 };
        let mut right = r.right - if compact { 2.0 } else { 14.0 };

        let offline_remote = state == LlmState::Offline && !local;
        self.hit(r, match state {
            LlmState::Loading => HitAction::Nothing,
            LlmState::Offline => HitAction::OpenSettings,
            _ => HitAction::OpenModels,
        });
        if let Some((text, ok)) = node.notice() {
            self.dot(left + 4.0, middle, 4.0, if ok { self.p.good } else { self.p.danger });
            let c = if ok { self.p.text } else { self.p.danger };
            let at = rect(left + 18.0, r.top + 4.0, right, r.bottom - 4.0);
            if compact {
                self.text(&self.fonts.small, text, at, c, LEFT);
            } else {
                self.text(&self.fonts.notice, &self.fonts.wrap_note(text, at.right - at.left), at, c, LEFT);
            }
            return;
        }
        if state == LlmState::Offline && local && !compact {
            let b = rect(r.right - 8.0 - START_W, middle - 15.0, r.right - 8.0, middle + 15.0);
            self.button(b, self.t.start_ollama, false, HitAction::ToggleOllama);
            right = b.left - 8.0;
        } else if state == LlmState::Loading {
            self.text(&self.fonts.small, self.t.status_loading, rect(right - LOADING_W, r.top, right, r.bottom), self.p.sub, RIGHT);
            right -= LOADING_W + 6.0;
        } else {
            self.text(&self.fonts.icon, glyph::RIGHT, rect(right - 14.0, r.top, right, r.bottom), self.p.sub, CENTER);
            right -= 22.0;
        }
        self.dot(left + 4.0, middle, 4.0, status(state, self.p, self.t).1);
        let title = match &node.error {
            Some(why) if offline_remote => why.clone(),
            _ => model_title(snap, self.t),
        };
        let font = if compact { &self.fonts.small } else { &self.fonts.body };
        let c = if matches!(state, LlmState::Loaded | LlmState::Loading) { self.p.text } else { self.p.sub };
        self.text(font, &title, rect(left + 18.0, r.top, right, r.bottom), c, LEFT);
    }

    unsafe fn metrics(&mut self, y: f32, node: &Node) -> windows::core::Result<()> {
        let hw = &node.snap.hw;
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
        type Pick = fn(&Sample, usize) -> Option<u8>;
        let cells: [(u32, &str, Option<u8>, String, Pick); 3] = [
            (self.p.cpu, "CPU", Some(hw.cpu_pct), cores, |s, _| Some(s.cpu)),
            (self.p.ram, self.memory.label, Some(hw.ram_pct), memory, |s, _| Some(s.ram)),
            (self.p.gpu, &gpu_label, gpu.pct, gpu_detail, |s, i| s.gpus.get(i).copied().flatten()),
        ];

        let width = metric_width(self.w);
        for (i, (line, label, pct, detail, pick)) in cells.iter().enumerate() {
            let x = PAD + i as f32 * (width + GAP);
            let value = pct.map_or("–".to_string(), |p| format!("{p}%"));
            let value_color = if pct.is_some() { self.p.text } else { self.p.dim };
            if self.flags.compact {
                let (l, r) = (x + 11.0, x + width - 6.0);
                self.card(rect(x, y, x + width, y + COMPACT_METRIC_H), 12.0, self.p.card);
                self.text(&self.fonts.small, label, rect(l, y + 9.0, r, y + 25.0), self.p.dim, LEFT);
                self.text(&self.fonts.compact_value, &value, rect(l, y + 27.0, r, y + 49.0), value_color, LEFT);
            } else {
                let (l, r) = (x + CARD_PAD, x + width - 8.0);
                self.card(rect(x, y, x + width, y + METRIC_H), 16.0, self.p.card);
                // 비우기는 이 PC에서만 할 수 있다.
                let mut label_r = rect(l, y + 11.0, r, y + 27.0);
                if i == 1 && self.flags.active_node == ActiveNode::Local {
                    let (at, pill) = self.memory.rects(x, y);
                    label_r = at;
                    self.round(pill, 11.0, if self.hovered(&pill) { self.p.fill_hover } else { self.p.fill });
                    self.text(&self.fonts.tiny, self.t.clean, pill, self.p.accent_text, CENTER);
                    self.hit(pill, HitAction::CleanMemory);
                }
                self.text(&self.fonts.small, label, label_r, self.p.dim, LEFT);
                // 큰 숫자는 글자 왼쪽 여백만큼 밀려 보여 1px 당긴다.
                self.text(&self.fonts.value, &value, rect(l - 1.0, y + 28.0, x + width, y + 62.0), value_color, LEFT);
                let points = node.history.points(move |s| pick(s, index));
                self.graph(rect(l, y + 68.0, x + width - CARD_PAD - 2.0, y + 94.0), points, *line)?;
                self.text(&self.fonts.small, detail, rect(l, y + 98.0, r, y + 114.0), self.p.dim, LEFT);
            }
            if i == 2 && hw.gpus.len() > 1 {
                let bottom = y + if self.flags.compact { COMPACT_METRIC_H } else { METRIC_H };
                self.hit(rect(x, y, x + width, bottom), HitAction::NextGpu);
            }
        }
        Ok(())
    }

    /// 최근 5분 그래프. 점은 0~1로 정규화되어 있고 x=1이 지금이다.
    unsafe fn graph(&mut self, r: D2D_RECT_F, points: impl Iterator<Item = (f32, f32)>, rgb: u32) -> windows::core::Result<()> {
        self.line(r.left, r.right, r.bottom);
        self.pts.clear();
        self.pts.extend(points.map(|p| D2D_POINT_2F { x: r.left + (r.right - r.left) * p.0, y: r.bottom - (r.bottom - r.top) * p.1 }));
        let (Some(first), Some(last)) = (self.pts.first().copied(), self.pts.last().copied()) else { return Ok(()) };

        if self.pts.len() > 1 {
            let area = self.d2d.CreatePathGeometry()?;
            let sink = area.Open()?;
            sink.BeginFigure(D2D_POINT_2F { x: first.x, y: r.bottom }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(self.pts);
            sink.AddLine(D2D_POINT_2F { x: last.x, y: r.bottom });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.rt.FillGeometry(&area, self.paint_with(rgb, self.p.area), None);

            let line = self.d2d.CreatePathGeometry()?;
            let sink = line.Open()?;
            sink.BeginFigure(first, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(self.pts);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.rt.DrawGeometry(&line, self.paint_with(rgb, 1.0), 2.0, self.stroke);
        }
        // 기록이 한두 개뿐이어도 지금 값이 어디인지 보이게 한다.
        self.glow(last.x, last.y, 5.0, rgb, 0.22);
        self.dot(last.x, last.y, 2.5, rgb);
        Ok(())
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
        let info_w = if several_servers { 140.0 } else { 82.0 };
        let count = self.flags.lang.sheet_installed_count(models.len());
        let foot = node.llm.can_unload().then(|| model_detail(node, self.flags.lang));
        self.sheet(self.t.select_model, &count, self.t.no_switchable_models, rows.collect(), info_w, foot);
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
        self.sheet(self.t.select_device, &count, "", rows, 190.0, None);
    }

    /// 아래에서 올라온 목록. 바깥을 누르면 닫힌다.
    unsafe fn sheet(&mut self, title: &str, count: &str, empty: &str, items: Vec<Row>, info_w: f32, foot: Option<String>) {
        let content = rect(0.0, HEADER_H, self.w, self.h);
        self.rt.FillRectangle(&content, self.paint_with(0x000000, if self.flags.dark { 0.55 } else { 0.38 }));
        self.hits.clear();
        self.hit(content, HitAction::CloseSheet);

        let total = items.len();
        let top = self.h - sheet_height(total, foot.is_some());
        // 아래쪽 모서리는 창 밖으로 내보내 창의 둥근 모서리와 겹치지 않게 한다.
        self.round(rect(0.0, top, self.w, self.h + 20.0), 16.0, self.p.card);
        self.hit(rect(0.0, top, self.w, self.h), HitAction::Nothing);

        let head = |left: f32, right: f32| rect(left, top + 1.0, right, top + SHEET_HEAD);
        self.text(&self.fonts.title, title, head(20.0, 20.0 + SHEET_TITLE_W), self.p.text, LEFT);
        self.text(&self.fonts.small, count, head(20.0 + SHEET_TITLE_W, self.w - 50.0), self.p.dim, RIGHT);
        let close = rect(self.w - 42.0, top + 12.0, self.w - PAD, top + 40.0);
        if self.hovered(&close) {
            self.round(close, 8.0, self.p.fill_hover);
        }
        self.text(&self.fonts.icon, glyph::CLOSE, close, self.p.sub, CENTER);
        self.hit(close, HitAction::CloseSheet);
        self.line(0.0, self.w, top + SHEET_HEAD);

        let first = top + SHEET_HEAD + SHEET_PAD;
        if items.is_empty() {
            self.text(&self.fonts.body, empty, rect(20.0, first, self.w - 20.0, first + ROW_H), self.p.dim, LEFT);
        }
        for (i, row) in items.into_iter().skip(self.flags.sheet_offset).take(SHEET_ROWS).enumerate() {
            let y = first + i as f32 * ROW_H;
            let r = rect(10.0, y + 1.0, self.w - 10.0, y + ROW_H - 1.0);
            if row.selected {
                self.round(r, 10.0, self.p.accent_soft);
            } else if self.hovered(&r) {
                self.round(r, 10.0, self.p.fill);
            }
            let mut left = 20.0;
            if let Some(c) = row.dot {
                self.dot(left + 4.0, y + ROW_H / 2.0, 4.0, c);
                left += 18.0;
            }
            let (font, label_c, info_c, right) = if row.selected {
                (&self.fonts.strong, self.p.accent_text, self.p.accent_text, self.w - 42.0)
            } else {
                (&self.fonts.body, self.p.text, self.p.dim, self.w - 22.0)
            };
            let split = right - info_w;
            self.text(font, &row.label, rect(left, r.top, split - 6.0, r.bottom), label_c, LEFT);
            self.text(&self.fonts.small, &row.info, rect(split, r.top, right, r.bottom), info_c, RIGHT);
            if row.selected {
                self.text(&self.fonts.icon, glyph::CHECK, rect(self.w - 38.0, r.top, self.w - 20.0, r.bottom), info_c, CENTER);
            }
            self.hit(r, row.action);
        }
        if let Some(detail) = foot {
            let y = self.h - SHEET_FOOT;
            self.line(0.0, self.w, y);
            let b = rect(self.w - PAD - UNLOAD_W, y + 9.0, self.w - PAD, y + 39.0);
            self.text(&self.fonts.small, &detail, rect(20.0, b.top, b.left - 8.0, b.bottom), self.p.dim, LEFT);
            self.button(b, self.t.unload, false, HitAction::UnloadModel);
        }
        if total > SHEET_ROWS {
            let track = SHEET_ROWS as f32 * ROW_H;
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

const SHEET_HEAD: f32 = 52.0;
/// 구분선과 목록 사이, 목록과 아래쪽 사이
const SHEET_PAD: f32 = 6.0;
const ROW_H: f32 = 42.0;

/// 아래에 내리기 버튼이 있는 줄
const SHEET_FOOT: f32 = 48.0;

fn sheet_height(rows: usize, foot: bool) -> f32 {
    SHEET_HEAD + SHEET_PAD * 2.0 + rows.clamp(1, SHEET_ROWS) as f32 * ROW_H + if foot { SHEET_FOOT } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_holds_only_the_visible_rows() {
        assert_eq!(sheet_height(0, false), sheet_height(1, false));
        assert_eq!(sheet_height(99, true), sheet_height(SHEET_ROWS, true));
    }

    /// REG-005: 어느 언어에서도 메모리 이름과 정리 버튼이 겹치거나 잘리지 않아야 한다.
    #[test]
    fn memory_label_never_touches_the_clean_pill() {
        for lang in Lang::ALL {
            let (fonts, t) = (Fonts::new(lang).unwrap(), lang.text());
            let m = memory_header(&fonts, t);
            let (label, pill) = m.rects(100.0, 0.0);
            let drawn = label.left + fonts.width(&fonts.small, m.label);
            println!("{lang:?}: {} {:.1} | {} {:.1}", m.label, drawn - label.left, t.clean, m.pill_w);
            assert!(drawn <= label.right && drawn + PILL_GAP <= pill.left, "{lang:?}: 이름 끝 {drawn}, 버튼 시작 {}", pill.left);
            assert!(fonts.width(&fonts.tiny, t.clean) + 10.0 <= pill.right - pill.left, "{lang:?}: 버튼 글자가 넘침");
            assert!(pill.right <= 100.0 + metric_width(WIDTH) - 6.0, "{lang:?}: 버튼이 상자 밖으로 나감");
        }
    }

    /// REG-005: 위젯의 고정 너비 칸에 들어가는 문구를 모든 언어의 실제 글꼴로 잰다.
    #[test]
    fn widget_labels_fit_in_every_language() {
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let (f, t) = (Fonts::new(lang).unwrap(), lang.text());
            let card = metric_width(WIDTH) - CARD_PAD - 8.0;
            let row = WIDTH - PAD * 2.0 - 16.0 - 18.0;
            let compact_row = COMPACT_WIDTH - PAD * 2.0 - 4.0 - 18.0 - 2.0 - 22.0;
            let banner = WIDTH - PAD * 2.0 - 7.0 - BANNER_BTN_W - 8.0 - CARD_PAD;
            let count = WIDTH - 50.0 - 20.0 - SHEET_TITLE_W;
            let compact_label = metric_width(COMPACT_WIDTH) - 11.0 - 6.0;
            for (what, font, text, room) in [
                ("코어 수", &f.small, lang.cores("128 cores"), card),
                ("메모리 크기", &f.small, "128.0 / 256GB".into(), card),
                ("GPU 온도", &f.small, "100°C · 23.9GB".into(), card),
                ("GPU 없음", &f.small, t.not_detected.into(), card),
                ("측정값", &f.value, "100%".into(), card + 8.0),
                ("간단히 보기 이름", &f.small, memory_header(&f, t).label.into(), compact_label),
                ("간단히 보기 측정값", &f.compact_value, "100%".into(), compact_label),
                ("올린 모델 없음", &f.body, t.no_loaded_model.into(), row - 14.0 - 22.0),
                ("LLM 없음", &f.body, t.no_llm_running.into(), row - 8.0 - START_W - 8.0),
                ("장비 꺼짐", &f.body, t.device_offline.into(), row - 14.0 - 22.0),
                ("간단히 보기 LLM 없음", &f.small, t.no_llm_running.into(), compact_row),
                ("Ollama 켜기", &f.strong, t.start_ollama.into(), START_W - 16.0),
                ("불러오는 중", &f.small, t.status_loading.into(), LOADING_W),
                ("목록 제목", &f.title, t.select_model.into(), SHEET_TITLE_W),
                ("장비 제목", &f.title, t.select_device.into(), SHEET_TITLE_W),
                ("목록 개수", &f.small, lang.sheet_installed_count(128), count),
                ("장비 개수", &f.small, lang.devices_short_count(128), count),
                ("빈 목록", &f.body, t.no_switchable_models.into(), WIDTH - 40.0),
                ("사용 중", &f.small, t.status_loaded.into(), 82.0),
                ("모델 크기", &f.small, "LM Studio  ·  120.5 GB".into(), 140.0),
                ("연결 안 됨", &f.small, t.disconnected.into(), 190.0),
                ("내리기", &f.strong, t.unload.into(), UNLOAD_W - 16.0),
                ("업데이트 안내", &f.strong, lang.update_ready("v10.10.10"), banner),
                ("새 버전 안내", &f.strong, lang.update_manual("v10.10.10"), banner),
                ("다시 시작", &f.strong, t.restart.into(), BANNER_BTN_W - 12.0),
                ("내려받기", &f.strong, t.download.into(), BANNER_BTN_W - 12.0),
                ("장비 막대", &f.small, lang.devices_bar_count(128), 134.0 - PAD - 32.0),
            ] {
                let w = f.width(font, &text);
                if w > room {
                    bad.push(format!("{lang:?} {what}: {text} ({w:.1} > {room:.1})"));
                }
            }
        }
        assert!(bad.is_empty(), "잘린 글자:\n{}", bad.join("\n"));
    }

    /// REG-007: 간단히 보기의 모델 줄이 아래 테두리에 붙지 않아야 한다.
    #[test]
    fn compact_model_line_keeps_a_bottom_margin() {
        let model_bottom = HEADER_H + COMPACT_METRIC_H + COMPACT_MODEL_H;
        let window = model_bottom + COMPACT_FOOT;
        for lang in Lang::ALL {
            let f = Fonts::new(lang).unwrap();
            let text_h = f.measure(&f.small, lang.text().no_llm_running, 4000.0).1;
            let text_bottom = model_bottom - (COMPACT_MODEL_H - text_h) / 2.0;
            assert!(window - text_bottom >= 10.0, "{lang:?}: 아래 여백 {}", window - text_bottom);
        }
        // 두 줄짜리 안내도 상자 안에 여백을 두고 들어간다.
        assert!(NOTICE_LINE * 2.0 <= MODEL_H - 8.0);
    }
}
