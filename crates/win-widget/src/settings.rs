//! 표준 Windows 컨트롤을 두 단으로 배치한 설정 창. 저장하면 파일에 쓰고 바로 반영한다.

use crate::platform;
use crate::state::AppShared;
use nody_pulse_core::config::AppConfig;
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetSysColorBrush, COLOR_WINDOW, HFONT, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

const ID_SAVE: usize = 1; // IDOK. Enter 키로도 저장된다.
const ID_CANCEL: usize = 2; // IDCANCEL. Esc 키로도 닫힌다.
const ID_FIELD: usize = 100;
const ID_CHECK: usize = 200;
const ID_THEME: usize = 300;

const THEMES: [(&str, PCWSTR); 3] =
    [("auto", w!("Windows 설정에 맞춤")), ("light", w!("밝게")), ("dark", w!("어둡게"))];

struct Field {
    label: &'static str,
    get: fn(&AppConfig) -> String,
    /// 값을 읽어 설정에 넣는다. 잘못된 값이면 안내 문구를 돌려준다.
    set: fn(&mut AppConfig, &str) -> Result<(), &'static str>,
    secret: bool,
}

fn url(v: &str) -> Result<String, &'static str> {
    let v = v.trim().trim_end_matches('/');
    if v.is_empty() || v.starts_with("http://") {
        Ok(v.to_string())
    } else {
        Err("http://로 시작하는 주소를 넣거나 비워 주세요.")
    }
}

fn number(v: &str, min: u32, max: u32, msg: &'static str) -> Result<u32, &'static str> {
    v.trim().parse().ok().filter(|n| (min..=max).contains(n)).ok_or(msg)
}

const FIELDS: [Field; 11] = [
    Field { label: "Ollama", get: |c| c.ollama_url.clone(), set: |c, v| { c.ollama_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "LM Studio", get: |c| c.lm_studio_url.clone(), set: |c, v| { c.lm_studio_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "LM Studio 토큰", get: |c| c.lm_studio_token.clone(), set: |c, v| { c.lm_studio_token = v.trim().into(); Ok(()) }, secret: true },
    Field { label: "llama.cpp", get: |c| c.llama_cpp_url.clone(), set: |c, v| { c.llama_cpp_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "vLLM", get: |c| c.vllm_url.clone(), set: |c, v| { c.vllm_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "이름", get: |c| c.remote_node_name.clone(), set: |c, v| { c.remote_node_name = v.trim().into(); Ok(()) }, secret: false },
    Field { label: "에이전트 주소", get: |c| c.remote_agent_url.clone(), set: |c, v| { c.remote_agent_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "에이전트 토큰", get: |c| c.remote_agent_token.clone(), set: |c, v| { c.remote_agent_token = v.trim().into(); Ok(()) }, secret: true },
    Field {
        label: "배율 (0은 자동)",
        get: |c| c.ui_scale.to_string(),
        set: |c, v| {
            let n: f32 = v.trim().parse().map_err(|_| "화면 배율은 1.5 같은 숫자로 적어 주세요.")?;
            if n != 0.0 && !(0.75..=4.0).contains(&n) {
                return Err("화면 배율은 0 또는 0.75~4 사이로 적어 주세요.");
            }
            c.ui_scale = n;
            Ok(())
        },
        secret: false,
    },
    Field { label: "GPU 온도 (°C)", get: |c| c.gpu_temp_alert_c.to_string(), set: |c, v| { c.gpu_temp_alert_c = number(v, 40, 120, "GPU 온도는 40~120 사이로 적어 주세요.")?; Ok(()) }, secret: false },
    Field { label: "VRAM 사용률 (%)", get: |c| c.vram_alert_pct.to_string(), set: |c, v| { c.vram_alert_pct = number(v, 50, 100, "VRAM 알림은 50~100 사이로 적어 주세요.")?; Ok(()) }, secret: false },
];

const CHECKS: [PCWSTR; 4] = [
    w!("모델을 바꿀 때 기존 모델을 먼저 내리기"),
    w!("기준을 넘으면 알림 받기"),
    w!("새 버전 자동으로 받아 두기"),
    w!("Windows를 시작할 때 함께 실행"),
];

fn check_states(c: &AppConfig) -> [bool; 4] {
    [c.auto_swap_unload, c.alerts, c.check_updates, platform::autostart_enabled()]
}

#[derive(Clone, Copy)]
enum Row {
    Field(usize),
    Theme,
    Check(usize),
}

/// 왼쪽 단과 오른쪽 단의 구역. FIELDS 순서대로 배치해야 edits의 순서도 맞는다.
type Sections = &'static [(&'static str, &'static [Row])];
const LEFT: Sections = &[
    ("로컬 LLM 서버", &[Row::Field(0), Row::Field(1), Row::Field(2), Row::Field(3), Row::Field(4)]),
    ("원격 장비", &[Row::Field(5), Row::Field(6), Row::Field(7)]),
];
const RIGHT: Sections = &[
    ("화면", &[Row::Theme, Row::Field(8)]),
    ("알림", &[Row::Field(9), Row::Field(10), Row::Check(1)]),
    ("동작", &[Row::Check(0), Row::Check(2), Row::Check(3)]),
];

struct Dialog {
    shared: Arc<AppShared>,
    hwnd: HWND,
    edits: Vec<HWND>,
    checks: Vec<HWND>,
    theme: HWND,
    fonts: [HFONT; 2],
}

thread_local! {
    static DIALOG: RefCell<Option<Dialog>> = const { RefCell::new(None) };
}

fn current() -> Option<HWND> {
    DIALOG.with(|d| d.borrow().as_ref().map(|d| d.hwnd))
}

/// Tab 이동과 Enter·Esc를 처리한다. 메시지 루프에서 부른다.
pub fn handle_dialog_key(msg: &MSG) -> bool {
    current().is_some_and(|h| unsafe { IsDialogMessageW(h, msg) }.as_bool())
}

pub fn show(shared: &Arc<AppShared>) {
    if let Some(h) = current() {
        unsafe {
            let _ = SetForegroundWindow(h);
        }
        return;
    }
    if let Err(e) = unsafe { create(shared) } {
        shared.balloon("설정", format!("설정 창을 열지 못했습니다: {}", e.message()));
    }
}

unsafe fn create(shared: &Arc<AppShared>) -> windows::core::Result<()> {
    let inst = GetModuleHandleW(None)?;
    let class = w!("NodyPulseSettings");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: inst.into(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hIcon: LoadIconW(inst, PCWSTR(1 as *const u16)).unwrap_or_default(),
        hbrBackground: GetSysColorBrush(COLOR_WINDOW),
        lpszClassName: class,
        ..Default::default()
    });
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    let ex = WS_EX_TOPMOST;
    let hwnd = CreateWindowExW(
        ex, class, w!("Nody Pulse 설정"), style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, inst, None,
    )?;

    let dpi = GetDpiForWindow(hwnd).max(96);
    let px = |v: i32| v * dpi as i32 / 96;
    let font = |size: i32, weight: i32| {
        CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w!("Malgun Gothic"))
    };
    let (body, heading) = (font(12, 400), font(14, 700));
    let child = |class: PCWSTR, text: &HSTRING, style: u32, id: usize, font: HFONT, (x, y, w, h): (i32, i32, i32, i32)| {
        let ex = if (ID_FIELD..ID_CHECK).contains(&id) { WS_EX_CLIENTEDGE } else { WINDOW_EX_STYLE(0) };
        let c = CreateWindowExW(
            ex, class, text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            px(x), px(y), px(w), px(h), hwnd, HMENU(id as *mut _), inst, None,
        )?;
        SendMessageW(c, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        Ok::<HWND, windows::core::Error>(c)
    };
    let tab = WS_TABSTOP.0;

    let cfg = shared.config();
    let states = check_states(&cfg);
    let (mut edits, mut checks) = (Vec::new(), vec![HWND::default(); CHECKS.len()]);
    let mut theme = HWND::default();
    let mut bottom = 0;
    for (x, sections) in [(24, LEFT), (396, RIGHT)] {
        let mut y = 20;
        for (title, rows) in sections {
            child(w!("STATIC"), &HSTRING::from(*title), 0, 0, heading, (x, y, 320, 22))?;
            y += 32;
            for row in *rows {
                let label = |text: &str| child(w!("STATIC"), &text.into(), 0, 0, body, (x, y + 4, 124, 20));
                match *row {
                    Row::Field(i) => {
                        let f = &FIELDS[i];
                        label(f.label)?;
                        let style = tab | ES_AUTOHSCROLL as u32 | if f.secret { ES_PASSWORD as u32 } else { 0 };
                        edits.push(child(w!("EDIT"), &(f.get)(&cfg).into(), style, ID_FIELD + i, body, (x + 128, y, 212, 25))?);
                        y += 33;
                    }
                    Row::Theme => {
                        label("화면 모드")?;
                        let style = tab | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32;
                        theme = child(w!("COMBOBOX"), &HSTRING::new(), style, ID_THEME, body, (x + 128, y, 212, 200))?;
                        for (_, name) in THEMES {
                            SendMessageW(theme, CB_ADDSTRING, WPARAM(0), LPARAM(name.0 as isize));
                        }
                        let now = THEMES.iter().position(|(key, _)| *key == cfg.theme).unwrap_or(0);
                        SendMessageW(theme, CB_SETCURSEL, WPARAM(now), LPARAM(0));
                        y += 33;
                    }
                    Row::Check(i) => {
                        let text = HSTRING::from_wide(CHECKS[i].as_wide())?;
                        let c = child(w!("BUTTON"), &text, tab | BS_AUTOCHECKBOX as u32, ID_CHECK + i, body, (x, y, 340, 24))?;
                        let state = if states[i] { BST_CHECKED } else { BST_UNCHECKED };
                        SendMessageW(c, BM_SETCHECK, WPARAM(state.0 as usize), LPARAM(0));
                        checks[i] = c;
                        y += 28;
                    }
                }
            }
            y += 16;
        }
        bottom = bottom.max(y);
    }
    child(w!("BUTTON"), &"저장".into(), tab | BS_DEFPUSHBUTTON as u32, ID_SAVE, body, (540, bottom, 94, 32))?;
    child(w!("BUTTON"), &"취소".into(), tab, ID_CANCEL, body, (642, bottom, 94, 32))?;

    let mut rc = RECT { left: 0, top: 0, right: px(760), bottom: px(bottom + 52) };
    AdjustWindowRectExForDpi(&mut rc, style, false, ex, dpi)?;
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
    let top = ((GetSystemMetrics(SM_CYSCREEN) - h) / 2).max(0);
    SetWindowPos(hwnd, HWND_TOPMOST, x, top, w, h, SWP_SHOWWINDOW)?;

    let first = edits[0];
    DIALOG.with(|d| *d.borrow_mut() = Some(Dialog { shared: Arc::clone(shared), hwnd, edits, checks, theme, fonts: [body, heading] }));
    let _ = SetFocus(first);
    Ok(())
}

unsafe fn text_of(h: HWND) -> String {
    let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
    let n = GetWindowTextW(h, &mut buf) as usize;
    String::from_utf16_lossy(&buf[..n])
}

unsafe fn save(hwnd: HWND) {
    let Some((shared, edits, checks, theme)) = DIALOG
        .with(|d| d.borrow().as_ref().map(|d| (Arc::clone(&d.shared), d.edits.clone(), d.checks.clone(), d.theme)))
    else {
        return;
    };
    let mut cfg = (*shared.config()).clone();
    for (f, h) in FIELDS.iter().zip(&edits) {
        if let Err(msg) = (f.set)(&mut cfg, &text_of(*h)) {
            let text = HSTRING::from(format!("{}\n\n{msg}", f.label));
            MessageBoxW(hwnd, &text, w!("설정을 확인해 주세요"), MB_OK | MB_ICONWARNING);
            let _ = SetFocus(*h);
            return;
        }
    }
    let on = |i: usize| SendMessageW(checks[i], BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as u32 == BST_CHECKED.0;
    cfg.auto_swap_unload = on(0);
    cfg.alerts = on(1);
    cfg.check_updates = on(2);
    let picked = SendMessageW(theme, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
    cfg.theme = THEMES.get(picked).unwrap_or(&THEMES[0]).0.into();
    if let Err(e) = platform::set_autostart(on(3)).and_then(|()| cfg.save(&shared.config_path)) {
        MessageBoxW(hwnd, &HSTRING::from(e), w!("저장하지 못했습니다"), MB_OK | MB_ICONERROR);
        return;
    }
    shared.apply_config(cfg);
    let _ = DestroyWindow(hwnd);
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                ID_SAVE => save(hwnd),
                ID_CANCEL => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        // 글자와 체크 상자 뒤도 창과 같은 흰 바탕으로 칠한다.
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize),
        WM_NCDESTROY => {
            if let Some(d) = DIALOG.with(|d| d.borrow_mut().take()) {
                for f in d.fonts {
                    let _ = DeleteObject(HGDIOBJ(f.0));
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_round_trips_and_validates() {
        let src = AppConfig {
            remote_agent_url: "http://100.1.2.3:19434".into(),
            remote_agent_token: "secret".into(),
            ui_scale: 1.5,
            gpu_temp_alert_c: 77,
            ..Default::default()
        };
        let mut out = AppConfig::default();
        for f in &FIELDS {
            (f.set)(&mut out, &(f.get)(&src)).unwrap();
        }
        assert_eq!(out, src);
        let placed: Vec<usize> = LEFT
            .iter()
            .chain(RIGHT)
            .flat_map(|(_, rows)| rows.iter())
            .filter_map(|r| if let Row::Field(i) = r { Some(*i) } else { None })
            .collect();
        assert_eq!(placed, (0..FIELDS.len()).collect::<Vec<_>>());
        assert!((FIELDS[0].set)(&mut out, "localhost:11434").is_err());
        assert!((FIELDS[8].set)(&mut out, "9").is_err());
    }
}
