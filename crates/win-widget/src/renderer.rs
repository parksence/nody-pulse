use crate::state::{ActiveNode, Snapshots};
use nody_pulse_core::model::{InstalledModel, LlmState};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_DRAW_TEXT_OPTIONS_CLIP,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitAction {
    DragHeader,
    ToggleCompact,
    TogglePin,
    ToggleLock,
    HideToTray,
    SelectNode(ActiveNode),
    ToggleModelMenu,
    PickModel(InstalledModel),
    NextGpu,
    UnloadModel,
    ToggleOllama,
}

#[derive(Debug, Clone)]
pub struct HitRegion {
    pub rect: D2D_RECT_F,
    pub action: HitAction,
}

#[derive(Debug, Clone)]
pub struct UiFlags {
    pub active_node: ActiveNode,
    pub compact: bool,
    pub pinned: bool,
    pub locked: bool,
    pub model_menu_open: bool,
    /// 모델 목록에서 맨 위에 보이는 항목
    pub menu_offset: usize,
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
            model_menu_open: false,
            menu_offset: 0,
            gpu_index: 0,
            hover_x: -1.0,
            hover_y: -1.0,
        }
    }
}

/// 모델 목록에 한 번에 보이는 줄 수. 나머지는 휠로 넘긴다.
pub const MENU_ROWS: usize = 5;
const TABS_H: f32 = 34.0;

/// 배율 1 기준 창 크기.
pub fn window_size(compact: bool, has_remote: bool) -> (f32, f32) {
    let tabs = if has_remote { TABS_H } else { 0.0 };
    if compact {
        (286.0, 222.0 + tabs)
    } else {
        (356.0, 374.0 + tabs)
    }
}

pub struct PulseRenderer {
    d2d: ID2D1Factory,
    rt: Option<ID2D1HwndRenderTarget>,
    fmt_title: IDWriteTextFormat,
    fmt_label: IDWriteTextFormat,
    fmt_mono: IDWriteTextFormat,
    fmt_mono_bold: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_val: IDWriteTextFormat,
    pub hit_regions: Vec<HitRegion>,
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

fn pt_in_rect(x: f32, y: f32, r: &D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn make_format(
    dw: &IDWriteFactory,
    font: PCWSTR,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fmt = dw.CreateTextFormat(
            font,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("ko-KR"),
        )?;
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        // 칸보다 긴 글자는 잘라 내지 않고 말줄임표로 끝낸다.
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        let _ = fmt.SetTrimming(&trim, &dw.CreateEllipsisTrimmingSign(&fmt)?);
        Ok(fmt)
    }
}

impl PulseRenderer {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let ui_font = w!("Malgun Gothic");
            let mono_font = w!("Cascadia Mono");

            let fmt_title = make_format(&dwrite, ui_font, 12.5, DWRITE_FONT_WEIGHT_BOLD)?;
            let fmt_label = make_format(&dwrite, ui_font, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_mono = make_format(&dwrite, mono_font, 11.0, DWRITE_FONT_WEIGHT_NORMAL)?;
            let fmt_mono_bold = make_format(&dwrite, mono_font, 12.0, DWRITE_FONT_WEIGHT_BOLD)?;
            let fmt_small = make_format(&dwrite, ui_font, 10.5, DWRITE_FONT_WEIGHT_NORMAL)?;
            let fmt_btn = make_format(&dwrite, ui_font, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_val = make_format(&dwrite, mono_font, 13.0, DWRITE_FONT_WEIGHT_BOLD)?;

            Ok(Self {
                d2d,
                rt: None,
                fmt_title,
                fmt_label,
                fmt_mono,
                fmt_mono_bold,
                fmt_small,
                fmt_btn,
                fmt_val,
                hit_regions: Vec::with_capacity(24),
            })
        }
    }

    /// 좌표는 배율 1 기준으로 쓰고, 실제 픽셀 변환은 렌더 타깃의 DPI에 맡긴다.
    fn ensure_target(&mut self, hwnd: HWND, size: (u32, u32), scale: f32) -> windows::core::Result<()> {
        let (width, height) = size;
        let dpi = 96.0 * scale;
        unsafe {
            if let Some(rt) = &self.rt {
                rt.Resize(&D2D_SIZE_U { width, height })?;
                rt.SetDpi(dpi, dpi);
                return Ok(());
            }
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width, height },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            self.rt = Some(self.d2d.CreateHwndRenderTarget(&props, &hwnd_props)?);
            Ok(())
        }
    }

    fn discard_target(&mut self) {
        self.rt = None;
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<HitAction> {
        // 뒤에서부터 검사해 드롭다운 팝오버가 항상 최우선으로 클릭되도록 한다.
        for r in self.hit_regions.iter().rev() {
            if pt_in_rect(x, y, &r.rect) {
                return Some(r.action.clone());
            }
        }
        None
    }

    pub fn paint(
        &mut self,
        hwnd: HWND,
        size: (u32, u32),
        scale: f32,
        snaps: &Snapshots,
        flags: &mut UiFlags,
    ) -> windows::core::Result<()> {
        if let Err(e) = self.ensure_target(hwnd, size, scale) {
            self.discard_target();
            return Err(e);
        }
        let Some(rt) = self.rt.clone() else {
            return Ok(());
        };

        self.hit_regions.clear();
        let w = size.0 as f32 / scale;
        let h = size.1 as f32 / scale;

        let current = snaps.node(flags.active_node);
        let node = &current.snap;
        let gpu_count = node.hw.gpus.len().max(1);
        flags.gpu_index %= gpu_count;
        flags.menu_offset = flags.menu_offset.min(node.llm.installed.len().saturating_sub(MENU_ROWS));
        let flags: &UiFlags = flags;

        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&rgba(14, 19, 29, 0.94)));

            let b_border = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.11), None)?;
            let b_head = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.03), None)?;
            let b_card = rt.CreateSolidColorBrush(&rgba(9, 13, 22, 0.68), None)?;
            let b_card_border = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.08), None)?;
            let b_text = rt.CreateSolidColorBrush(&rgba(241, 245, 249, 1.0), None)?;
            let b_muted = rt.CreateSolidColorBrush(&rgba(148, 163, 184, 1.0), None)?;
            let b_dim = rt.CreateSolidColorBrush(&rgba(100, 116, 139, 1.0), None)?;
            let b_blue = rt.CreateSolidColorBrush(&rgba(59, 130, 246, 1.0), None)?;
            let b_blue_soft = rt.CreateSolidColorBrush(&rgba(37, 99, 235, 0.24), None)?;
            let b_blue_text = rt.CreateSolidColorBrush(&rgba(147, 197, 253, 1.0), None)?;
            let b_green = rt.CreateSolidColorBrush(&rgba(34, 197, 94, 1.0), None)?;
            let b_green_soft = rt.CreateSolidColorBrush(&rgba(34, 197, 94, 0.18), None)?;
            let b_green_text = rt.CreateSolidColorBrush(&rgba(74, 222, 128, 1.0), None)?;
            let b_amber_soft = rt.CreateSolidColorBrush(&rgba(251, 191, 36, 0.18), None)?;
            let b_amber_text = rt.CreateSolidColorBrush(&rgba(251, 191, 36, 1.0), None)?;
            let b_red_soft = rt.CreateSolidColorBrush(&rgba(244, 63, 94, 0.16), None)?;
            let b_red_text = rt.CreateSolidColorBrush(&rgba(253, 164, 175, 1.0), None)?;
            let b_purple = rt.CreateSolidColorBrush(&rgba(139, 92, 246, 1.0), None)?;
            let b_purple_soft = rt.CreateSolidColorBrush(&rgba(139, 92, 246, 0.2), None)?;
            let b_btn = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.06), None)?;
            let b_btn_hover = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.13), None)?;
            let b_bar_bg = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.08), None)?;
            let b_sky = rt.CreateSolidColorBrush(&rgba(56, 189, 248, 1.0), None)?;

            // 외곽 미세 보더
            let outer = D2D1_ROUNDED_RECT {
                rect: rect(0.5, 0.5, w - 0.5, h - 0.5),
                radiusX: 12.0,
                radiusY: 12.0,
            };
            rt.DrawRoundedRectangle(&outer, &b_border, 1.0, None);

            // 1. 헤더 (38px)
            let head_r = rect(0.0, 0.0, w, 38.0);
            rt.FillRectangle(&head_r, &b_head);
            rt.DrawLine(
                D2D_POINT_2F { x: 0.0, y: 38.0 },
                D2D_POINT_2F { x: w, y: 38.0 },
                &b_card_border,
                1.0,
                None,
            );
            self.hit_regions.push(HitRegion {
                rect: rect(0.0, 0.0, w - 138.0, 38.0),
                action: HitAction::DragHeader,
            });

            // 라이브 도트
            let dot_brush = match node.llm.state {
                LlmState::Loaded => &b_green,
                LlmState::Loading => &b_sky,
                LlmState::Idle => &b_amber_text,
                LlmState::Offline => &b_dim,
            };
            rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 17.0, y: 19.0 },
                    radiusX: 3.8,
                    radiusY: 3.8,
                },
                dot_brush,
            );
            draw_text(&rt, &self.fmt_title, "Nody Pulse", rect(27.0, 0.0, 140.0, 38.0), &b_text, DWRITE_TEXT_ALIGNMENT_LEADING);

            // 우측 헤더 버튼: [Mini] [Pin] [×]
            let r_hide = rect(w - 30.0, 7.0, w - 8.0, 31.0);
            let r_pin = rect(w - 68.0, 7.0, w - 34.0, 31.0);
            let r_mini = rect(w - 112.0, 7.0, w - 72.0, 31.0);

            draw_pill_btn(&rt, &self.fmt_btn, r_mini, if flags.compact { "Full" } else { "Mini" }, flags.compact, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_text, &b_blue_text);
            draw_pill_btn(&rt, &self.fmt_btn, r_pin, "Pin", flags.pinned, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_text, &b_blue_text);
            draw_pill_btn(&rt, &self.fmt_btn, r_hide, "×", false, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_muted, &b_text);

            self.hit_regions.push(HitRegion { rect: r_mini, action: HitAction::ToggleCompact });
            self.hit_regions.push(HitRegion { rect: r_pin, action: HitAction::TogglePin });
            self.hit_regions.push(HitRegion { rect: r_hide, action: HitAction::HideToTray });

            let mut y = 46.0;

            // 2. 원격 노드(M4 Mac mini) 설정 시 2-탭 스위처
            if let Some(remote) = &snaps.remote {
                let tab_w = (w - 28.0) / 2.0;
                let r_local = rect(12.0, y, 12.0 + tab_w, y + 26.0);
                let r_remote = rect(16.0 + tab_w, y, w - 12.0, y + 26.0);
                draw_pill_btn(&rt, &self.fmt_btn, r_local, "이 PC", flags.active_node == ActiveNode::Local, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_muted, &b_text);
                draw_pill_btn(&rt, &self.fmt_btn, r_remote, &remote.snap.name, flags.active_node == ActiveNode::Remote, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_muted, &b_text);
                self.hit_regions.push(HitRegion { rect: r_local, action: HitAction::SelectNode(ActiveNode::Local) });
                self.hit_regions.push(HitRegion { rect: r_remote, action: HitAction::SelectNode(ActiveNode::Remote) });
                y += TABS_H;
            }

            // 3. LOCAL LLM 카드 (1번째 목업 레이아웃 + 모델 변경 ▾ 버튼)
            let llm_h = if flags.compact { 76.0 } else { 114.0 };
            let llm_r = rect(12.0, y, w - 12.0, y + llm_h);
            fill_rounded(&rt, llm_r, 10.0, &b_card, Some(&b_card_border));

            // 상단 행: LOCAL LLM · OLLAMA + 상태 배지
            draw_text(&rt, &self.fmt_label, &node.llm.endpoint_label, rect(22.0, y + 8.0, w - 92.0, y + 26.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

            let (badge_txt, badge_bg, badge_fg) = match node.llm.state {
                LlmState::Loaded => ("LOADED", &b_green_soft, &b_green_text),
                LlmState::Loading => ("LOADING", &b_blue_soft, &b_sky),
                LlmState::Idle => ("IDLE", &b_amber_soft, &b_amber_text),
                LlmState::Offline => ("OFFLINE", &b_btn, &b_muted),
            };
            let badge_r = rect(w - 82.0, y + 8.0, w - 22.0, y + 25.0);
            fill_rounded(&rt, badge_r, 8.0, badge_bg, None);
            draw_text(&rt, &self.fmt_label, badge_txt, badge_r, badge_fg, DWRITE_TEXT_ALIGNMENT_CENTER);

            // 활성 모델명 + [모델 변경 ▾] 버튼
            let model_display = match node.llm.state {
                LlmState::Loaded => node.llm.active_title().unwrap_or_default(),
                LlmState::Loading => node.llm.active_model.clone().unwrap_or_default(),
                LlmState::Idle => "로드된 모델 없음".to_string(),
                LlmState::Offline if !node.online => "장비에 연결되지 않음".to_string(),
                LlmState::Offline => "실행 중인 LLM 없음".to_string(),
            };
            let swap_btn_r = rect(w - 102.0, y + 31.0, w - 22.0, y + 53.0);
            draw_text(&rt, &self.fmt_mono_bold, &model_display, rect(22.0, y + 30.0, w - 108.0, y + 53.0), &b_text, DWRITE_TEXT_ALIGNMENT_LEADING);

            if !flags.compact {
                draw_pill_btn(&rt, &self.fmt_btn, swap_btn_r, if flags.model_menu_open { "닫기 ▴" } else { "모델 변경 ▾" }, flags.model_menu_open, flags, &b_blue_soft, &b_blue, &b_blue_soft, &b_blue, &b_blue_text, &b_text);
                self.hit_regions.push(HitRegion { rect: swap_btn_r, action: HitAction::ToggleModelMenu });
            }

            // 메모리·만료 시각. 방금 실패한 작업이 있으면 그 이유를 대신 보여 준다.
            let meta_y = (y + 54.0, y + 72.0);
            if let Some(notice) = current.notice() {
                draw_text(&rt, &self.fmt_small, notice, rect(22.0, meta_y.0, w - 22.0, meta_y.1), &b_red_text, DWRITE_TEXT_ALIGNMENT_LEADING);
            } else {
                let gb = |mb: u64| mb as f64 / 1024.0;
                let used = node.llm.vram_used_mb;
                let text = match (used, node.hw.vram_total_mb) {
                    (0, _) if node.llm.state == LlmState::Offline => "Ollama·LM Studio·llama.cpp·vLLM 확인 중".to_string(),
                    (0, _) => format!("설치 모델 {}개", node.llm.installed.len()),
                    (_, Some(total)) if total > 0 => format!("VRAM {:.1} / {:.1} GB", gb(used), gb(total)),
                    _ => format!("VRAM {:.1} GB", gb(used)),
                };
                let split = if node.llm.state == LlmState::Loaded { w - 110.0 } else { w - 22.0 };
                draw_text(&rt, &self.fmt_small, &text, rect(22.0, meta_y.0, split, meta_y.1), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                if node.llm.state == LlmState::Loaded {
                    draw_text(&rt, &self.fmt_mono, &node.llm.ttl_label, rect(split, meta_y.0, w - 22.0, meta_y.1), &b_dim, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }

            // 액션 버튼 2개 (상세 모드)
            if !flags.compact {
                let half = (w - 50.0) / 2.0;
                // Ollama 시작·중지는 이 PC에서만 할 수 있어 원격 탭에서는 버튼 하나를 넓게 쓴다.
                let local = flags.active_node == ActiveNode::Local;
                let r_unload = rect(22.0, y + 79.0, if local { 22.0 + half } else { w - 22.0 }, y + 104.0);
                let r_toggle = rect(28.0 + half, y + 79.0, w - 22.0, y + 104.0);

                if node.llm.state == LlmState::Loaded && node.llm.can_unload() {
                    draw_pill_btn(&rt, &self.fmt_btn, r_unload, "모델 내리기", false, flags, &b_red_soft, &b_btn_hover, &b_red_soft, &b_card_border, &b_red_text, &b_text);
                    self.hit_regions.push(HitRegion { rect: r_unload, action: HitAction::UnloadModel });
                } else {
                    draw_pill_btn(&rt, &self.fmt_btn, r_unload, "모델 선택 ▾", false, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_muted, &b_text);
                    self.hit_regions.push(HitRegion { rect: r_unload, action: HitAction::ToggleModelMenu });
                }

                if local {
                    let is_start = !node.llm.ollama_online();
                    let toggle_lbl = if is_start { "Ollama 시작" } else { "Ollama 중지" };
                    draw_pill_btn(&rt, &self.fmt_btn, r_toggle, toggle_lbl, is_start, flags, &b_btn, &b_btn_hover, &b_blue, &b_card_border, &b_text, &b_text);
                    self.hit_regions.push(HitRegion { rect: r_toggle, action: HitAction::ToggleOllama });
                }
            }

            let menu_anchor_y = y + 57.0;
            y += llm_h + 10.0;

            // 4. 하드웨어 메트릭 3열 (CPU / RAM / GPU)
            let m_h = if flags.compact { 54.0 } else { 94.0 };
            let m_gap = 7.0;
            let m_w = (w - 24.0 - m_gap * 2.0) / 3.0;

            let gb = |mb: u64| mb as f64 / 1024.0;
            let ram_sub = if node.hw.ram_total_mb > 0 {
                format!("{:.1}/{:.0}G", gb(node.hw.ram_used_mb), gb(node.hw.ram_total_mb))
            } else {
                "-".to_string()
            };
            let gpu_index = flags.gpu_index;
            let gpu = node.hw.gpus.get(gpu_index);
            let gpu_pct = gpu.map_or(node.hw.gpu_pct, |g| g.pct);
            let gpu_temp = gpu.map_or(node.hw.gpu_temp_c, |g| g.temp_c);
            let vram = gpu.map_or((node.hw.vram_used_mb, node.hw.vram_total_mb), |g| (g.vram_used_mb, g.vram_total_mb));
            let gpu_sub = match (gpu_temp, vram) {
                (Some(t), (Some(v), _)) => format!("{t}°C · {:.1}G", gb(v)),
                (Some(t), _) => format!("{t}°C"),
                // 내장 GPU는 전용 메모리가 거의 없어 적지 않는다.
                (None, (Some(v), Some(total))) if total >= 512 => format!("{:.1}/{:.0}G", gb(v), gb(total)),
                _ => "-".to_string(),
            };
            let gpu_label = if gpu_count > 1 { format!("GPU {}/{gpu_count}", gpu_index + 1) } else { "GPU".to_string() };
            let gpu_name = gpu.map(|g| g.name.clone()).unwrap_or_else(|| node.hw.gpu_backend.clone());

            let history = &current.history;
            let cards = [
                ("CPU".to_string(), Some(node.hw.cpu_pct), node.hw.cpu_sub.clone(), history.points(|s| Some(s.cpu)), &b_blue, &b_blue_soft),
                ("RAM".to_string(), Some(node.hw.ram_pct), ram_sub, history.points(|s| Some(s.ram)), &b_green, &b_green_soft),
                (gpu_label, gpu_pct, gpu_sub, history.points(|s| s.gpus.get(gpu_index).copied().flatten()), &b_purple, &b_purple_soft),
            ];

            for (i, (lbl, pct, sub, points, line, fill)) in cards.iter().enumerate() {
                let x = 12.0 + i as f32 * (m_w + m_gap);
                let mr = rect(x, y, x + m_w, y + m_h);
                fill_rounded(&rt, mr, 9.0, &b_card, Some(&b_card_border));
                draw_text(&rt, &self.fmt_label, lbl, rect(x + 9.0, y + 7.0, x + m_w * 0.6, y + 25.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                let val = pct.map(|p| format!("{p}%")).unwrap_or_else(|| "N/A".to_string());
                draw_text(&rt, &self.fmt_val, &val, rect(x + m_w * 0.4, y + 6.0, x + m_w - 9.0, y + 26.0), &b_text, DWRITE_TEXT_ALIGNMENT_TRAILING);

                if flags.compact {
                    let bar_r = rect(x + 9.0, y + 33.0, x + m_w - 9.0, y + 37.0);
                    fill_rounded(&rt, bar_r, 2.0, &b_bar_bg, None);
                    let fill_w = ((m_w - 18.0) * (pct.unwrap_or(0) as f32 / 100.0)).max(2.0);
                    fill_rounded(&rt, rect(x + 9.0, y + 33.0, x + 9.0 + fill_w, y + 37.0), 2.0, line, None);
                } else {
                    let graph = rect(x + 9.0, y + 32.0, x + m_w - 9.0, y + 66.0);
                    draw_graph(&self.d2d, &rt, graph, points, line, fill, &b_bar_bg)?;
                    draw_text(&rt, &self.fmt_small, sub, rect(x + 9.0, y + 71.0, x + m_w - 9.0, y + 88.0), &b_dim, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if i == 2 && gpu_count > 1 {
                    self.hit_regions.push(HitRegion { rect: mr, action: HitAction::NextGpu });
                }
            }

            y += m_h + 10.0;

            // 5. AI AGENT / BRIDGE 카드 (상세 모드)
            if !flags.compact {
                let br = rect(12.0, y, w - 12.0, y + 54.0);
                fill_rounded(&rt, br, 10.0, &b_card, Some(&b_card_border));
                draw_text(&rt, &self.fmt_label, &node.bridge_title, rect(22.0, y + 8.0, w - 120.0, y + 25.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                draw_text(&rt, &self.fmt_mono, &node.bridge_status, rect(w - 125.0, y + 8.0, w - 22.0, y + 25.0), if snaps.remote.as_ref().is_some_and(|r| r.snap.online) { &b_green_text } else { &b_muted }, DWRITE_TEXT_ALIGNMENT_TRAILING);
                draw_text(&rt, &self.fmt_small, &node.bridge_left, rect(22.0, y + 29.0, w - 105.0, y + 47.0), &b_text, DWRITE_TEXT_ALIGNMENT_LEADING);
                draw_text(&rt, &self.fmt_mono, &node.bridge_right, rect(w - 105.0, y + 29.0, w - 22.0, y + 47.0), &b_blue_text, DWRITE_TEXT_ALIGNMENT_TRAILING);
            }

            // 6. 푸터 (실제 자기 메모리 사용량 + 드라이버 표시)
            let foot_y = h - 28.0;
            rt.DrawLine(
                D2D_POINT_2F { x: 0.0, y: foot_y },
                D2D_POINT_2F { x: w, y: foot_y },
                &b_card_border,
                1.0,
                None,
            );
            let foot_left = format!("Self {:.1} MB", snaps.local.snap.self_ram_kb as f64 / 1024.0);
            draw_text(&rt, &self.fmt_mono, &foot_left, rect(12.0, foot_y, 120.0, h), &b_sky, DWRITE_TEXT_ALIGNMENT_LEADING);
            draw_text(&rt, &self.fmt_mono, &gpu_name, rect(122.0, foot_y, w - 12.0, h), &b_dim, DWRITE_TEXT_ALIGNMENT_TRAILING);

            // 7. 플로팅 설치 모델 선택 드롭다운 (모델 변경 ▾ 클릭 시만 표시)
            if flags.model_menu_open && !flags.compact {
                let items = &node.llm.installed;
                let shown = items.len().clamp(1, MENU_ROWS);
                let menu_h = 30.0 + shown as f32 * 32.0 + 8.0;
                let mr = rect(18.0, menu_anchor_y, w - 18.0, menu_anchor_y + menu_h);
                let scrolls = items.len() > MENU_ROWS;
                let menu_title = if scrolls {
                    format!("설치된 모델 {}개 · 휠로 더 보기", items.len())
                } else {
                    "설치된 모델 · 누르면 바로 교체".to_string()
                };
                let b_menu_bg = rt.CreateSolidColorBrush(&rgba(15, 21, 34, 0.98), None)?;
                let b_menu_border = rt.CreateSolidColorBrush(&rgba(96, 165, 250, 0.42), None)?;
                fill_rounded(&rt, mr, 10.0, &b_menu_bg, Some(&b_menu_border));

                draw_text(&rt, &self.fmt_label, &menu_title, rect(28.0, menu_anchor_y + 6.0, w - 50.0, menu_anchor_y + 26.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

                if items.is_empty() {
                    draw_text(&rt, &self.fmt_small, "바꿀 수 있는 설치 모델이 없습니다", rect(28.0, menu_anchor_y + 32.0, w - 28.0, menu_anchor_y + 58.0), &b_dim, DWRITE_TEXT_ALIGNMENT_LEADING);
                } else {
                    for (idx, m) in items.iter().skip(flags.menu_offset).take(MENU_ROWS).enumerate() {
                        let iy = menu_anchor_y + 30.0 + idx as f32 * 32.0;
                        let ir = rect(24.0, iy, w - 24.0, iy + 28.0);
                        let is_active = node.llm.is_loaded(m);
                        let is_hover = pt_in_rect(flags.hover_x, flags.hover_y, &ir);
                        if is_active {
                            fill_rounded(&rt, ir, 7.0, &b_blue_soft, None);
                        } else if is_hover {
                            fill_rounded(&rt, ir, 7.0, &b_btn_hover, None);
                        }
                        draw_text(&rt, &self.fmt_mono, &m.name, rect(32.0, iy, w - 98.0, iy + 28.0), &b_text, DWRITE_TEXT_ALIGNMENT_LEADING);
                        let meta = if is_active { "● 활성".to_string() } else { m.size_gb_str() };
                        draw_text(&rt, &self.fmt_mono, &meta, rect(w - 96.0, iy, w - 32.0, iy + 28.0), if is_active { &b_green_text } else { &b_muted }, DWRITE_TEXT_ALIGNMENT_TRAILING);
                        self.hit_regions.push(HitRegion {
                            rect: ir,
                            action: HitAction::PickModel(m.clone()),
                        });
                    }
                    if scrolls {
                        let (top, track) = (menu_anchor_y + 30.0, shown as f32 * 32.0 - 4.0);
                        let bar = track * shown as f32 / items.len() as f32;
                        let at = top + track * flags.menu_offset as f32 / items.len() as f32;
                        fill_rounded(&rt, rect(w - 23.0, at, w - 20.0, at + bar), 1.5, &b_dim, None);
                    }
                }
            }

            let res = rt.EndDraw(None, None);
            if res.is_err() {
                self.discard_target();
            }
        }
        Ok(())
    }
}

/// 최근 5분 그래프. 점은 0~1로 정규화되어 있고 x=1이 지금이다.
unsafe fn draw_graph(
    d2d: &ID2D1Factory,
    rt: &ID2D1HwndRenderTarget,
    r: D2D_RECT_F,
    points: &[(f32, f32)],
    line: &ID2D1SolidColorBrush,
    fill: &ID2D1SolidColorBrush,
    base: &ID2D1SolidColorBrush,
) -> windows::core::Result<()> {
    let at = |p: &(f32, f32)| D2D_POINT_2F {
        x: r.left + (r.right - r.left) * p.0,
        y: r.bottom - (r.bottom - r.top) * p.1,
    };
    let (left, right) = (D2D_POINT_2F { x: r.left, y: r.bottom }, D2D_POINT_2F { x: r.right, y: r.bottom });
    rt.DrawLine(left, right, base, 1.0, None);
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return Ok(()) };
    let coords: Vec<_> = points.iter().map(at).collect();

    for (closed, brush) in [(true, fill), (false, line)] {
        let geometry = d2d.CreatePathGeometry()?;
        let sink = geometry.Open()?;
        if closed {
            sink.BeginFigure(D2D_POINT_2F { x: at(first).x, y: r.bottom }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&coords);
            sink.AddLine(D2D_POINT_2F { x: at(last).x, y: r.bottom });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        } else {
            sink.BeginFigure(at(first), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(&coords);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
        if closed {
            rt.FillGeometry(&geometry, brush, None);
        } else {
            rt.DrawGeometry(&geometry, brush, 1.4, None);
        }
    }
    Ok(())
}

unsafe fn fill_rounded(
    rt: &ID2D1HwndRenderTarget,
    r: D2D_RECT_F,
    radius: f32,
    fill: &ID2D1SolidColorBrush,
    stroke: Option<&ID2D1SolidColorBrush>,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: r,
        radiusX: radius,
        radiusY: radius,
    };
    rt.FillRoundedRectangle(&rr, fill);
    if let Some(sb) = stroke {
        rt.DrawRoundedRectangle(&rr, sb, 1.0, None);
    }
}

unsafe fn draw_pill_btn(
    rt: &ID2D1HwndRenderTarget,
    fmt: &IDWriteTextFormat,
    r: D2D_RECT_F,
    label: &str,
    active: bool,
    flags: &UiFlags,
    b_bg: &ID2D1SolidColorBrush,
    b_hover: &ID2D1SolidColorBrush,
    b_active: &ID2D1SolidColorBrush,
    b_border: &ID2D1SolidColorBrush,
    b_fg: &ID2D1SolidColorBrush,
    b_fg_active: &ID2D1SolidColorBrush,
) {
    let hovered = pt_in_rect(flags.hover_x, flags.hover_y, &r);
    let bg = if active {
        b_active
    } else if hovered {
        b_hover
    } else {
        b_bg
    };
    fill_rounded(rt, r, 6.0, bg, Some(b_border));
    draw_text(rt, fmt, label, r, if active { b_fg_active } else { b_fg }, DWRITE_TEXT_ALIGNMENT_CENTER);
}

unsafe fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    r: D2D_RECT_F,
    brush: &ID2D1SolidColorBrush,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
) {
    let _ = fmt.SetTextAlignment(align);
    let wide: Vec<u16> = text.encode_utf16().collect();
    rt.DrawText(
        &wide,
        fmt,
        &r,
        brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
    );
}
