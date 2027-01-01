#![cfg(windows)]

use crate::state::{ActiveNode, SharedSnapshots};
use nody_pulse_core::model::{LlmState, NodeSnapshot};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_DRAW_TEXT_OPTIONS_CLIP,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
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
    PickModel(String),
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
            hover_x: -1.0,
            hover_y: -1.0,
        }
    }
}

pub fn window_size_for(compact: bool, has_remote: bool, menu_open: bool, installed_len: usize) -> (i32, i32) {
    let w = if compact { 286 } else { 356 };
    let mut h = if compact {
        if has_remote { 256 } else { 222 }
    } else if has_remote {
        384
    } else {
        348
    };
    if menu_open && !compact {
        let rows = installed_len.clamp(1, 5) as i32;
        let menu_bottom = (if has_remote { 166 } else { 130 }) + 32 + rows * 32 + 12;
        if menu_bottom > h {
            h = menu_bottom + 8;
        }
    }
    (w, h)
}

pub struct PulseRenderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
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
                dwrite,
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

    pub fn ensure_target(&mut self, hwnd: HWND, width: u32, height: u32) -> windows::core::Result<()> {
        if let Some(rt) = &self.rt {
            unsafe {
                let _ = rt.Resize(&D2D_SIZE_U { width, height });
            }
            return Ok(());
        }
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width, height },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self.d2d.CreateHwndRenderTarget(&props, &hwnd_props)?;
            self.rt = Some(rt);
            Ok(())
        }
    }

    pub fn discard_target(&mut self) {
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
        width: u32,
        height: u32,
        snaps: &SharedSnapshots,
        flags: &UiFlags,
    ) -> windows::core::Result<()> {
        self.ensure_target(hwnd, width, height)?;
        let Some(rt) = self.rt.clone() else {
            return Ok(());
        };

        self.hit_regions.clear();
        let w = width as f32;
        let h = height as f32;

        let node: &NodeSnapshot = match flags.active_node {
            ActiveNode::Local => &snaps.local,
            ActiveNode::Remote => snaps.remote.as_ref().unwrap_or(&snaps.local),
        };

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
                windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: 0.0, y: 38.0 },
                windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: w, y: 38.0 },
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
                    point: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: 17.0, y: 19.0 },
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
            if snaps.has_remote {
                let tab_w = (w - 28.0) / 2.0;
                let r_local = rect(12.0, y, 12.0 + tab_w, y + 26.0);
                let r_remote = rect(16.0 + tab_w, y, w - 12.0, y + 26.0);
                draw_pill_btn(&rt, &self.fmt_btn, r_local, "Windows PC", flags.active_node == ActiveNode::Local, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_muted, &b_text);
                let r_name = snaps.remote.as_ref().map(|r| r.name.as_str()).unwrap_or("Remote");
                draw_pill_btn(&rt, &self.fmt_btn, r_remote, r_name, flags.active_node == ActiveNode::Remote, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_muted, &b_text);
                self.hit_regions.push(HitRegion { rect: r_local, action: HitAction::SelectNode(ActiveNode::Local) });
                self.hit_regions.push(HitRegion { rect: r_remote, action: HitAction::SelectNode(ActiveNode::Remote) });
                y += 34.0;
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
                LlmState::Loaded | LlmState::Loading => node.llm.active_model.as_deref().unwrap_or("Loading..."),
                LlmState::Idle => "로드된 모델 없음 (대기)",
                LlmState::Offline => "로컬 LLM 중지됨",
            };
            let swap_btn_r = rect(w - 102.0, y + 31.0, w - 22.0, y + 53.0);
            draw_text(&rt, &self.fmt_mono_bold, model_display, rect(22.0, y + 30.0, w - 108.0, y + 53.0), &b_text, DWRITE_TEXT_ALIGNMENT_LEADING);

            if !flags.compact {
                draw_pill_btn(&rt, &self.fmt_btn, swap_btn_r, if flags.model_menu_open { "닫기 ▴" } else { "모델 변경 ▾" }, flags.model_menu_open, flags, &b_blue_soft, &b_blue, &b_blue_soft, &b_blue, &b_blue_text, &b_text);
                self.hit_regions.push(HitRegion { rect: swap_btn_r, action: HitAction::ToggleModelMenu });
            }

            // VRAM & TTL 메타 행
            let vram_str = if node.llm.vram_used_mb > 0 {
                if node.llm.vram_total_mb > 0 {
                    format!(
                        "VRAM {:.1} / {:.1} GB",
                        node.llm.vram_used_mb as f64 / 1024.0,
                        node.llm.vram_total_mb as f64 / 1024.0
                    )
                } else {
                    format!("VRAM {:.1} GB", node.llm.vram_used_mb as f64 / 1024.0)
                }
            } else if node.llm.state == LlmState::Offline {
                "포트 :11434 닫힘".to_string()
            } else {
                format!("설치 모델 {}개", node.llm.installed.len())
            };
            draw_text(&rt, &self.fmt_small, &vram_str, rect(22.0, y + 54.0, w - 110.0, y + 72.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
            draw_text(&rt, &self.fmt_mono, &node.llm.ttl_label, rect(w - 110.0, y + 54.0, w - 22.0, y + 72.0), &b_dim, DWRITE_TEXT_ALIGNMENT_TRAILING);

            // 액션 버튼 2개 (상세 모드)
            if !flags.compact {
                let half = (w - 50.0) / 2.0;
                let r_unload = rect(22.0, y + 79.0, 22.0 + half, y + 104.0);
                let r_toggle = rect(28.0 + half, y + 79.0, w - 22.0, y + 104.0);

                if node.llm.state == LlmState::Loaded {
                    draw_pill_btn(&rt, &self.fmt_btn, r_unload, "언로드 (VRAM 회수)", false, flags, &b_red_soft, &b_btn_hover, &b_red_soft, &b_card_border, &b_red_text, &b_text);
                    self.hit_regions.push(HitRegion { rect: r_unload, action: HitAction::UnloadModel });
                } else {
                    draw_pill_btn(&rt, &self.fmt_btn, r_unload, "모델 선택 ▾", false, flags, &b_btn, &b_btn_hover, &b_blue_soft, &b_card_border, &b_muted, &b_text);
                    self.hit_regions.push(HitRegion { rect: r_unload, action: HitAction::ToggleModelMenu });
                }

                let toggle_lbl = if node.llm.state == LlmState::Offline { "Ollama 시작" } else { "서버 중지" };
                let is_start = node.llm.state == LlmState::Offline;
                draw_pill_btn(&rt, &self.fmt_btn, r_toggle, toggle_lbl, is_start, flags, &b_btn, &b_btn_hover, &b_blue, &b_card_border, &b_text, &b_text);
                self.hit_regions.push(HitRegion { rect: r_toggle, action: HitAction::ToggleOllama });
            }

            let menu_anchor_y = y + 57.0;
            y += llm_h + 10.0;

            // 4. 하드웨어 메트릭 3열 (CPU / RAM / GPU)
            let m_h = if flags.compact { 54.0 } else { 68.0 };
            let m_gap = 7.0;
            let m_w = (w - 24.0 - m_gap * 2.0) / 3.0;

            let ram_sub = if node.hw.ram_total_mb > 0 {
                format!("{:.1}/{:.0}G", node.hw.ram_used_mb as f64 / 1024.0, node.hw.ram_total_mb as f64 / 1024.0)
            } else {
                "-".to_string()
            };
            let gpu_pct_val = node.hw.gpu_pct.unwrap_or(0);
            let gpu_val_str = node.hw.gpu_pct.map(|p| format!("{p}%")).unwrap_or_else(|| "N/A".to_string());
            let gpu_sub = match (node.hw.gpu_temp_c, node.hw.vram_used_mb) {
                (Some(t), Some(v)) => format!("{t}°C · {:.1}G", v as f64 / 1024.0),
                (Some(t), None) => format!("{t}°C"),
                _ => node.hw.gpu_backend.clone(),
            };

            let cards = [
                ("CPU", format!("{}%", node.hw.cpu_pct), node.hw.cpu_sub.clone(), node.hw.cpu_pct, &b_blue),
                ("RAM", format!("{}%", node.hw.ram_pct), ram_sub, node.hw.ram_pct, &b_green),
                ("GPU", gpu_val_str, gpu_sub, gpu_pct_val, &b_purple),
            ];

            for (i, (lbl, val, sub, pct, bar_brush)) in cards.iter().enumerate() {
                let x = 12.0 + i as f32 * (m_w + m_gap);
                let mr = rect(x, y, x + m_w, y + m_h);
                fill_rounded(&rt, mr, 9.0, &b_card, Some(&b_card_border));
                draw_text(&rt, &self.fmt_label, lbl, rect(x + 9.0, y + 7.0, x + m_w * 0.5, y + 25.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                draw_text(&rt, &self.fmt_val, val, rect(x + m_w * 0.4, y + 6.0, x + m_w - 9.0, y + 26.0), &b_text, DWRITE_TEXT_ALIGNMENT_TRAILING);

                let bar_r = rect(x + 9.0, y + 33.0, x + m_w - 9.0, y + 37.0);
                fill_rounded(&rt, bar_r, 2.0, &b_bar_bg, None);
                let fill_w = ((m_w - 18.0) * (*pct as f32 / 100.0)).max(2.0);
                fill_rounded(&rt, rect(x + 9.0, y + 33.0, x + 9.0 + fill_w, y + 37.0), 2.0, bar_brush, None);

                if !flags.compact {
                    draw_text(&rt, &self.fmt_small, sub, rect(x + 9.0, y + 43.0, x + m_w - 9.0, y + 60.0), &b_dim, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }

            y += m_h + 10.0;

            // 5. AI AGENT / BRIDGE 카드 (상세 모드)
            if !flags.compact {
                let br = rect(12.0, y, w - 12.0, y + 54.0);
                fill_rounded(&rt, br, 10.0, &b_card, Some(&b_card_border));
                draw_text(&rt, &self.fmt_label, &node.bridge_title, rect(22.0, y + 8.0, w - 120.0, y + 25.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                draw_text(&rt, &self.fmt_mono, &node.bridge_status, rect(w - 125.0, y + 8.0, w - 22.0, y + 25.0), &b_green_text, DWRITE_TEXT_ALIGNMENT_TRAILING);
                draw_text(&rt, &self.fmt_small, &node.bridge_left, rect(22.0, y + 29.0, w - 105.0, y + 47.0), &b_text, DWRITE_TEXT_ALIGNMENT_LEADING);
                draw_text(&rt, &self.fmt_mono, &node.bridge_right, rect(w - 105.0, y + 29.0, w - 22.0, y + 47.0), &b_blue_text, DWRITE_TEXT_ALIGNMENT_TRAILING);
            }

            // 6. 푸터 (실제 자기 메모리 사용량 + 드라이버 표시)
            let foot_y = h - 28.0;
            rt.DrawLine(
                windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: 0.0, y: foot_y },
                windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: w, y: foot_y },
                &b_card_border,
                1.0,
                None,
            );
            let self_mb = snaps.local.self_ram_kb as f64 / 1024.0;
            let foot_left = format!("Self: {:.1} MB RAM · Win+Shift+L", self_mb);
            draw_text(&rt, &self.fmt_mono, &foot_left, rect(12.0, foot_y, w - 105.0, h), &b_sky, DWRITE_TEXT_ALIGNMENT_LEADING);
            draw_text(&rt, &self.fmt_mono, &node.hw.gpu_backend, rect(w - 110.0, foot_y, w - 12.0, h), &b_dim, DWRITE_TEXT_ALIGNMENT_TRAILING);

            // 7. 플로팅 설치 모델 선택 드롭다운 (모델 변경 ▾ 클릭 시만 표시)
            if flags.model_menu_open && !flags.compact {
                let items = &node.llm.installed;
                let shown = items.len().clamp(1, 5);
                let menu_h = 30.0 + shown as f32 * 32.0 + 8.0;
                let mr = rect(18.0, menu_anchor_y, w - 18.0, menu_anchor_y + menu_h);
                let b_menu_bg = rt.CreateSolidColorBrush(&rgba(15, 21, 34, 0.98), None)?;
                let b_menu_border = rt.CreateSolidColorBrush(&rgba(96, 165, 250, 0.42), None)?;
                fill_rounded(&rt, mr, 10.0, &b_menu_bg, Some(&b_menu_border));

                draw_text(&rt, &self.fmt_label, "설치된 모델 (클릭 시 자동 교체)", rect(28.0, menu_anchor_y + 6.0, w - 50.0, menu_anchor_y + 26.0), &b_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

                if items.is_empty() {
                    draw_text(&rt, &self.fmt_small, "감지된 설치 모델이 없습니다 (ollama pull 필요)", rect(28.0, menu_anchor_y + 32.0, w - 28.0, menu_anchor_y + 58.0), &b_dim, DWRITE_TEXT_ALIGNMENT_LEADING);
                } else {
                    for (idx, m) in items.iter().take(5).enumerate() {
                        let iy = menu_anchor_y + 30.0 + idx as f32 * 32.0;
                        let ir = rect(24.0, iy, w - 24.0, iy + 28.0);
                        let is_active = node.llm.active_model.as_deref() == Some(m.name.as_str());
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
                            action: HitAction::PickModel(m.name.clone()),
                        });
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
        windows::Win32::Graphics::Direct2D::D2D1_MEASURING_MODE_NATURAL,
    );
}
