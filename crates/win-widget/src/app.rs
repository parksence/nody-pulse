//! 위젯 창과 메시지 처리.

use crate::platform::{self, Tray};
use crate::renderer::{window_size, HitAction, PulseRenderer, Sheet, UiFlags, HEADER_H, SHEET_ROWS};
use crate::settings;
use crate::state::{device_id, ActiveNode, AppShared, Update, Wake};
use crate::{updater, worker};
use nody_pulse_core::config::{AppConfig, ConfigFile, WindowPos};
use nody_pulse_core::model::InstalledModel;
use nody_pulse_core::monitor::vram_shortage;
use std::cell::RefCell;
use std::mem::size_of;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MonitorFromWindow, UpdateWindow, ValidateRect, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, UnregisterHotKey, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_REFRESH: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
pub const WM_APP_CONFIG: u32 = WM_APP + 3;
pub const WM_APP_BALLOON: u32 = WM_APP + 4;
/// 이 PC의 LLM 상태가 달라졌다. 열려 있는 설정 창이 이 신호로 화면을 맞춘다.
pub const WM_APP_LLM: u32 = WM_APP + 5;
/// 시작 작업이 끝난 뒤 한 번만 울려 쓰지 않는 메모리를 돌려준다.
const TRIM_TIMER: usize = 1;
const HOTKEY_TOGGLE: i32 = 1;

const CMD_TOGGLE_VIS: usize = 2001;
const CMD_TOGGLE_COMPACT: usize = 2002;
const CMD_TOGGLE_PIN: usize = 2003;
const CMD_TOGGLE_LOCK: usize = 2004;
const CMD_UNLOAD_LLM: usize = 2005;
const CMD_TOGGLE_OLLAMA: usize = 2006;
const CMD_OPEN_CONFIG: usize = 2007;
const CMD_AUTOSTART: usize = 2008;
const CMD_SETTINGS: usize = 2009;
const CMD_UPDATE: usize = 2010;
const CMD_CHECK_UPDATE: usize = 2011;
const CMD_COPY_CODE: usize = 2012;
const CMD_CLEAN: usize = 2013;
const CMD_QUIT: usize = 2099;
const CMD_MODEL_BASE: usize = 3000;

struct WindowState {
    shared: Arc<AppShared>,
    renderer: PulseRenderer,
    flags: UiFlags,
    tray: Tray,
    tray_models: Vec<InstalledModel>,
    taskbar_created: u32,
    scale: f32,
    /// 목록을 펼치느라 창을 옮겼다면 원래 있던 자리
    home: Option<(i32, i32)>,
}

thread_local! {
    static APP: RefCell<Option<WindowState>> = const { RefCell::new(None) };
}

/// 창 상태를 잠깐 빌려 읽고 쓴다.
///
/// `SetWindowPos`·`TrackPopupMenu`처럼 메시지를 동기로 다시 보내는 Win32 호출은
/// `wnd_proc`에 재진입하므로, 반드시 이 클로저 밖에서 불러야 한다.
fn with_app<R>(f: impl FnOnce(&mut WindowState) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn shared() -> Option<Arc<AppShared>> {
    with_app(|st| Arc::clone(&st.shared))
}

fn scale_for(hwnd: HWND, cfg: &AppConfig) -> f32 {
    if cfg.ui_scale > 0.0 {
        cfg.ui_scale
    } else {
        unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0
    }
}

/// 이미 떠 있으면 false. 업데이트 직후에는 이전 프로세스가 끝날 때까지 잠깐 기다린다.
unsafe fn acquire_single_instance(wait: bool) -> windows::core::Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(if wait { 15 } else { 0 });
    loop {
        // 핸들은 일부러 닫지 않는다. 프로세스가 끝날 때 함께 풀린다.
        let mutex = CreateMutexW(None, false, w!("Local\\NodyPulseSingleInstance"))?;
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return Ok(true);
        }
        let _ = CloseHandle(mutex);
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn is_dark(cfg: &AppConfig) -> bool {
    match cfg.theme.as_str() {
        "light" => false,
        "dark" => true,
        _ => platform::system_dark(),
    }
}

fn apply_theme(hwnd: HWND) {
    let dark = with_app(|st| {
        st.flags.dark = is_dark(&st.shared.config());
        st.flags.dark
    });
    unsafe {
        set_dwm(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE.0, dark.unwrap_or(false) as i32);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

pub fn run() -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let has_arg = |name: &str| std::env::args().any(|a| a == name);
        let updated = has_arg(platform::UPDATED_ARG);
        if !acquire_single_instance(updated || has_arg(platform::RESTARTED_ARG))? {
            return Ok(());
        }
        let exe = std::env::current_exe();

        let config_path = AppConfig::default_path();
        let (file, config, config_ok) = ConfigFile::open(config_path.clone());
        let (hw_tx, hw_rx) = mpsc::channel();
        let (llm_tx, llm_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let shared = AppShared::new(config, config_path, hw_tx, llm_tx, update_tx);
        let config = shared.config();

        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("NodyPulseNativeWidget");
        RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class_name,
            ..Default::default()
        });

        let flags = UiFlags { compact: config.start_compact, pinned: config.start_pinned, lang: shared.lang(), ..Default::default() };
        let topmost = if flags.pinned { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };

        // 저장된 위치가 지금 연결된 모니터 안일 때만 쓴다.
        let saved = WindowPos::load(&WindowPos::default_path())
            .filter(|p| !MonitorFromPoint(POINT { x: p.x + 40, y: p.y + 20 }, MONITOR_DEFAULTTONULL).is_invalid());
        let at = saved.unwrap_or(WindowPos { x: 0, y: 28 });
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | topmost,
            class_name,
            w!("Nody Pulse"),
            WS_POPUP,
            at.x,
            at.y,
            10,
            10,
            None,
            None,
            hinstance,
            None,
        )?;

        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        set_dwm(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE.0, DWMWCP_ROUND.0);

        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        let hotkey_ok = RegisterHotKey(hwnd, HOTKEY_TOGGLE, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, b'L' as u32).is_ok();

        let mut tray = Tray::new(hwnd, WM_APP_TRAY);
        tray.add();
        let scale = scale_for(hwnd, &config);
        let state = WindowState {
            shared: Arc::clone(&shared),
            renderer: PulseRenderer::new(shared.lang())?,
            flags,
            tray,
            tray_models: Vec::new(),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            scale,
            home: None,
        };
        APP.with(|cell| *cell.borrow_mut() = Some(state));
        shared.hwnd.store(hwnd.0 as isize, Ordering::Relaxed);

        apply_theme(hwnd);
        resize_widget(hwnd);
        if saved.is_none() {
            let (w, _) = window_rect_size(hwnd);
            let x = (GetSystemMetrics(SM_CXSCREEN) - w - 22).max(20);
            let _ = SetWindowPos(hwnd, None, x, at.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }

        shared.wake(Wake::Now);
        shared.sync_server();
        let [a, b, c] = std::array::from_fn(|_| Arc::clone(&shared));
        let workers = [
            std::thread::spawn(move || worker::hardware_loop(a, hw_rx, file)),
            std::thread::spawn(move || worker::llm_loop(b, llm_rx)),
        ];
        worker::start_remotes(&shared);
        std::thread::spawn(move || updater::run(c, update_rx));
        let lang = shared.lang();
        let t = lang.text();
        if updated {
            shared.balloon(t.update_done_title, lang.updated_to(env!("CARGO_PKG_VERSION")));
        }
        if !config_ok {
            shared.notice(ActiveNode::Local, t.config_err_default);
        }
        if !hotkey_ok {
            shared.balloon(t.hotkey_title, t.hotkey_taken);
        }

        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, TRIM_TIMER, 3000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            if settings::handle_message(&msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // 측정 스레드가 드라이버 핸들을 정리할 수 있게 잠깐 기다린다.
        shared.wake(Wake::Quit);
        let deadline = Instant::now() + Duration::from_secs(1);
        while workers.iter().any(|w| !w.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }

        // 받아 둔 새 버전은 그냥 종료할 때도 바꿔 두어, 다음에 켤 때 바로 쓰게 한다.
        let installed = shared.staged().map(|s| updater::install(&s));
        if let Some(Err(e)) = &installed {
            let text = HSTRING::from(format!("{}\n\n{e}", shared.lang().text().update_apply_err));
            MessageBoxW(None, &text, w!("Nody Pulse"), MB_OK | MB_ICONWARNING);
        }
        if let (true, Ok(exe)) = (shared.relaunch.load(Ordering::Relaxed), exe) {
            updater::relaunch(&exe, matches!(installed, Some(Ok(()))));
        }
        Ok(())
    }
}

pub unsafe fn set_dwm(hwnd: HWND, attr: i32, value: i32) {
    let attr = windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(attr);
    let _ = DwmSetWindowAttribute(hwnd, attr, &value as *const _ as *const _, size_of::<i32>() as u32);
}

unsafe fn window_rect_size(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = GetWindowRect(hwnd, &mut r);
    (r.right - r.left, r.bottom - r.top)
}

fn z_order(pinned: bool) -> HWND {
    if pinned {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    }
}

fn resize_widget(hwnd: HWND) {
    let Some((w, h, sheet_open)) = with_app(|st| {
        let (w, h) = window_size(&st.flags, &st.shared.read());
        let px = |v: f32| (v * st.scale).round() as i32;
        (px(w), px(h), st.flags.sheet != Sheet::None)
    }) else {
        return;
    };
    unsafe {
        // 커지면서 화면 밖으로 나가는 만큼만 안쪽으로 당기고, 목록을 닫으면 원래 자리로 돌려놓는다.
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        if (r.right - r.left, r.bottom - r.top) == (w, h) {
            let _ = InvalidateRect(hwnd, None, false);
            return;
        }
        let grew = w > r.right - r.left || h > r.bottom - r.top;
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if grew && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            let at = (r.left, r.top);
            r.left = r.left.min(mi.rcWork.right - w).max(mi.rcWork.left);
            r.top = r.top.min(mi.rcWork.bottom - h).max(mi.rcWork.top);
            if sheet_open && at != (r.left, r.top) {
                with_app(|st| st.home.get_or_insert(at).to_owned());
            }
        }
        if !sheet_open {
            if let Some((x, y)) = with_app(|st| st.home.take()).flatten() {
                (r.left, r.top) = (x, y);
            }
        }
        // 앞뒤 순서까지 바꾸면 열어 둔 설정 창을 덮는다.
        let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn set_click_through(hwnd: HWND, locked: bool) {
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as i32;
        SetWindowLongW(hwnd, GWL_EXSTYLE, if locked { ex | bit } else { ex & !bit });
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), if locked { 188 } else { 255 }, LWA_ALPHA);
    }
}

fn toggle_visibility(hwnd: HWND) {
    let Some((shared, pinned)) = with_app(|st| (Arc::clone(&st.shared), st.flags.pinned)) else {
        return;
    };
    unsafe {
        if shared.is_visible() {
            shared.visible.store(false, Ordering::Relaxed);
            let _ = ShowWindow(hwnd, SW_HIDE);
            // 숨길 때 당장 쓰지 않는 메모리 페이지를 OS에 돌려준다.
            platform::trim_self();
        } else {
            shared.visible.store(true, Ordering::Relaxed);
            let _ = SetWindowPos(hwnd, z_order(pinned), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(hwnd);
            shared.wake(Wake::Now);
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// VRAM이 모자랄 것 같으면 먼저 물어본 뒤 모델을 올린다.
fn pick_model(hwnd: HWND, model: InstalledModel) {
    let Some((shared, which)) = with_app(|st| (Arc::clone(&st.shared), st.flags.active_node)) else {
        return;
    };
    let shortage = {
        let s = shared.read();
        let snap = &s.node(which).snap;
        // 원격 에이전트는 항상 기존 모델을 내리고 올린다.
        let swaps = which != ActiveNode::Local || shared.config().auto_swap_unload;
        let reclaim = if swaps { snap.llm.vram_used_mb } else { 0 };
        vram_shortage(model.size_bytes, snap.hw.vram_total_mb, snap.hw.vram_used_mb, reclaim)
    };
    if let Some((need, free)) = shortage {
        let lang = shared.lang();
        let gb = |mb: u64| mb as f64 / 1024.0;
        let text = HSTRING::from(lang.vram_shortage_body(&model.name, gb(need), gb(free)));
        let title = HSTRING::from(lang.text().vram_warn_title);
        let style = MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_TOPMOST;
        if unsafe { MessageBoxW(hwnd, &text, &title, style) } != IDYES {
            return;
        }
    }
    worker::load_model(&shared, which, model);
}

/// 위젯 클릭과 트레이 메뉴가 함께 쓰는 동작 처리기.
fn apply_action(hwnd: HWND, action: HitAction) {
    let flags = |f: fn(&mut UiFlags)| {
        with_app(|st| f(&mut st.flags));
        resize_widget(hwnd);
    };
    match action {
        HitAction::DragHeader => unsafe {
            let _ = ReleaseCapture();
            let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
        },
        HitAction::HideToTray => {
            flags(|f| f.sheet = Sheet::None);
            toggle_visibility(hwnd);
        }
        HitAction::ToggleLock => {
            if let Some(locked) = with_app(|st| {
                st.flags.locked = !st.flags.locked;
                st.flags.locked
            }) {
                set_click_through(hwnd, locked);
            }
        }
        HitAction::ToggleCompact => flags(|f| {
            f.compact = !f.compact;
            f.sheet = Sheet::None;
        }),
        HitAction::TogglePin => {
            flags(|f| f.pinned = !f.pinned);
            if let Some(pinned) = with_app(|st| st.flags.pinned) {
                unsafe {
                    let _ = SetWindowPos(hwnd, z_order(pinned), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
        HitAction::NextGpu => flags(|f| f.gpu_index += 1),
        HitAction::SelectNode(n) => {
            with_app(|st| {
                st.flags.active_node = n;
                st.flags.gpu_index = 0;
                st.flags.sheet = Sheet::None;
            });
            resize_widget(hwnd);
        }
        HitAction::CloseSheet => flags(|f| f.sheet = Sheet::None),
        HitAction::OpenModels => {
            flags(|f| (f.sheet, f.sheet_offset, f.compact) = (Sheet::Models, 0, false));
            // 설치 목록은 1분 동안 다시 묻지 않으므로, 펼칠 때 새로 받은 모델까지 확인한다.
            if let Some(shared) = shared() {
                shared.wake(Wake::Now);
            }
        }
        // 간단히 보기에는 목록을 펼칠 자리가 없어 자세히 보기로 바꾼다.
        HitAction::OpenDevices => flags(|f| (f.sheet, f.sheet_offset, f.compact) = (Sheet::Devices, 0, false)),
        HitAction::PickModel(model) => {
            flags(|f| f.sheet = Sheet::None);
            pick_model(hwnd, model);
        }
        HitAction::CleanMemory => {
            if let Some(shared) = shared() {
                worker::clean_memory(&shared);
            }
        }
        HitAction::UnloadModel => {
            flags(|f| f.sheet = Sheet::None);
            if let Some((shared, which)) = with_app(|st| (Arc::clone(&st.shared), st.flags.active_node)) {
                worker::unload_models(&shared, which);
            }
        }
        HitAction::OpenSettings => run_command(hwnd, CMD_SETTINGS),
        HitAction::ApplyUpdate => run_command(hwnd, CMD_UPDATE),
        HitAction::Nothing => {}
        HitAction::ToggleOllama => {
            if let Some(shared) = shared() {
                worker::toggle_ollama(&shared);
            }
        }
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    // 메뉴가 떠 있는 동안에도 wnd_proc가 돌기 때문에 필요한 값만 복사하고 바로 놓는다.
    let Some((visible, flags, models, update, sharing, lang)) = with_app(|st| {
        let s = st.shared.read();
        let llm = &s.node(st.flags.active_node).snap.llm;
        let models: Vec<_> = llm.installed.iter().map(|m| (m.clone(), llm.is_loaded(m))).collect();
        st.tray_models = models.iter().map(|(m, _)| m.clone()).collect();
        (st.shared.is_visible(), st.flags.clone(), models, s.update.clone(), st.shared.config().share, st.shared.lang())
    }) else {
        return;
    };
    let t = lang.text();
    let checked = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
    let Ok(menu) = CreatePopupMenu() else { return };
    let item = |flags: MENU_ITEM_FLAGS, id: usize, text: &str| {
        let _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
    };
    let line = || {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    };

    match &update {
        Update::None => {}
        Update::Ready(tag) => item(MF_STRING, CMD_UPDATE, &lang.tray_restart_update(tag)),
        Update::Manual(tag) => item(MF_STRING, CMD_UPDATE, &lang.tray_download_update(tag)),
    }
    if update != Update::None {
        line();
    }
    item(MF_STRING, CMD_TOGGLE_VIS, &format!("{}\tWin+Shift+L", if visible { t.hide_widget } else { t.show_widget }));
    item(checked(flags.compact), CMD_TOGGLE_COMPACT, t.compact);
    item(checked(flags.pinned), CMD_TOGGLE_PIN, t.pin);
    item(checked(flags.locked), CMD_TOGGLE_LOCK, t.click_through);
    line();

    if let Ok(sub) = CreatePopupMenu() {
        if models.is_empty() {
            let _ = AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, &HSTRING::from(t.no_installed_models));
        }
        for (i, (m, loaded)) in models.iter().enumerate() {
            let text = HSTRING::from(format!("{}\t{}", m.name, m.size_gb_str()));
            let _ = AppendMenuW(sub, checked(*loaded), CMD_MODEL_BASE + i, &text);
        }
        let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, &HSTRING::from(t.change_model));
    }
    item(MF_STRING, CMD_UNLOAD_LLM, t.unload_model);
    item(MF_STRING, CMD_TOGGLE_OLLAMA, t.toggle_ollama);
    item(MF_STRING, CMD_CLEAN, t.clean_memory);
    line();
    item(checked(platform::autostart_enabled()), CMD_AUTOSTART, t.autostart_win);
    if sharing {
        item(MF_STRING, CMD_COPY_CODE, t.copy_pc_code);
    }
    item(MF_STRING, CMD_SETTINGS, t.settings_ellipsis);
    item(MF_STRING, CMD_OPEN_CONFIG, t.open_config);
    item(MF_STRING, CMD_CHECK_UPDATE, t.check_updates);
    line();
    item(MF_STRING, CMD_QUIT, t.quit);

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_RIGHTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
}

fn run_command(hwnd: HWND, id: usize) {
    match id {
        CMD_TOGGLE_VIS => toggle_visibility(hwnd),
        CMD_TOGGLE_COMPACT => apply_action(hwnd, HitAction::ToggleCompact),
        CMD_TOGGLE_PIN => apply_action(hwnd, HitAction::TogglePin),
        CMD_TOGGLE_LOCK => apply_action(hwnd, HitAction::ToggleLock),
        CMD_UNLOAD_LLM => apply_action(hwnd, HitAction::UnloadModel),
        CMD_TOGGLE_OLLAMA => apply_action(hwnd, HitAction::ToggleOllama),
        CMD_CLEAN => apply_action(hwnd, HitAction::CleanMemory),
        CMD_UPDATE => {
            let Some(s) = shared() else { return };
            if s.staged().is_some() {
                s.relaunch.store(true, Ordering::Relaxed);
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            } else {
                platform::open(nody_pulse_core::update::RELEASES_URL);
            }
        }
        CMD_COPY_CODE => {
            if let Some(s) = shared() {
                settings::copy_code(&s, hwnd);
            }
        }
        CMD_CHECK_UPDATE => {
            if let Some(s) = shared() {
                s.check_update();
            }
        }
        CMD_AUTOSTART => {
            if let Err(e) = platform::set_autostart(!platform::autostart_enabled()) {
                if let Some(s) = shared() {
                    s.balloon(s.lang().text().autostart_title, e);
                }
            }
            settings::refresh_autostart();
        }
        CMD_SETTINGS => {
            if let Some(s) = shared() {
                settings::show(&s);
            }
        }
        CMD_OPEN_CONFIG => {
            if let Some(s) = shared() {
                let _ = std::process::Command::new("notepad.exe").arg(&s.config_path).spawn();
            }
        }
        CMD_QUIT => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        n if n >= CMD_MODEL_BASE => {
            if let Some(m) = with_app(|st| st.tray_models.get(n - CMD_MODEL_BASE).cloned()).flatten() {
                pick_model(hwnd, m);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
            with_app(|st| {
                let snaps = st.shared.read();
                let _ = st.renderer.paint(hwnd, (w, h), st.scale, &snaps, &mut st.flags);
            });
            let _ = ValidateRect(hwnd, None);
        }
        WM_SIZE | WM_DISPLAYCHANGE => {
            let _ = InvalidateRect(hwnd, None, false);
        }
        WM_DPICHANGED => {
            with_app(|st| st.scale = scale_for(hwnd, &st.shared.config()));
            let r = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            resize_widget(hwnd);
        }
        WM_APP_CONFIG => {
            with_app(|st| {
                st.scale = scale_for(hwnd, &st.shared.config());
                st.flags.lang = st.shared.lang();
                let gone = match st.flags.active_node {
                    ActiveNode::Local => false,
                    ActiveNode::Remote(id) => st.shared.read().remotes.iter().all(|(d, _)| device_id(d) != id),
                };
                if gone {
                    st.flags.active_node = ActiveNode::Local;
                    st.flags.sheet = Sheet::None;
                }
            });
            apply_theme(hwnd);
            resize_widget(hwnd);
            if let Some(shared) = shared() {
                worker::start_remotes(&shared);
            }
            settings::refresh();
        }
        WM_APP_LLM => settings::refresh(),
        WM_TIMER if wparam.0 == TRIM_TIMER => {
            let _ = KillTimer(hwnd, TRIM_TIMER);
            platform::trim_self();
        }
        WM_SETTINGCHANGE => apply_theme(hwnd),
        WM_APP_REFRESH => {
            // 트레이 호출은 메시지를 다시 부를 수 있어 창 상태를 놓은 뒤에 한다.
            let info = with_app(|st| {
                let s = st.shared.read();
                (s.local.snap.llm.state, s.local.snap.tray_tooltip(), st.shared.is_visible())
            });
            if let Some((state, tip, visible)) = info {
                with_app(|st| st.tray.update(state, &tip));
                if visible {
                    // 펼친 목록의 줄 수가 바뀌었으면 창 높이도 맞춘다.
                    resize_widget(hwnd);
                }
            }
        }
        WM_APP_BALLOON => {
            if let Some(shared) = shared() {
                for (title, text) in shared.take_balloons() {
                    with_app(|st| st.tray.balloon(&title, &text));
                }
            }
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_TOGGLE => toggle_visibility(hwnd),
        WM_WTSSESSION_CHANGE => {
            if let Some(shared) = shared() {
                match wparam.0 as u32 {
                    WTS_SESSION_LOCK => shared.session_locked.store(true, Ordering::Relaxed),
                    WTS_SESSION_UNLOCK => {
                        shared.session_locked.store(false, Ordering::Relaxed);
                        shared.wake(Wake::Now);
                    }
                    _ => {}
                }
            }
        }
        WM_MOUSEMOVE => {
            let changed = with_app(|st| {
                let (x, y) = mouse_pos(lparam, st.scale);
                let prev = st.renderer.hit_test(st.flags.hover_x, st.flags.hover_y);
                st.flags.hover_x = x;
                st.flags.hover_y = y;
                prev != st.renderer.hit_test(x, y)
            });
            if changed == Some(true) {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        WM_MOUSEWHEEL => {
            let up = ((wparam.0 >> 16) & 0xFFFF) as i16 > 0;
            with_app(|st| {
                let s = st.shared.read();
                let len = st.flags.sheet.len(&s, st.flags.active_node);
                let at = st.flags.sheet_offset;
                st.flags.sheet_offset = if up { at.saturating_sub(1) } else { (at + 1).min(len.saturating_sub(SHEET_ROWS)) };
            });
            let _ = InvalidateRect(hwnd, None, false);
        }
        WM_LBUTTONDBLCLK | WM_LBUTTONDOWN => {
            // 클릭 영역은 마지막으로 그린 화면의 것이다. 밀린 그리기를 먼저 끝내야 스크롤 전 줄을 고르지 않는다.
            let _ = UpdateWindow(hwnd);
            let hit = with_app(|st| {
                let (x, y) = mouse_pos(lparam, st.scale);
                (y, st.renderer.hit_test(x, y).unwrap_or(HitAction::DragHeader))
            });
            match hit {
                Some((y, HitAction::DragHeader)) if msg == WM_LBUTTONDBLCLK => {
                    if y <= HEADER_H {
                        apply_action(hwnd, HitAction::ToggleCompact);
                    }
                }
                Some((_, action)) => apply_action(hwnd, action),
                None => {}
            }
        }
        WM_NCLBUTTONDBLCLK => {}
        WM_EXITSIZEMOVE => {
            with_app(|st| st.home = None);
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() {
                WindowPos { x: r.left, y: r.top }.save(&WindowPos::default_path());
            }
        }
        WM_RBUTTONUP => show_tray_menu(hwnd),
        WM_APP_TRAY => match (lparam.0 & 0xFFFF) as u32 {
            WM_LBUTTONDOWN => toggle_visibility(hwnd),
            WM_RBUTTONUP => show_tray_menu(hwnd),
            _ => {}
        },
        WM_COMMAND => run_command(hwnd, wparam.0 & 0xFFFF),
        WM_DESTROY => {
            // 창 핸들이 살아 있을 때 정리해야 유령 트레이 아이콘이 남지 않는다.
            let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE);
            let _ = WTSUnRegisterSessionNotification(hwnd);
            // Direct2D 객체를 스레드 로컬 소멸자(프로세스 종료 단계)에 맡기면 비정상 종료한다.
            if let Some(st) = APP.with(|cell| cell.borrow_mut().take()) {
                st.shared.hwnd.store(0, Ordering::Relaxed);
                st.tray.remove();
            }
            PostQuitMessage(0);
        }
        _ => {
            if with_app(|st| st.taskbar_created == msg) == Some(true) {
                with_app(|st| st.tray.add());
                return LRESULT(0);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }
    LRESULT(0)
}

fn mouse_pos(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x / scale, y / scale)
}
