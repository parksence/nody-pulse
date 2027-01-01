//! 표준 Windows 컨트롤로 만든 설정 창. 저장하면 파일에 쓰고 바로 반영한다.

use crate::platform;
use crate::state::AppShared;
use nody_pulse_core::config::AppConfig;
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetSysColorBrush, COLOR_BTNFACE, HFONT, HGDIOBJ,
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
    Field { label: "Ollama 주소", get: |c| c.ollama_url.clone(), set: |c, v| { c.ollama_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "LM Studio 주소", get: |c| c.lm_studio_url.clone(), set: |c, v| { c.lm_studio_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "LM Studio 토큰 (선택)", get: |c| c.lm_studio_token.clone(), set: |c, v| { c.lm_studio_token = v.trim().into(); Ok(()) }, secret: true },
    Field { label: "llama.cpp 주소", get: |c| c.llama_cpp_url.clone(), set: |c, v| { c.llama_cpp_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "vLLM 주소", get: |c| c.vllm_url.clone(), set: |c, v| { c.vllm_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "원격 장비 이름", get: |c| c.remote_node_name.clone(), set: |c, v| { c.remote_node_name = v.trim().into(); Ok(()) }, secret: false },
    Field { label: "원격 에이전트 주소", get: |c| c.remote_agent_url.clone(), set: |c, v| { c.remote_agent_url = url(v)?; Ok(()) }, secret: false },
    Field { label: "원격 에이전트 토큰", get: |c| c.remote_agent_token.clone(), set: |c, v| { c.remote_agent_token = v.trim().into(); Ok(()) }, secret: true },
    Field {
        label: "화면 배율 (0 = 자동)",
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
    Field { label: "GPU 온도 알림 (°C)", get: |c| c.gpu_temp_alert_c.to_string(), set: |c, v| { c.gpu_temp_alert_c = number(v, 40, 120, "GPU 온도는 40~120 사이로 적어 주세요.")?; Ok(()) }, secret: false },
    Field { label: "VRAM 알림 (%)", get: |c| c.vram_alert_pct.to_string(), set: |c, v| { c.vram_alert_pct = number(v, 50, 100, "VRAM 알림은 50~100 사이로 적어 주세요.")?; Ok(()) }, secret: false },
];

const CHECKS: [PCWSTR; 4] = [
    w!("모델을 바꿀 때 기존 모델을 먼저 내리기"),
    w!("GPU 온도와 VRAM 알림 받기"),
    w!("하루에 한 번 새 버전 확인하기"),
    w!("Windows를 시작할 때 함께 실행"),
];

fn check_states(c: &AppConfig) -> [bool; 4] {
    [c.auto_swap_unload, c.alerts, c.check_updates, platform::autostart_enabled()]
}

struct Dialog {
    shared: Arc<AppShared>,
    hwnd: HWND,
    edits: Vec<HWND>,
    checks: Vec<HWND>,
    font: HFONT,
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
        hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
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
    let font = CreateFontW(
        -px(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Malgun Gothic"),
    );
    let child = |class: PCWSTR, text: &HSTRING, style: u32, id: usize, x: i32, y: i32, w: i32, h: i32| {
        let ex = if (ID_FIELD..ID_CHECK).contains(&id) { WS_EX_CLIENTEDGE } else { WINDOW_EX_STYLE(0) };
        let c = CreateWindowExW(
            ex, class, text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            px(x), px(y), px(w), px(h), hwnd, HMENU(id as *mut _), inst, None,
        )?;
        SendMessageW(c, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        Ok::<HWND, windows::core::Error>(c)
    };

    let cfg = shared.config();
    let mut y = 16;
    let mut edits = Vec::new();
    for (i, f) in FIELDS.iter().enumerate() {
        child(w!("STATIC"), &f.label.into(), 0, 0, 16, y + 4, 150, 20)?;
        let secret = if f.secret { ES_PASSWORD as u32 } else { 0 };
        let style = WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | secret;
        edits.push(child(w!("EDIT"), &(f.get)(&cfg).into(), style, ID_FIELD + i, 172, y, 270, 24)?);
        y += 31;
    }
    y += 6;
    let mut checks = Vec::new();
    for (i, (text, on)) in CHECKS.iter().zip(check_states(&cfg)).enumerate() {
        let text = HSTRING::from_wide(text.as_wide())?;
        let c = child(w!("BUTTON"), &text, WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32, ID_CHECK + i, 16, y, 426, 22)?;
        let state = if on { BST_CHECKED } else { BST_UNCHECKED };
        SendMessageW(c, BM_SETCHECK, WPARAM(state.0 as usize), LPARAM(0));
        checks.push(c);
        y += 26;
    }
    y += 10;
    child(w!("BUTTON"), &"저장".into(), WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32, ID_SAVE, 262, y, 86, 30)?;
    child(w!("BUTTON"), &"취소".into(), WS_TABSTOP.0, ID_CANCEL, 356, y, 86, 30)?;
    y += 46;

    let mut rc = RECT { left: 0, top: 0, right: px(458), bottom: px(y) };
    AdjustWindowRectExForDpi(&mut rc, style, false, ex, dpi)?;
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
    let top = ((GetSystemMetrics(SM_CYSCREEN) - h) / 2).max(0);
    SetWindowPos(hwnd, HWND_TOPMOST, x, top, w, h, SWP_SHOWWINDOW)?;

    let first = edits[0];
    DIALOG.with(|d| *d.borrow_mut() = Some(Dialog { shared: Arc::clone(shared), hwnd, edits, checks, font }));
    let _ = SetFocus(first);
    Ok(())
}

unsafe fn text_of(h: HWND) -> String {
    let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
    let n = GetWindowTextW(h, &mut buf) as usize;
    String::from_utf16_lossy(&buf[..n])
}

unsafe fn save(hwnd: HWND) {
    let Some((shared, edits, checks)) =
        DIALOG.with(|d| d.borrow().as_ref().map(|d| (Arc::clone(&d.shared), d.edits.clone(), d.checks.clone())))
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
        WM_NCDESTROY => {
            if let Some(d) = DIALOG.with(|d| d.borrow_mut().take()) {
                let _ = DeleteObject(HGDIOBJ(d.font.0));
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
        assert!((FIELDS[0].set)(&mut out, "localhost:11434").is_err());
        assert!((FIELDS[8].set)(&mut out, "9").is_err());
    }
}
