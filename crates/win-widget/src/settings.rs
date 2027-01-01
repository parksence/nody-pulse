//! 설정 창. 바꾸면 바로 저장하고 반영한다.
//!
//! 바탕은 Direct2D로 그리고, 누르는 것은 모두 진짜 Win32 버튼(BS_OWNERDRAW)으로 둔다.
//! 그래서 Tab·Space 이동과 화면 낭독기가 표준 창과 똑같이 동작한다.

use crate::app::{is_dark, set_dwm};
use crate::draw::*;
use crate::platform;
use crate::settings_scene::{self as scene, id, Align, Art, Child, Face, Input, Look, Page, Scene, Tone};
use crate::state::AppShared;
use crate::worker;
use nody_pulse_agent::share::Reach;
use nody_pulse_core::config::AppConfig;
use nody_pulse_core::device::Device;
use nody_pulse_core::i18n::{Lang, Text};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES,
};
use windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, InvalidateRect, ReleaseDC,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, HBRUSH, HDC, HFONT, HGDIOBJ,
    PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_GETRECT, EM_SETCUEBANNER, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const OLLAMA_SITE: &str = "https://ollama.com/download";

struct Window {
    shared: Arc<AppShared>,
    hwnd: HWND,
    page: Page,
    device_page: usize,
    error: Option<(usize, String)>,
    message: Option<(String, String)>,
    autostart: bool,
    lang: Lang,
    dark: bool,
    scene: Scene,
    children: Vec<(usize, HWND)>,
    hot: usize,
    dpi: u32,
    font: HFONT,
    field_brush: HBRUSH,
    d2d: ID2D1Factory,
    target: Option<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)>,
    fonts: Fonts,
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
    /// 연결 코드 칸이 원래 쓰던 처리 함수
    static EDIT_PROC: Cell<WNDPROC> = const { Cell::new(None) };
    /// 입력기가 글자를 만드는 중인지. 그동안에는 안내 글자를 덧그리지 않는다.
    static COMPOSING: Cell<bool> = const { Cell::new(false) };
}

/// 상태를 잠깐 빌린다. 메시지를 다시 부르는 Win32 호출은 이 밖에서 한다.
fn with<R>(f: impl FnOnce(&mut Window) -> R) -> Option<R> {
    WINDOW.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Tab 이동과 Enter·Esc를 처리하고, 마우스가 벗어난 버튼의 강조를 지운다. 메시지 루프에서 부른다.
pub fn handle_message(msg: &MSG) -> bool {
    if msg.message == WM_MOUSELEAVE && with(|d| d.hot != 0 && d.find(d.hot) == Some(msg.hwnd)) == Some(true) {
        unsafe { set_hot(0) };
    }
    with(|d| d.hwnd).is_some_and(|h| unsafe { IsDialogMessageW(h, msg) }.as_bool())
}

pub fn show(shared: &Arc<AppShared>) {
    unsafe {
        if let Some(h) = with(|d| d.hwnd) {
            let _ = SetForegroundWindow(h);
        } else if let Err(e) = create(shared) {
            shared.balloon(shared.lang().text().settings, e.message());
        }
    }
}

/// LLM 상태나 설정이 바뀌었을 때 메인 창이 부른다. 창이 닫혀 있으면 아무 일도 하지 않는다.
pub fn refresh() {
    unsafe { rebuild() };
}

/// 트레이 메뉴에서 자동 실행을 바꿨을 때처럼 설정 파일 밖의 값이 달라졌을 때 부른다.
pub fn refresh_autostart() {
    with(|d| d.autostart = platform::autostart_enabled());
    refresh();
}

unsafe fn create(shared: &Arc<AppShared>) -> windows::core::Result<()> {
    let lang = shared.lang();
    let inst = GetModuleHandleW(None)?;
    let class = w!("NodyPulseSettings");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: inst.into(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hIcon: LoadIconW(inst, PCWSTR(1 as *const u16)).unwrap_or_default(),
        lpszClassName: class,
        ..Default::default()
    });
    let ex = WS_EX_TOPMOST;
    let title = HSTRING::from(lang.text().settings_title);
    let hwnd = CreateWindowExW(ex, class, &title, STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, inst, None)?;
    let dpi = GetDpiForWindow(hwnd).max(96);
    let window = Window {
        shared: Arc::clone(shared),
        hwnd,
        page: Page::Models,
        device_page: 0,
        error: None,
        message: None,
        autostart: platform::autostart_enabled(),
        lang,
        dark: false,
        scene: Scene::default(),
        children: Vec::new(),
        hot: 0,
        dpi,
        font: HFONT::default(),
        field_brush: HBRUSH::default(),
        d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
        target: None,
        fonts: Fonts::new(lang)?,
    };
    WINDOW.with(|d| *d.borrow_mut() = Some(window));
    restyle();
    rebuild();

    let px = |v: f32| (v * dpi as f32 / 96.0).round() as i32;
    let mut rc = RECT { left: 0, top: 0, right: px(scene::W), bottom: px(scene::H) };
    AdjustWindowRectExForDpi(&mut rc, STYLE, false, ex, dpi)?;
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    let x = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2).max(0);
    let y = ((GetSystemMetrics(SM_CYSCREEN) - h) / 2).max(0);
    SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW)?;
    focus(id::NAV);
    Ok(())
}

unsafe fn focus(id: usize) {
    if let Some(h) = with(|d| d.find(id)).flatten() {
        let _ = SetFocus(h);
    }
}

impl Window {
    fn find(&self, id: usize) -> Option<HWND> {
        self.children.iter().find(|(i, _)| *i == id).map(|(_, h)| *h)
    }

    fn palette(&self) -> &'static Palette {
        if self.dark { &DARK } else { &LIGHT }
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.dpi as f32 / 96.0).round() as i32
    }

    /// 주어진 DC에 `f`로 그린다. 좌표는 배율 1 기준이다.
    unsafe fn draw(&mut self, hdc: HDC, rc: &RECT, f: impl FnOnce(&Canvas, &Scene)) -> windows::core::Result<()> {
        if self.target.is_none() {
            let rt = self.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                ..Default::default()
            })?;
            let brush = rt.CreateSolidColorBrush(&color(0, 1.0), None)?;
            self.target = Some((rt, brush));
        }
        let Some((rt, brush)) = self.target.clone() else { return Ok(()) };
        rt.BindDC(hdc, rc)?;
        rt.SetDpi(self.dpi as f32, self.dpi as f32);
        rt.BeginDraw();
        f(&Canvas { rt: &rt, brush: &brush, fonts: &self.fonts, p: self.palette() }, &self.scene);
        if rt.EndDraw(None, None).is_err() {
            self.target = None; // 그래픽 장치가 바뀌었다. 다음에 다시 만든다.
        }
        Ok(())
    }
}

/// 언어가 바뀌면 예전 언어로 적힌 안내와 오류를 지운다.
fn switch_language(now: &mut Lang, next: Lang, message: &mut Option<(String, String)>, error: &mut Option<(usize, String)>) {
    if *now != next {
        (*now, *message, *error) = (next, None, None);
    }
}

/// 언어, 화면 모드, 배율에 딸린 글꼴과 색을 다시 만든다.
unsafe fn restyle() {
    let Some((hwnd, old, font, dark, title, edits)) = with(|d| {
        switch_language(&mut d.lang, d.shared.lang(), &mut d.message, &mut d.error);
        d.dark = is_dark(&d.shared.config());
        if let Ok(fonts) = Fonts::new(d.lang) {
            d.fonts = fonts;
        }
        let old = (d.font, d.field_brush);
        let face = HSTRING::from(d.fonts.ui);
        d.font = CreateFontW(-d.px(13.0), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, &face);
        d.field_brush = CreateSolidBrush(colorref(d.palette().fill));
        (d.hwnd, old, d.font, d.dark, d.lang.text().settings_title, d.children.iter().map(|(_, h)| *h).collect::<Vec<_>>())
    }) else {
        return;
    };
    for h in edits {
        SendMessageW(h, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
    let _ = DeleteObject(HGDIOBJ(old.0 .0));
    let _ = DeleteObject(HGDIOBJ(old.1 .0));
    let _ = SetWindowTextW(hwnd, &HSTRING::from(title));
    set_dwm(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE.0, dark as i32);
    let _ = InvalidateRect(hwnd, None, false);
}

fn colorref(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xFF) << 16 | (rgb & 0xFF00) | rgb >> 16)
}

/// 지금 상태로 화면을 다시 짜고, 달라진 것만 창에 반영한다.
unsafe fn rebuild() {
    let stale = with(|d| d.lang != d.shared.lang() || d.dark != is_dark(&d.shared.config()));
    if stale == Some(true) {
        restyle();
    }
    let Some((hwnd, font, hint, want, have)) = with(|d| {
        let cfg = d.shared.config();
        let next = {
            let s = d.shared.read();
            scene::build(&Input {
                page: d.page,
                lang: d.lang,
                cfg: &cfg,
                llm: &s.local.snap.llm,
                autostart: d.autostart,
                sharing: d.shared.is_sharing_active(),
                device_page: d.device_page,
                error: d.error.clone(),
                message: d.message.clone(),
                note_height: &|s, w| d.fonts.measure(&d.fonts.notice, s, w).1,
            })
        };
        if next == d.scene && stale != Some(true) {
            return None;
        }
        let want: Vec<(Child, [i32; 4])> = next
            .children
            .iter()
            .map(|c| {
                // 입력칸은 둥근 바탕 안쪽에 글자 높이만큼만 둔다.
                let r = match c.look {
                    Look::Edit { .. } => rect(c.r.left + 10.0, c.r.top + 6.0, c.r.right - 10.0, c.r.bottom - 5.0),
                    _ => c.r,
                };
                (c.clone(), [d.px(r.left), d.px(r.top), d.px(r.right - r.left), d.px(r.bottom - r.top)])
            })
            .collect();
        d.scene = next;
        Some((d.hwnd, d.font, d.lang.text().code_placeholder, want, std::mem::take(&mut d.children)))
    })
    .flatten() else {
        return;
    };

    let mut kept = Vec::with_capacity(want.len());
    // 만든 순서가 곧 Tab 이동 순서다.
    let mut after = HWND_TOP;
    for (c, [x, y, w, h]) in want {
        let text = HSTRING::from(&c.text);
        let edit = matches!(c.look, Look::Edit { .. });
        let found = have.iter().find(|(i, _)| *i == c.id).map(|(_, h)| *h);
        let child = match found {
            Some(child) => {
                if !edit {
                    let _ = SetWindowTextW(child, &text);
                }
                child
            }
            None => {
                let (class, style) = match c.look {
                    Look::Edit { secret } => (w!("EDIT"), ES_AUTOHSCROLL as u32 | if secret { ES_PASSWORD as u32 } else { 0 }),
                    _ => (w!("BUTTON"), BS_OWNERDRAW as u32),
                };
                let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(style);
                let menu = HMENU(c.id as *mut _);
                let Ok(child) = CreateWindowExW(WINDOW_EX_STYLE(0), class, &text, style, x, y, w, h, hwnd, menu, None, None) else {
                    continue;
                };
                SendMessageW(child, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
                if c.id == id::CODE {
                    EDIT_PROC.set(std::mem::transmute::<isize, WNDPROC>(GetWindowLongPtrW(child, GWLP_WNDPROC)));
                    COMPOSING.set(false);
                    SetWindowLongPtrW(child, GWLP_WNDPROC, code_proc as *const () as isize);
                }
                child
            }
        };
        if c.id == id::CODE {
            // 화면 낭독기가 읽는 안내. 보이는 글자는 `draw_hint`가 그린다.
            let hint = HSTRING::from(hint);
            SendMessageW(child, EM_SETCUEBANNER, WPARAM(1), LPARAM(hint.as_ptr() as isize));
        }
        let _ = SetWindowPos(child, after, x, y, w, h, SWP_NOACTIVATE);
        let _ = InvalidateRect(child, None, false);
        after = child;
        kept.push((c.id, child));
    }
    let gone: Vec<HWND> = have.iter().filter(|(i, _)| !kept.iter().any(|(k, _)| k == i)).map(|(_, h)| *h).collect();
    let focused = GetFocus();
    with(|d| d.children = kept);
    // 누른 버튼이 사라지면 키보드 위치를 잃지 않게 왼쪽 메뉴로 돌려놓는다.
    if gone.contains(&focused) {
        focus(id::NAV);
    }
    for h in gone {
        let _ = DestroyWindow(h);
    }
    let _ = InvalidateRect(hwnd, None, false);
}

// ---- 그리기 ----

fn tone(p: &Palette, t: Tone) -> u32 {
    match t {
        Tone::Text => p.text,
        Tone::Sub => p.sub,
        Tone::Dim => p.dim,
        Tone::Good => p.good,
        Tone::Danger => p.danger,
        Tone::Accent => p.accent_text,
        Tone::White => 0xFFFFFF,
    }
}

unsafe fn draw_scene(c: &Canvas, s: &Scene) {
    c.rt.Clear(Some(&color(c.p.bg, 1.0)));
    c.rt.FillRectangle(&rect(0.0, 0.0, scene::SIDE, scene::H), c.paint_with(c.p.track, 1.0));
    c.rt.FillRectangle(&rect(scene::SIDE - 1.0, 0.0, scene::SIDE, scene::H), c.paint_with(c.p.divider, 1.0));
    for a in &s.art {
        match a {
            Art::Card(r) => c.card(*r, 14.0, c.p.card),
            Art::Track(r) => c.round(*r, 9.0, c.p.fill),
            Art::Callout(r) => c.round(*r, 10.0, c.p.accent_soft),
            Art::Line(y) => c.line(scene::L + scene::IN, scene::R - scene::IN, *y),
            Art::Dot(x, y, r, t) => c.dot(*x, *y, *r, tone(c.p, *t)),
            Art::Text(face, text, r, t, align) => {
                let font = match face {
                    Face::Heading => &c.fonts.heading,
                    Face::Title => &c.fonts.title,
                    Face::Body => &c.fonts.body,
                    Face::Strong => &c.fonts.strong,
                    Face::Note => &c.fonts.notice,
                    Face::Icon => &c.fonts.icon,
                };
                let align = match align {
                    Align::Left => LEFT,
                    Align::Center => CENTER,
                    Align::Right => RIGHT,
                };
                c.text(font, text, *r, tone(c.p, *t), align);
            }
        }
    }
    for child in &s.children {
        if matches!(child.look, Look::Edit { .. }) {
            c.card(child.r, 8.0, c.p.fill);
        }
    }
}

struct Pointer {
    hot: bool,
    down: bool,
    focus: bool,
}

unsafe fn draw_child(c: &Canvas, child: &Child, at: Pointer) {
    let p = c.p;
    let (w, h) = (child.r.right - child.r.left, child.r.bottom - child.r.top);
    let all = rect(0.0, 0.0, w, h);
    let behind = match child.look {
        Look::Nav { .. } => p.track,
        Look::Back => p.bg,
        Look::Segment(_) => p.fill,
        _ => p.card,
    };
    c.rt.Clear(Some(&color(behind, 1.0)));
    let hover = at.hot || at.down;
    let mut radius = 8.0;
    match child.look {
        Look::Nav { icon, on } => {
            radius = 10.0;
            if on || hover {
                c.round(all, radius, if on { p.accent_soft } else { p.fill_hover });
            }
            let fg = if on { p.accent_text } else { p.text };
            c.text(&c.fonts.icon, icon, rect(8.0, 0.0, 30.0, h), fg, CENTER);
            c.text(if on { &c.fonts.strong } else { &c.fonts.body }, &child.text, rect(34.0, 0.0, w - 2.0, h), fg, LEFT);
        }
        Look::Toggle(on) => {
            // 다른 컨트롤과 오른쪽 끝이 맞도록 너비를 꽉 채운다.
            let r = rect(0.0, 1.0, w, h - 1.0);
            radius = 13.0;
            c.round(r, radius, if on { p.good } else { p.switch_off });
            let x = if on { w - 14.0 } else { 14.0 };
            c.dot(x, h / 2.0, 10.5, 0xFFFFFF);
        }
        Look::Segment(on) => {
            if on {
                c.round(all, 7.0, p.thumb);
            }
            let fg = if on || hover { p.text } else { p.sub };
            c.text(if on { &c.fonts.strong } else { &c.fonts.body }, &child.text, all, fg, CENTER);
        }
        Look::Primary => {
            c.round(all, 8.0, if hover { p.accent_hover } else { p.accent });
            c.text(&c.fonts.strong, &child.text, all, 0xFFFFFF, CENTER);
        }
        Look::Plain | Look::Step => {
            c.round(all, 8.0, if hover { p.fill_hover } else { p.fill });
            let text = match child.look {
                // 낭독기가 읽는 이름은 "GPU 온도 +"이고, 화면에는 기호만 그린다.
                Look::Step => child.text.chars().last().map(String::from).unwrap_or_default(),
                _ => child.text.clone(),
            };
            c.text(&c.fonts.strong, &text, all, p.text, CENTER);
        }
        Look::Link => {
            if hover {
                c.round(all, 8.0, p.fill);
            }
            c.text(&c.fonts.body, &child.text, rect(12.0, 0.0, w - 30.0, h), p.text, LEFT);
            c.text(&c.fonts.icon, glyph::RIGHT, rect(w - 26.0, 0.0, w - 12.0, h), p.sub, RIGHT);
        }
        Look::Menu => {
            c.round(all, 8.0, if hover { p.fill_hover } else { p.fill });
            c.text(&c.fonts.body, &child.text, rect(12.0, 0.0, w - 28.0, h), p.text, LEFT);
            c.text(&c.fonts.icon, glyph::DOWN, rect(w - 28.0, 0.0, w - 10.0, h), p.sub, CENTER);
        }
        Look::Back => {
            if hover {
                c.round(all, 8.0, p.fill_hover);
            }
            c.text(&c.fonts.icon, glyph::BACK, all, p.accent_text, CENTER);
        }
        Look::Edit { .. } => {}
    }
    if at.focus {
        c.outline(rect(1.0, 1.0, w - 1.0, h - 1.0), radius, p.accent_text, 2.0);
    }
}

/// 연결 코드 칸. 시스템이 그리는 안내 글자는 어두운 바탕에서 거의 보이지 않아 색만 바꿔 다시 그린다.
unsafe extern "system" fn code_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_IME_STARTCOMPOSITION => COMPOSING.set(true),
        WM_IME_ENDCOMPOSITION => {
            COMPOSING.set(false);
            let _ = InvalidateRect(hwnd, None, true);
        }
        _ => {}
    }
    let result = CallWindowProcW(EDIT_PROC.get(), hwnd, msg, wparam, lparam);
    if msg == WM_PAINT && !COMPOSING.get() && GetWindowTextLengthW(hwnd) == 0 {
        draw_hint(hwnd);
    }
    result
}

unsafe fn draw_hint(hwnd: HWND) {
    let Some((font, brush, dim, hint)) =
        with(|d| (d.font, d.field_brush, colorref(d.palette().dim), d.lang.text().code_placeholder))
    else {
        return;
    };
    let mut hint: Vec<u16> = hint.encode_utf16().collect();
    let (mut all, mut line) = (RECT::default(), RECT::default());
    let _ = GetClientRect(hwnd, &mut all);
    SendMessageW(hwnd, EM_GETRECT, WPARAM(0), LPARAM(&mut line as *mut _ as isize));
    line.bottom = all.bottom;
    // 깜빡이는 커서 위에 그리면 자국이 남는다.
    let caret = HideCaret(hwnd).is_ok();
    let hdc = GetDC(hwnd);
    let old = SelectObject(hdc, HGDIOBJ(font.0));
    FillRect(hdc, &all, brush);
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, dim);
    DrawTextW(hdc, &mut hint, &mut line, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
    SelectObject(hdc, old);
    ReleaseDC(hwnd, hdc);
    if caret {
        let _ = ShowCaret(hwnd);
    }
}

// ---- 동작 ----

/// 설정을 고쳐 저장하고 바로 반영한다.
fn change(edit: impl FnOnce(&mut AppConfig)) {
    let Some(shared) = with(|d| Arc::clone(&d.shared)) else { return };
    let old = shared.config();
    let mut cfg = (*old).clone();
    edit(&mut cfg);
    if cfg == *old {
        return;
    }
    match cfg.save(&shared.config_path) {
        Ok(()) => shared.apply_config(cfg),
        Err(e) => shared.balloon(shared.lang().text().save_failed_title, e),
    }
}

unsafe fn text_of(h: HWND) -> String {
    let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
    let n = GetWindowTextW(h, &mut buf) as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn clean_url(v: &str, t: &Text) -> Result<String, &'static str> {
    let v = v.trim().trim_end_matches('/');
    if v.is_empty() || v.starts_with("http://") {
        Ok(v.to_string())
    } else {
        Err(t.err_bad_url)
    }
}

/// 주소 칸을 벗어나면 확인해서 저장한다.
unsafe fn commit_field(id: usize) {
    let Some((Some(h), lang)) = with(|d| (d.find(id), d.lang)) else { return };
    let n = id - id::FIELD;
    let raw = text_of(h);
    let value = if n == scene::TOKEN_FIELD { Ok(raw.trim().to_string()) } else { clean_url(&raw, lang.text()) };
    match value {
        Ok(v) => {
            with(|d| d.error = d.error.take().filter(|(at, _)| *at != id));
            change(|c| *scene::field_mut(c, n) = v);
        }
        Err(why) => {
            with(|d| d.error = Some((id, why.to_string())));
        }
    }
}

unsafe fn commit_fields() {
    let ids = with(|d| d.children.iter().map(|(i, _)| *i).filter(|i| (id::FIELD..id::FIELD + scene::FIELDS).contains(i)).collect::<Vec<_>>());
    for id in ids.unwrap_or_default() {
        commit_field(id);
    }
}

unsafe fn add_device() {
    let Some((Some(h), lang)) = with(|d| (d.find(id::CODE), d.lang)) else { return };
    let text = text_of(h);
    if text.trim().is_empty() {
        let _ = SetFocus(h);
        return;
    }
    match Device::parse(&text) {
        Ok(device) => {
            let _ = SetWindowTextW(h, w!(""));
            change(|c| {
                // 같은 주소를 다시 넣으면 새 코드로 바꾼다.
                let mut list = c.device_list();
                list.retain(|o| o.addr != device.addr);
                list.push(device);
                c.devices = list.iter().map(Device::code).collect();
            });
            with(|d| {
                d.error = None;
                d.message = None;
                d.device_page = usize::MAX; // 방금 넣은 장비가 있는 마지막 쪽
            });
        }
        Err(_) => {
            with(|d| {
                // 방금 한 일의 결과만 보여 준다.
                d.message = None;
                d.error = Some((id::CODE, lang.text().err_bad_code.to_string()));
            });
            let _ = SetFocus(h);
        }
    }
}

/// 연결 코드를 클립보드에 넣는다. 성공 여부, 제목, 안내 문구를 돌려준다.
fn copy_result(shared: &AppShared, owner: HWND) -> (bool, &'static str, &'static str) {
    let t = shared.lang().text();
    match shared.connection_code() {
        None if !shared.is_sharing_active() => (false, t.code_title, t.share_not_running),
        None => (false, t.code_title, t.no_network_addr),
        Some((code, reach)) => match (platform::copy_text(owner, &code), reach) {
            (Err(_), _) => (false, t.code_title, t.copy_failed),
            (Ok(()), Reach::Tailscale) => (true, t.code_copied_title, t.copied_tailscale),
            (Ok(()), Reach::LocalNetwork) => (true, t.code_copied_title, t.copied_lan),
        },
    }
}

/// 트레이 메뉴에서 복사했을 때는 창으로 알려 준다.
pub fn copy_code(shared: &AppShared, owner: HWND) {
    let (ok, title, text) = copy_result(shared, owner);
    let icon = if ok { MB_ICONINFORMATION } else { MB_ICONWARNING };
    unsafe {
        MessageBoxW(owner, &HSTRING::from(text), &HSTRING::from(title), MB_OK | icon | MB_TOPMOST);
    }
}

fn copy_inline(shared: &AppShared, owner: HWND) {
    let (_, title, text) = copy_result(shared, owner);
    with(|d| (d.message, d.error) = (Some((title.to_string(), text.replace("\n\n", "\n"))), None));
}

unsafe fn pick_language(hwnd: HWND) {
    let Some((Some(button), lang, now)) = with(|d| (d.find(id::LANGUAGE), d.lang, d.shared.config().language.clone())) else { return };
    let Ok(menu) = CreatePopupMenu() else { return };
    let options: Vec<(&str, &str)> =
        std::iter::once(("auto", lang.text().lang_auto)).chain(Lang::ALL.map(|l| (l.code(), l.native_name()))).collect();
    for (n, (key, name)) in options.iter().enumerate() {
        let check = if key.eq_ignore_ascii_case(&now) { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | check, n + 1, &HSTRING::from(*name));
    }
    let mut r = RECT::default();
    let _ = GetWindowRect(button, &mut r);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTALIGN, r.right, r.bottom + 2, 0, hwnd, None).0 as usize;
    let _ = DestroyMenu(menu);
    set_hot(0); // 메뉴가 떠 있는 동안 벗어난 마우스는 알림이 오지 않는다.
    if let Some((key, _)) = picked.checked_sub(1).and_then(|n| options.get(n)) {
        change(|c| c.language = key.to_string());
    }
}

fn step(value: u32, up: bool, min: u32, max: u32) -> u32 {
    // 직접 적은 83 같은 값도 5 단위로 맞춰 움직인다.
    let next = if up { value / 5 * 5 + 5 } else { value.saturating_sub(1) / 5 * 5 };
    next.clamp(min, max)
}

unsafe fn act(hwnd: HWND, id: usize) {
    let Some(shared) = with(|d| Arc::clone(&d.shared)) else { return };
    let go = |page: Page| {
        with(|d| {
            d.page = page;
            (d.error, d.message, d.device_page) = (None, None, 0);
        });
    };
    match id {
        id::BACK => {
            commit_fields();
            go(Page::Models);
        }
        id::ADDRESSES => go(Page::Addresses),
        id::START => {
            // 이미 켜져 있을 때 누르면 꺼지는 기능이라, 꺼져 있을 때만 부른다.
            if scene::is_offline(&shared.read().local.snap.llm) {
                worker::toggle_ollama(&shared);
            }
        }
        id::GET => platform::open(OLLAMA_SITE),
        id::SWAP => change(|c| c.auto_swap_unload = !c.auto_swap_unload),
        id::LANGUAGE => pick_language(hwnd),
        id::AUTOSTART => {
            if let Err(e) = platform::set_autostart(!platform::autostart_enabled()) {
                shared.balloon(shared.lang().text().autostart_title, e);
            }
            with(|d| d.autostart = platform::autostart_enabled());
        }
        id::UPDATES => change(|c| c.check_updates = !c.check_updates),
        id::CHECK_UPDATE => shared.check_update(),
        id::ALERTS => change(|c| c.alerts = !c.alerts),
        id::TEMP_DOWN | id::TEMP_UP => change(|c| c.gpu_temp_alert_c = step(c.gpu_temp_alert_c, id == id::TEMP_UP, 40, 120)),
        id::VRAM_DOWN | id::VRAM_UP => change(|c| c.vram_alert_pct = step(c.vram_alert_pct, id == id::VRAM_UP, 50, 100)),
        id::SHARE => {
            with(|d| d.message = None);
            change(|c| c.share = !c.share);
            if shared.config().share {
                copy_inline(&shared, hwnd);
            }
        }
        id::COPY => copy_inline(&shared, hwnd),
        id::MORE => {
            let count = shared.config().device_list().len();
            with(|d| {
                let pages = count.div_ceil(scene::devices_per_page(d.message.is_some())).max(1);
                d.device_page = (d.device_page.min(pages - 1) + 1) % pages;
            });
        }
        id::ADD => add_device(),
        _ if (id::NAV..id::NAV + scene::NAV.len()).contains(&id) => {
            commit_fields();
            go(scene::NAV[id - id::NAV]);
        }
        _ if (id::THEME..id::THEME + scene::THEMES.len()).contains(&id) => {
            change(|c| c.theme = scene::THEMES[id - id::THEME].into());
        }
        _ if (id::SIZE..id::SIZE + scene::SIZES.len()).contains(&id) => change(|c| c.ui_scale = scene::SIZES[id - id::SIZE]),
        _ if id >= id::REMOVE => change(|c| {
            let mut list = c.device_list();
            if id - id::REMOVE < list.len() {
                list.remove(id - id::REMOVE);
            }
            c.devices = list.iter().map(Device::code).collect();
        }),
        _ => return,
    }
    rebuild();
}

unsafe fn set_hot(next: usize) {
    let changed = with(|d| {
        let prev = std::mem::replace(&mut d.hot, next);
        (prev != next).then(|| (d.find(prev), d.find(next)))
    });
    let Some((prev, next)) = changed.flatten() else { return };
    if let Some(h) = next {
        // 창 밖으로 곧장 나가면 WM_SETCURSOR가 오지 않으므로 벗어날 때 알려 달라고 한다.
        let mut track = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: h,
            dwHoverTime: 0,
        };
        let _ = TrackMouseEvent(&mut track);
    }
    for h in [prev, next].into_iter().flatten() {
        let _ = InvalidateRect(h, None, false);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, code) = (wparam.0 & 0xFFFF, (wparam.0 >> 16) as u32 & 0xFFFF);
            let is_field = (id::FIELD..id::FIELD + scene::FIELDS).contains(&id);
            match id {
                id::ESCAPE => {
                    let _ = SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                id::ENTER => {
                    let focused = GetFocus();
                    let at = with(|d| d.children.iter().find(|(_, h)| *h == focused).map(|(i, _)| *i)).flatten().unwrap_or(0);
                    if at == id::CODE {
                        act(hwnd, id::ADD);
                    } else if (id::FIELD..id::FIELD + scene::FIELDS).contains(&at) {
                        commit_field(at);
                        rebuild();
                    } else {
                        act(hwnd, at);
                    }
                }
                _ if is_field && code == EN_KILLFOCUS => {
                    commit_field(id);
                    rebuild();
                }
                // 첫 글자를 넣거나 마지막 글자를 지우면 안내 글자까지 새로 그린다.
                id::CODE if code == EN_CHANGE => {
                    let _ = InvalidateRect(HWND(lparam.0 as *mut _), None, true);
                }
                _ if is_field || id == id::CODE => {}
                // 빠르게 두 번 누르면 두 번째는 더블클릭으로 온다.
                _ if code == BN_CLICKED || code == BN_DOUBLECLICKED => act(hwnd, id),
                _ => {}
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            with(|d| d.draw(hdc, &rc, |c, s| draw_scene(c, s)));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DRAWITEM => {
            let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
            let state = item.itemState.0;
            with(|d| {
                let at = Pointer {
                    hot: d.hot == item.CtlID as usize,
                    down: state & ODS_SELECTED.0 != 0,
                    focus: state & ODS_FOCUS.0 != 0 && state & ODS_NOFOCUSRECT.0 == 0,
                };
                d.draw(item.hDC, &item.rcItem, |c, s| {
                    if let Some(child) = s.children.iter().find(|c| c.id == item.CtlID as usize) {
                        draw_child(c, child, at);
                    }
                })
            });
            LRESULT(1)
        }
        WM_CTLCOLOREDIT => {
            let brush = with(|d| {
                let hdc = HDC(wparam.0 as *mut _);
                SetTextColor(hdc, colorref(d.palette().text));
                SetBkColor(hdc, colorref(d.palette().fill));
                d.field_brush
            });
            LRESULT(brush.unwrap_or_default().0 as isize)
        }
        WM_SETCURSOR => {
            let over = HWND(wparam.0 as *mut _);
            let hot = with(|d| d.children.iter().find(|(_, h)| *h == over).map(|(i, _)| *i)).flatten();
            set_hot(hot.unwrap_or(0));
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        // 다른 곳에서 바꾼 자동 실행과 Windows 색 모드를 창으로 돌아올 때 맞춘다.
        WM_ACTIVATE if wparam.0 & 0xFFFF != 0 => {
            refresh_autostart();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETTINGCHANGE => {
            rebuild();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            with(|d| {
                d.dpi = (wparam.0 & 0xFFFF) as u32;
                d.scene = Scene::default();
            });
            restyle();
            let r = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            rebuild();
            LRESULT(0)
        }
        WM_CLOSE => {
            commit_fields();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        // 자식 창이 사라지기 전에 비워서, 닫히는 중에 온 신호가 창을 다시 짜지 않게 한다.
        WM_DESTROY => {
            if let Some(d) = WINDOW.with(|d| d.borrow_mut().take()) {
                let _ = DeleteObject(HGDIOBJ(d.font.0));
                let _ = DeleteObject(HGDIOBJ(d.field_brush.0));
            }
            platform::trim_self();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_addresses_and_steps() {
        let t = Lang::Ko.text();
        assert_eq!(clean_url(" http://127.0.0.1:11434/ ", t), Ok("http://127.0.0.1:11434".into()));
        assert_eq!(clean_url("", t), Ok(String::new()));
        assert!(clean_url("localhost:11434", t).is_err());
        assert_eq!((step(85, true, 40, 120), step(83, true, 40, 120), step(83, false, 40, 120)), (90, 85, 80));
        assert_eq!((step(100, true, 50, 100), step(50, false, 50, 100), step(85, false, 40, 120)), (100, 50, 80));
        let mut cfg = AppConfig::default();
        for n in 0..scene::FIELDS {
            *scene::field_mut(&mut cfg, n) = n.to_string();
            assert_eq!(scene::field(&cfg, n), &n.to_string());
        }
    }

    /// REG-013: 언어를 바꾸면 예전 언어로 띄운 안내와 오류가 남지 않아야 한다.
    #[test]
    fn language_change_clears_old_messages() {
        let said = || (Some(("제목".to_string(), "본문".to_string())), Some((id::CODE, "오류".to_string())));
        let (mut lang, (mut message, mut error)) = (Lang::Ko, said());
        switch_language(&mut lang, Lang::Ko, &mut message, &mut error);
        assert_eq!((lang, (message.clone(), error.clone())), (Lang::Ko, said()), "언어가 그대로면 남겨 둔다");
        switch_language(&mut lang, Lang::De, &mut message, &mut error);
        assert_eq!((lang, message, error), (Lang::De, None, None));
    }

    #[test]
    fn colors_keep_their_channels() {
        assert_eq!(colorref(0x112233).0, 0x332211);
    }
}
