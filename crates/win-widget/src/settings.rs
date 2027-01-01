//! 표준 Windows 컨트롤을 두 단으로 배치한 설정 창. 저장하면 파일에 쓰고 바로 반영한다.

use crate::platform;
use crate::state::AppShared;
use nody_pulse_agent::share::Reach;
use nody_pulse_core::config::AppConfig;
use nody_pulse_core::device::Device;
use nody_pulse_core::i18n::{Lang, Text};
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetSysColorBrush, COLOR_WINDOW, HFONT, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED, EM_SETCUEBANNER};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

const ID_SAVE: usize = 1; // IDOK. Enter 키로도 저장된다.
const ID_CANCEL: usize = 2; // IDCANCEL. Esc 키로도 닫힌다.
const ID_FIELD: usize = 100;
const ID_CHECK: usize = 200;
const ID_CODE: usize = 150;
const ID_DEVICES: usize = 151;
const ID_THEME: usize = 300;
const ID_LANGUAGE: usize = 301;
const ID_ADD: usize = 310;
const ID_REMOVE: usize = 311;
const ID_COPY: usize = 312;

const THEME_KEYS: [&str; 3] = ["auto", "light", "dark"];

fn theme_label(key: &str, t: &Text) -> &'static str {
    match key {
        "light" => t.theme_light,
        "dark" => t.theme_dark,
        _ => t.theme_auto_win,
    }
}

fn language_options(t: &Text) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![("auto", t.lang_auto)];
    for lang in Lang::ALL {
        out.push((lang.code(), lang.native_name()));
    }
    out
}

struct Field {
    label: fn(&Text) -> &'static str,
    get: fn(&AppConfig) -> String,
    /// 값을 읽어 설정에 넣는다. 잘못된 값이면 안내 문구를 돌려준다.
    set: fn(&mut AppConfig, &str, &Text) -> Result<(), &'static str>,
    secret: bool,
}

fn url(v: &str, t: &Text) -> Result<String, &'static str> {
    let v = v.trim().trim_end_matches('/');
    if v.is_empty() || v.starts_with("http://") {
        Ok(v.to_string())
    } else {
        Err(t.err_bad_url)
    }
}

fn number(v: &str, min: u32, max: u32, msg: &'static str) -> Result<u32, &'static str> {
    v.trim().parse().ok().filter(|n| (min..=max).contains(n)).ok_or(msg)
}

const FIELDS: [Field; 8] = [
    Field { label: |_| "Ollama", get: |c| c.ollama_url.clone(), set: |c, v, t| { c.ollama_url = url(v, t)?; Ok(()) }, secret: false },
    Field { label: |_| "LM Studio", get: |c| c.lm_studio_url.clone(), set: |c, v, t| { c.lm_studio_url = url(v, t)?; Ok(()) }, secret: false },
    Field { label: |t| t.lm_token, get: |c| c.lm_studio_token.clone(), set: |c, v, _| { c.lm_studio_token = v.trim().into(); Ok(()) }, secret: true },
    Field { label: |_| "llama.cpp", get: |c| c.llama_cpp_url.clone(), set: |c, v, t| { c.llama_cpp_url = url(v, t)?; Ok(()) }, secret: false },
    Field { label: |_| "vLLM", get: |c| c.vllm_url.clone(), set: |c, v, t| { c.vllm_url = url(v, t)?; Ok(()) }, secret: false },
    Field {
        label: |t| t.scale_label,
        get: |c| c.ui_scale.to_string(),
        set: |c, v, t| {
            let n: f32 = v.trim().parse().map_err(|_| t.err_bad_scale)?;
            if n != 0.0 && !(0.75..=4.0).contains(&n) {
                return Err(t.err_scale_range);
            }
            c.ui_scale = n;
            Ok(())
        },
        secret: false,
    },
    Field { label: |t| t.gpu_temp_label, get: |c| c.gpu_temp_alert_c.to_string(), set: |c, v, t| { c.gpu_temp_alert_c = number(v, 40, 120, t.err_gpu_temp_range)?; Ok(()) }, secret: false },
    Field { label: |t| t.vram_pct_label, get: |c| c.vram_alert_pct.to_string(), set: |c, v, t| { c.vram_alert_pct = number(v, 50, 100, t.err_vram_range)?; Ok(()) }, secret: false },
];

const CHECKS: [fn(&Text) -> &'static str; 5] = [
    |t| t.chk_swap,
    |t| t.chk_alerts,
    |t| t.chk_updates,
    |t| t.autostart_win,
    |t| t.chk_share_pc,
];

fn check_states(c: &AppConfig) -> [bool; 5] {
    [c.auto_swap_unload, c.alerts, c.check_updates, platform::autostart_enabled(), c.share]
}

#[derive(Clone, Copy)]
enum Row {
    Field(usize),
    Theme,
    Language,
    Check(usize),
    /// 등록한 장비 목록과 추가·삭제
    Devices,
    /// 연결 코드 복사
    Share,
}

/// 왼쪽 단과 오른쪽 단의 구역. FIELDS 순서대로 배치해야 edits의 순서도 맞는다.
type Sections = &'static [(fn(&Text) -> &'static str, &'static [Row])];
const LEFT: Sections = &[
    (|t| t.sec_llm, &[Row::Field(0), Row::Field(1), Row::Field(2), Row::Field(3), Row::Field(4)]),
    (|t| t.sec_display, &[Row::Theme, Row::Language, Row::Field(5)]),
    (|t| t.sec_alerts, &[Row::Field(6), Row::Field(7), Row::Check(1)]),
];
const RIGHT: Sections = &[
    (|t| t.sec_devices, &[Row::Devices]),
    (|t| t.sec_share_pc, &[Row::Check(4), Row::Share]),
    (|t| t.sec_behavior, &[Row::Check(0), Row::Check(2), Row::Check(3)]),
];

struct Dialog {
    shared: Arc<AppShared>,
    lang: Lang,
    hwnd: HWND,
    edits: Vec<HWND>,
    checks: Vec<HWND>,
    theme: HWND,
    language: HWND,
    code: HWND,
    list: HWND,
    devices: Vec<Device>,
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
        shared.balloon(shared.lang().text().settings, e.message());
    }
}

unsafe fn create(shared: &Arc<AppShared>) -> windows::core::Result<()> {
    let lang = shared.lang();
    let t = lang.text();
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
        ex, class, &HSTRING::from(t.settings_title), style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, inst, None,
    )?;

    let dpi = GetDpiForWindow(hwnd).max(96);
    let px = |v: i32| v * dpi as i32 / 96;
    let face = HSTRING::from(lang.win_dialog_font());
    let font = |size: i32, weight: i32| CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, &face);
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
    let (mut theme, mut language, mut code, mut list) = (HWND::default(), HWND::default(), HWND::default(), HWND::default());
    let mut bottom = 0;
    for (x, sections) in [(24, LEFT), (396, RIGHT)] {
        let mut y = 20;
        for (title_fn, rows) in sections {
            child(w!("STATIC"), &HSTRING::from(title_fn(t)), 0, 0, heading, (x, y, 320, 22))?;
            y += 32;
            for row in *rows {
                let label = |text: &str| child(w!("STATIC"), &text.into(), 0, 0, body, (x, y + 4, 124, 20));
                match *row {
                    Row::Field(i) => {
                        let f = &FIELDS[i];
                        label((f.label)(t))?;
                        let style = tab | ES_AUTOHSCROLL as u32 | if f.secret { ES_PASSWORD as u32 } else { 0 };
                        edits.push(child(w!("EDIT"), &(f.get)(&cfg).into(), style, ID_FIELD + i, body, (x + 128, y, 212, 25))?);
                        y += 33;
                    }
                    Row::Theme => {
                        label(t.theme_label)?;
                        let style = tab | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32;
                        theme = child(w!("COMBOBOX"), &HSTRING::new(), style, ID_THEME, body, (x + 128, y, 212, 200))?;
                        for key in THEME_KEYS {
                            let label = HSTRING::from(theme_label(key, t));
                            SendMessageW(theme, CB_ADDSTRING, WPARAM(0), LPARAM(label.as_ptr() as isize));
                        }
                        let now = THEME_KEYS.iter().position(|key| *key == cfg.theme).unwrap_or(0);
                        SendMessageW(theme, CB_SETCURSEL, WPARAM(now), LPARAM(0));
                        y += 33;
                    }
                    Row::Language => {
                        label(t.language_label)?;
                        let style = tab | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32;
                        language = child(w!("COMBOBOX"), &HSTRING::new(), style, ID_LANGUAGE, body, (x + 128, y, 212, 240))?;
                        let opts = language_options(t);
                        for (_, name) in &opts {
                            let label = HSTRING::from(*name);
                            SendMessageW(language, CB_ADDSTRING, WPARAM(0), LPARAM(label.as_ptr() as isize));
                        }
                        let now = opts.iter().position(|(key, _)| key.eq_ignore_ascii_case(&cfg.language)).unwrap_or(0);
                        SendMessageW(language, CB_SETCURSEL, WPARAM(now), LPARAM(0));
                        y += 33;
                    }
                    Row::Devices => {
                        let style = tab | WS_VSCROLL.0 | LBS_NOINTEGRALHEIGHT as u32;
                        list = child(w!("LISTBOX"), &HSTRING::new(), style, ID_DEVICES, body, (x, y, 252, 88))?;
                        child(w!("BUTTON"), &HSTRING::from(t.remove), tab, ID_REMOVE, body, (x + 260, y, 80, 27))?;
                        y += 96;
                        code = child(w!("EDIT"), &HSTRING::new(), tab | ES_AUTOHSCROLL as u32, ID_CODE, body, (x, y, 252, 25))?;
                        let hint = HSTRING::from(t.code_placeholder);
                        SendMessageW(code, EM_SETCUEBANNER, WPARAM(1), LPARAM(hint.as_ptr() as isize));
                        child(w!("BUTTON"), &HSTRING::from(t.add), tab, ID_ADD, body, (x + 260, y - 1, 80, 27))?;
                        y += 33;
                    }
                    Row::Share => {
                        child(w!("STATIC"), &HSTRING::from(t.share_note_win), 0, 0, body, (x, y + 2, 340, 56))?;
                        y += 62;
                        let off = if cfg.share { 0 } else { WS_DISABLED.0 };
                        child(w!("BUTTON"), &HSTRING::from(t.copy_code_btn), tab | off, ID_COPY, body, (x, y, 148, 28))?;
                        y += 34;
                    }
                    Row::Check(i) => {
                        let text = HSTRING::from((CHECKS[i])(t));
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
    child(w!("BUTTON"), &HSTRING::from(t.save), tab | BS_DEFPUSHBUTTON as u32, ID_SAVE, body, (540, bottom, 94, 32))?;
    child(w!("BUTTON"), &HSTRING::from(t.cancel), tab, ID_CANCEL, body, (642, bottom, 94, 32))?;

    let mut rc = RECT { left: 0, top: 0, right: px(760), bottom: px(bottom + 52) };
    AdjustWindowRectExForDpi(&mut rc, style, false, ex, dpi)?;
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
    let top = ((GetSystemMetrics(SM_CYSCREEN) - h) / 2).max(0);
    SetWindowPos(hwnd, HWND_TOPMOST, x, top, w, h, SWP_SHOWWINDOW)?;

    let first = edits[0];
    DIALOG.with(|d| {
        *d.borrow_mut() = Some(Dialog {
            shared: Arc::clone(shared),
            lang,
            hwnd,
            edits,
            checks,
            theme,
            language,
            code,
            list,
            devices: cfg.device_list(),
            fonts: [body, heading],
        });
    });
    fill_devices();
    let _ = SetFocus(first);
    Ok(())
}

unsafe fn text_of(h: HWND) -> String {
    let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
    let n = GetWindowTextW(h, &mut buf) as usize;
    String::from_utf16_lossy(&buf[..n])
}

unsafe fn fill_devices() {
    let Some((list, names)) = DIALOG.with(|d| {
        d.borrow().as_ref().map(|d| (d.list, d.devices.iter().map(|d| format!("{}  ({})", d.name, d.addr)).collect::<Vec<_>>()))
    }) else {
        return;
    };
    SendMessageW(list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
    for name in names {
        SendMessageW(list, LB_ADDSTRING, WPARAM(0), LPARAM(HSTRING::from(name).as_ptr() as isize));
    }
}

/// 입력한 연결 코드를 목록에 넣는다. 코드가 잘못됐으면 안내하고 false를 돌려준다.
unsafe fn add_device(hwnd: HWND) -> bool {
    let Some((code, lang)) = DIALOG.with(|d| d.borrow().as_ref().map(|d| (d.code, d.lang))) else { return false };
    let text = text_of(code);
    if text.trim().is_empty() {
        return true;
    }
    match Device::parse(&text) {
        Ok(device) => {
            DIALOG.with(|d| {
                if let Some(d) = d.borrow_mut().as_mut() {
                    // 같은 주소를 다시 넣으면 새 코드로 바꾼다.
                    d.devices.retain(|o| o.addr != device.addr);
                    d.devices.push(device);
                }
            });
            let _ = SetWindowTextW(code, w!(""));
            fill_devices();
            true
        }
        Err(_) => {
            let t = lang.text();
            MessageBoxW(hwnd, &HSTRING::from(t.err_bad_code), &HSTRING::from(t.check_settings_title), MB_OK | MB_ICONWARNING);
            let _ = SetFocus(code);
            false
        }
    }
}

unsafe fn remove_device() {
    let Some(list) = DIALOG.with(|d| d.borrow().as_ref().map(|d| d.list)) else { return };
    let at = SendMessageW(list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
    DIALOG.with(|d| {
        if let Some(d) = d.borrow_mut().as_mut() {
            if at >= 0 && (at as usize) < d.devices.len() {
                d.devices.remove(at as usize);
            }
        }
    });
    fill_devices();
}

/// 연결 코드를 클립보드에 넣고 어떻게 쓰는지 알려 준다.
pub fn copy_code(shared: &AppShared, owner: HWND) {
    let t = shared.lang().text();
    let (title, text, icon) = match shared.connection_code() {
        None if !shared.is_sharing_active() => (t.code_title, t.share_not_running, MB_ICONWARNING),
        None => (t.code_title, t.no_network_addr, MB_ICONWARNING),
        Some((code, reach)) => match (platform::copy_text(owner, &code), reach) {
            (Err(_), _) => (t.code_title, t.copy_failed, MB_ICONWARNING),
            (Ok(()), Reach::Tailscale) => (t.code_copied_title, t.copied_tailscale, MB_ICONINFORMATION),
            (Ok(()), Reach::LocalNetwork) => (t.code_copied_title, t.copied_lan, MB_ICONINFORMATION),
        },
    };
    unsafe {
        MessageBoxW(owner, &HSTRING::from(text), &HSTRING::from(title), MB_OK | icon | MB_TOPMOST);
    }
}

unsafe fn save(hwnd: HWND) {
    // 코드를 붙여 넣고 '추가'를 누르지 않은 채 저장해도 등록한다.
    if !add_device(hwnd) {
        return;
    }
    let Some((shared, lang, edits, checks, theme, language)) = DIALOG.with(|d| {
        d.borrow().as_ref().map(|d| {
            (Arc::clone(&d.shared), d.lang, d.edits.clone(), d.checks.clone(), d.theme, d.language)
        })
    }) else {
        return;
    };
    let t = lang.text();
    let mut cfg = (*shared.config()).clone();
    for (f, h) in FIELDS.iter().zip(&edits) {
        if let Err(msg) = (f.set)(&mut cfg, &text_of(*h), t) {
            let text = HSTRING::from(format!("{}\n\n{msg}", (f.label)(t)));
            MessageBoxW(hwnd, &text, &HSTRING::from(t.check_settings_title), MB_OK | MB_ICONWARNING);
            let _ = SetFocus(*h);
            return;
        }
    }
    let on = |i: usize| SendMessageW(checks[i], BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as u32 == BST_CHECKED.0;
    cfg.auto_swap_unload = on(0);
    cfg.alerts = on(1);
    cfg.check_updates = on(2);
    cfg.share = on(4);
    cfg.devices = DIALOG.with(|d| d.borrow().as_ref().map(|d| d.devices.iter().map(Device::code).collect())).unwrap_or_default();
    let picked_theme = SendMessageW(theme, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
    cfg.theme = (*THEME_KEYS.get(picked_theme).unwrap_or(&THEME_KEYS[0])).into();
    let lang_opts = language_options(t);
    let picked_lang = SendMessageW(language, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
    cfg.language = lang_opts.get(picked_lang).map_or("auto", |(k, _)| *k).into();
    if let Err(e) = platform::set_autostart(on(3)).and_then(|()| cfg.save(&shared.config_path)) {
        MessageBoxW(hwnd, &HSTRING::from(e), &HSTRING::from(t.save_failed_title), MB_OK | MB_ICONERROR);
        return;
    }
    let newly_shared = cfg.share && !shared.config().share;
    shared.apply_config(cfg);
    let _ = DestroyWindow(hwnd);
    if newly_shared && shared.is_sharing_active() {
        copy_code(&shared, HWND::default());
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                ID_SAVE => save(hwnd),
                ID_ADD => {
                    add_device(hwnd);
                }
                ID_REMOVE => remove_device(),
                ID_COPY => {
                    if let Some(s) = DIALOG.with(|d| d.borrow().as_ref().map(|d| Arc::clone(&d.shared))) {
                        copy_code(&s, hwnd);
                    }
                }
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
        let t = Lang::Ko.text();
        let src = AppConfig {
            lm_studio_token: "secret".into(),
            ui_scale: 1.5,
            gpu_temp_alert_c: 77,
            ..Default::default()
        };
        let mut out = AppConfig::default();
        for f in &FIELDS {
            (f.set)(&mut out, &(f.get)(&src), t).unwrap();
        }
        assert_eq!(out, src);
        let placed: Vec<usize> = LEFT
            .iter()
            .chain(RIGHT)
            .flat_map(|(_, rows)| rows.iter())
            .filter_map(|r| if let Row::Field(i) = r { Some(*i) } else { None })
            .collect();
        assert_eq!(placed, (0..FIELDS.len()).collect::<Vec<_>>());
        assert!((FIELDS[0].set)(&mut out, "localhost:11434", t).is_err());
        assert!((FIELDS[5].set)(&mut out, "9", t).is_err());
    }
}
