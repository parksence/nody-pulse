#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod renderer;
#[cfg(windows)]
mod state;
#[cfg(windows)]
mod telemetry;

#[cfg(not(windows))]
fn main() {
    eprintln!("nody-pulse GUI는 Windows 10/11 전용 네이티브 바이너리입니다. macOS/Linux에서는 nody-pulse-agent를 사용하세요.");
}

#[cfg(windows)]
fn main() {
    if let Err(e) = win_app::run() {
        eprintln!("nody-pulse error: {e:?}");
    }
}

#[cfg(windows)]
mod win_app {
    use crate::renderer::{window_size_for, HitAction, PulseRenderer, UiFlags};
    use crate::state::{ActiveNode, AppShared, WorkerCommand};
    use crate::telemetry::WinTelemetry;
    use nody_pulse_core::config::AppConfig;
    use nody_pulse_core::llm::LlmClient;
    use nody_pulse_core::model::{AdaptiveBackoff, LlmState, NodeSnapshot};
    use std::cell::RefCell;
    use std::mem::size_of;
    use std::process::Command;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{self, Receiver};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{
        GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
    };
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, ReleaseCapture, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT,
        MOD_SHIFT, MOD_WIN,
    };
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW, GetSystemMetrics,
        GetWindowLongW, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
        SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongW,
        SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, CREATESTRUCTW, CS_DBLCLKS,
        CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
        IDI_APPLICATION, LWA_ALPHA, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
        SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN,
        TPM_RIGHTALIGN, WM_APP, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_HOTKEY,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP,
        WM_SIZE, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
    };

    const WM_APP_REFRESH: u32 = WM_APP + 1;
    const WM_APP_TRAY: u32 = WM_APP + 2;
    const HOTKEY_TOGGLE_ID: i32 = 1;
    const TRAY_UID: u32 = 1001;

    const CMD_TOGGLE_VIS: usize = 2001;
    const CMD_TOGGLE_COMPACT: usize = 2002;
    const CMD_TOGGLE_PIN: usize = 2003;
    const CMD_TOGGLE_LOCK: usize = 2004;
    const CMD_UNLOAD_LLM: usize = 2005;
    const CMD_TOGGLE_OLLAMA: usize = 2006;
    const CMD_OPEN_CONFIG: usize = 2007;
    const CMD_QUIT: usize = 2099;
    const CMD_MODEL_BASE: usize = 3000;

    struct WindowState {
        shared: Arc<AppShared>,
        renderer: PulseRenderer,
        flags: UiFlags,
        tray_models: Vec<String>,
    }

    thread_local! {
        static APP: RefCell<Option<WindowState>> = const { RefCell::new(None) };
    }

    pub fn run() -> windows::core::Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

            // 단일 인스턴스 보장
            let _mutex = CreateMutexW(None, false, w!("Local\\NodyPulseSingleInstance"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return Ok(());
            }

            let cfg_path = AppConfig::default_path();
            let config = AppConfig::load_or_create(&cfg_path);
            let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
            let shared = AppShared::new(config.clone(), cmd_tx);

            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("NodyPulseNativeWidget");

            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let flags = UiFlags {
                compact: config.start_compact,
                pinned: config.start_pinned,
                ..UiFlags::default()
            };
            let has_remote = shared.snapshots.read().map(|s| s.has_remote).unwrap_or(false);
            let (win_w, win_h) = window_size_for(flags.compact, has_remote, false, 0);
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let start_x = (screen_w - win_w - 22).max(20);
            let start_y = 28;

            let ex_style = WS_EX_TOOLWINDOW
                | WS_EX_LAYERED
                | if flags.pinned { WS_EX_TOPMOST } else { windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0) };

            let hwnd = CreateWindowExW(
                ex_style,
                class_name,
                w!("Nody Pulse"),
                WS_POPUP,
                start_x,
                start_y,
                win_w,
                win_h,
                None,
                None,
                hinstance,
                None,
            )?;

            // Windows 11 네이티브 둥근 모서리 + 다크 Acrylic 백드롭
            let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 242, LWA_ALPHA);
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            // 3 = DWMSBT_TRANSIENTWINDOW (Windows 11 Acrylic)
            let backdrop: i32 = 3;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                size_of::<i32>() as u32,
            );

            // 화면 잠금/해제 이벤트 구독 (잠금 시 폴링 0%)
            let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);

            // 글로벌 단축키: Win + Shift + L
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_TOGGLE_ID,
                HOT_KEY_MODIFIERS(MOD_WIN.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
                b'L' as u32,
            );

            // 시스템 트레이 아이콘 등록
            add_tray_icon(hwnd, "Nody Pulse | Starting...");

            let renderer = PulseRenderer::new()?;
            APP.with(|cell| {
                *cell.borrow_mut() = Some(WindowState {
                    shared: Arc::clone(&shared),
                    renderer,
                    flags,
                    tray_models: Vec::new(),
                });
            });

            // 백그라운드 수집 + 모델 제어 스레드 시작
            let worker_shared = Arc::clone(&shared);
            let hwnd_raw = hwnd.0 as isize;
            std::thread::spawn(move || background_worker(worker_shared, cmd_rx, hwnd_raw));

            let _ = ShowWindow(hwnd, SW_SHOW);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = shared.cmd_tx.send(WorkerCommand::Shutdown);
            let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
            let _ = WTSUnRegisterSessionNotification(hwnd);
            remove_tray_icon(hwnd);
            Ok(())
        }
    }

    fn background_worker(shared: Arc<AppShared>, rx: Receiver<WorkerCommand>, hwnd_raw: isize) {
        let mut hw_sampler = WinTelemetry::new();
        let llm = LlmClient::new();
        let mut ollama_backoff = AdaptiveBackoff::new(shared.config.llm_poll_visible_ms, 20_000);
        let mut remote_backoff = AdaptiveBackoff::new(3_000, 20_000);
        let remote_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(350))
            .timeout_read(Duration::from_millis(800))
            .build();

        let mut last_llm_poll = Instant::now() - Duration::from_secs(60);
        let mut last_remote_poll = Instant::now() - Duration::from_secs(60);

        loop {
            let poll_ms = if shared.is_locked() {
                2000
            } else if shared.is_visible() {
                shared.config.hw_poll_visible_ms
            } else {
                shared.config.hw_poll_tray_ms
            };

            let mut force_llm = false;
            match rx.recv_timeout(Duration::from_millis(poll_ms)) {
                Ok(WorkerCommand::Shutdown) => break,
                Ok(WorkerCommand::ForceRefresh) => {
                    ollama_backoff.on_success();
                    remote_backoff.on_success();
                    force_llm = true;
                }
                Ok(WorkerCommand::LoadModel { node, model }) => {
                    handle_load_model(&shared, &llm, &remote_agent, node, &model, hwnd_raw);
                    ollama_backoff.on_success();
                    force_llm = true;
                }
                Ok(WorkerCommand::UnloadModel { node }) => {
                    handle_unload_model(&shared, &llm, &remote_agent, node);
                    force_llm = true;
                }
                Ok(WorkerCommand::ToggleOllama { node }) => {
                    if node == ActiveNode::Local {
                        toggle_local_ollama(&shared);
                        std::thread::sleep(Duration::from_millis(600));
                        ollama_backoff.on_success();
                        force_llm = true;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }

            if shared.is_locked() && !force_llm {
                continue;
            }

            let (hw, self_ram_kb) = hw_sampler.sample();
            let vram_total = hw.vram_total_mb.unwrap_or(0);

            let should_poll_llm =
                force_llm || last_llm_poll.elapsed().as_millis() as u64 >= ollama_backoff.next_delay_ms();
            let new_llm = if should_poll_llm {
                last_llm_poll = Instant::now();
                let snap = llm.poll_local(&shared.config.ollama_url, &shared.config.lm_studio_url, vram_total);
                if snap.state == LlmState::Offline {
                    ollama_backoff.on_failure();
                } else {
                    ollama_backoff.on_success();
                }
                Some(snap)
            } else {
                None
            };

            // 원격 M4 Mac mini 에이전트 조회 (설정된 경우만)
            let new_remote = if let Some(remote_url) = shared.config.remote_agent_url.as_deref() {
                if !remote_url.trim().is_empty()
                    && (force_llm
                        || last_remote_poll.elapsed().as_millis() as u64 >= remote_backoff.next_delay_ms())
                {
                    last_remote_poll = Instant::now();
                    let t0 = Instant::now();
                    let url = format!("{}/metrics", remote_url.trim_end_matches('/'));
                    match remote_agent.get(&url).call() {
                        Ok(resp) => match resp.into_json::<NodeSnapshot>() {
                            Ok(mut r) => {
                                r.latency_ms = Some(t0.elapsed().as_millis() as u32);
                                r.online = true;
                                r.name = shared.config.remote_node_name.clone();
                                remote_backoff.on_success();
                                Some(r)
                            }
                            Err(_) => {
                                remote_backoff.on_failure();
                                Some(NodeSnapshot::remote_default(&shared.config.remote_node_name))
                            }
                        },
                        Err(_) => {
                            remote_backoff.on_failure();
                            Some(NodeSnapshot::remote_default(&shared.config.remote_node_name))
                        }
                    }
                } else {
                    None
                }
            } else {
                None
            };

            // Dirty-flag diff 체크: 실제 표시 값이 바뀐 경우에만 UI 스레드 깨우기!
            let mut changed = false;
            if let Ok(mut guard) = shared.snapshots.write() {
                if guard.local.hw != hw || guard.local.self_ram_kb != self_ram_kb {
                    guard.local.hw = hw;
                    guard.local.self_ram_kb = self_ram_kb;
                    changed = true;
                }
                if let Some(l) = new_llm {
                    if guard.local.llm != l {
                        guard.local.llm = l;
                        changed = true;
                    }
                }
                if let Some(r) = new_remote {
                    let lat_str = r
                        .latency_ms
                        .map(|ms| format!("Tailscale {ms}ms"))
                        .unwrap_or_else(|| "Offline".to_string());
                    guard.local.bridge_status = lat_str;
                    guard.local.bridge_left = if r.online {
                        format!("{} 연결됨", r.name)
                    } else {
                        format!("{} 응답 대기", r.name)
                    };
                    if guard.remote.as_ref() != Some(&r) {
                        guard.remote = Some(r);
                        changed = true;
                    }
                }
            }

            if changed || force_llm {
                unsafe {
                    let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    fn handle_load_model(
        shared: &Arc<AppShared>,
        llm: &LlmClient,
        remote_agent: &ureq::Agent,
        node: ActiveNode,
        model: &str,
        hwnd_raw: isize,
    ) {
        let current_model = if let Ok(mut guard) = shared.snapshots.write() {
            let target = match node {
                ActiveNode::Local => &mut guard.local,
                ActiveNode::Remote => guard.remote.as_mut().unwrap_or(&mut guard.local),
            };
            let prev = target.llm.active_model.clone();
            target.llm.state = LlmState::Loading;
            target.llm.active_model = Some(model.to_string());
            prev
        } else {
            None
        };
        unsafe {
            let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
        }

        match node {
            ActiveNode::Local => {
                let _ = llm.load_ollama_model(
                    &shared.config.ollama_url,
                    model,
                    current_model.as_deref(),
                    shared.config.auto_swap_unload,
                    &shared.config.keep_alive,
                );
            }
            ActiveNode::Remote => {
                if let Some(url) = shared.config.remote_agent_url.as_deref() {
                    let endpoint = format!("{}/llm/load", url.trim_end_matches('/'));
                    let _ = remote_agent
                        .post(&endpoint)
                        .send_json(serde_json::json!({ "model": model }));
                }
            }
        }
    }

    fn handle_unload_model(shared: &Arc<AppShared>, llm: &LlmClient, remote_agent: &ureq::Agent, node: ActiveNode) {
        let active_name = shared.snapshots.read().ok().and_then(|g| match node {
            ActiveNode::Local => g.local.llm.active_model.clone(),
            ActiveNode::Remote => g.remote.as_ref().and_then(|r| r.llm.active_model.clone()),
        });
        match node {
            ActiveNode::Local => {
                if let Some(m) = active_name {
                    let _ = llm.unload_ollama_model(&shared.config.ollama_url, &m);
                }
            }
            ActiveNode::Remote => {
                if let Some(url) = shared.config.remote_agent_url.as_deref() {
                    let endpoint = format!("{}/llm/unload", url.trim_end_matches('/'));
                    let _ = remote_agent.post(&endpoint).call();
                }
            }
        }
    }

    fn toggle_local_ollama(shared: &Arc<AppShared>) {
        let is_offline = shared
            .snapshots
            .read()
            .map(|g| g.local.llm.state == LlmState::Offline)
            .unwrap_or(true);
        if is_offline {
            // 창 없이 백그라운드로 ollama serve 기동
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = Command::new("ollama")
                .arg("serve")
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        } else {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = Command::new("taskkill")
                .args(["/IM", "ollama.exe", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            let _ = Command::new("taskkill")
                .args(["/IM", "ollama app.exe", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }

    fn resize_widget(hwnd: HWND, st: &WindowState) {
        let (has_remote, installed_len) = st
            .shared
            .snapshots
            .read()
            .map(|s| {
                let n = match st.flags.active_node {
                    ActiveNode::Local => &s.local,
                    ActiveNode::Remote => s.remote.as_ref().unwrap_or(&s.local),
                };
                (s.has_remote, n.llm.installed.len())
            })
            .unwrap_or((false, 0));
        let (w, h) = window_size_for(st.flags.compact, has_remote, st.flags.model_menu_open, installed_len);
        let z_order = if st.flags.pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(hwnd, z_order, 0, 0, w, h, SWP_NOMOVE | SWP_NOACTIVATE);
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    fn set_click_through(hwnd: HWND, locked: bool) {
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let next = if locked {
                ex | WS_EX_TRANSPARENT.0 as i32
            } else {
                ex & !(WS_EX_TRANSPARENT.0 as i32)
            };
            SetWindowLongW(hwnd, GWL_EXSTYLE, next);
            let alpha = if locked { 188 } else { 242 };
            let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), alpha, LWA_ALPHA);
        }
    }

    fn toggle_visibility(hwnd: HWND, st: &WindowState) {
        let currently = st.shared.is_visible();
        unsafe {
            if currently {
                let _ = ShowWindow(hwnd, SW_HIDE);
                st.shared.visible.store(false, Ordering::Relaxed);
                // 트레이 최소화 시 미사용 메모리 페이지 즉시 반환!
                let _ = EmptyWorkingSet(GetCurrentProcess());
            } else {
                let z = if st.flags.pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
                let _ = SetWindowPos(hwnd, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_SHOWWINDOW);
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                st.shared.visible.store(true, Ordering::Relaxed);
                let _ = st.shared.cmd_tx.send(WorkerCommand::ForceRefresh);
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }

    unsafe fn add_tray_icon(hwnd: HWND, tip: &str) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        write_wide_buf(&mut nid.szTip, tip);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }

    unsafe fn update_tray_tip(hwnd: HWND, tip: &str) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        write_wide_buf(&mut nid.szTip, tip);
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }

    unsafe fn remove_tray_icon(hwnd: HWND) {
        let nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }

    fn write_wide_buf(buf: &mut [u16], text: &str) {
        buf.fill(0);
        for (dst, src) in buf.iter_mut().zip(text.encode_utf16().take(buf.len().saturating_sub(1))) {
            *dst = src;
        }
    }

    unsafe fn show_tray_menu(hwnd: HWND, st: &mut WindowState) {
        let Ok(menu) = CreatePopupMenu() else { return };
        let vis_lbl = if st.shared.is_visible() {
            w!("위젯 숨기기 (Win+Shift+L)")
        } else {
            w!("위젯 보이기 (Win+Shift+L)")
        };
        let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE_VIS, vis_lbl);
        let _ = AppendMenuW(
            menu,
            MF_STRING | if st.flags.compact { MF_CHECKED } else { windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(0) },
            CMD_TOGGLE_COMPACT,
            w!("미니 위젯 모드"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING | if st.flags.pinned { MF_CHECKED } else { windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(0) },
            CMD_TOGGLE_PIN,
            w!("항상 위 고정 (Pin)"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING | if st.flags.locked { MF_CHECKED } else { windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(0) },
            CMD_TOGGLE_LOCK,
            w!("클릭 통과 잠금 (Lock)"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        // 트레이에서 바로 모델 변경 서브메뉴!
        st.tray_models.clear();
        if let Ok(sub) = CreatePopupMenu() {
            let (installed, active_name) = st
                .shared
                .snapshots
                .read()
                .map(|s| {
                    let n = match st.flags.active_node {
                        ActiveNode::Local => &s.local,
                        ActiveNode::Remote => s.remote.as_ref().unwrap_or(&s.local),
                    };
                    (n.llm.installed.clone(), n.llm.active_model.clone())
                })
                .unwrap_or_default();

            if installed.is_empty() {
                let _ = AppendMenuW(sub, MF_STRING, 0, w!("(설치된 모델 없음)"));
            } else {
                for (i, m) in installed.iter().take(16).enumerate() {
                    st.tray_models.push(m.name.clone());
                    let label = format!("{} ({})\0", m.name, m.size_gb_str());
                    let wide: Vec<u16> = label.encode_utf16().collect();
                    let checked = if active_name.as_deref() == Some(m.name.as_str()) {
                        MF_CHECKED
                    } else {
                        windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(0)
                    };
                    let _ = AppendMenuW(sub, MF_STRING | checked, CMD_MODEL_BASE + i, PCWSTR(wide.as_ptr()));
                }
            }
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("설치된 모델 변경"));
        }

        let _ = AppendMenuW(menu, MF_STRING, CMD_UNLOAD_LLM, w!("모델 언로드 (VRAM 회수)"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE_OLLAMA, w!("Ollama 시작 / 중지"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_CONFIG, w!("설정 열기 (nody-pulse.toml)"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("종료"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PAINT => {
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        let mut rc = RECT::default();
                        let _ = GetClientRect(hwnd, &mut rc);
                        let w = (rc.right - rc.left).max(1) as u32;
                        let h = (rc.bottom - rc.top).max(1) as u32;
                        if let Ok(snaps) = st.shared.snapshots.read() {
                            let _ = st.renderer.paint(hwnd, w, h, &snaps, &st.flags);
                        }
                    }
                });
                let _ = ValidateRect(hwnd, None);
                LRESULT(0)
            }
            WM_SIZE | WM_DISPLAYCHANGE => {
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        let mut rc = RECT::default();
                        let _ = GetClientRect(hwnd, &mut rc);
                        let _ = st.renderer.ensure_target(
                            hwnd,
                            (rc.right - rc.left).max(1) as u32,
                            (rc.bottom - rc.top).max(1) as u32,
                        );
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_APP_REFRESH => {
                APP.with(|cell| {
                    if let Some(st) = cell.borrow().as_ref() {
                        if let Ok(snaps) = st.shared.snapshots.read() {
                            update_tray_tip(hwnd, &snaps.local.tray_tooltip());
                        }
                        if st.shared.is_visible() {
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_TOGGLE_ID {
                    APP.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
                            toggle_visibility(hwnd, st);
                        }
                    });
                }
                LRESULT(0)
            }
            WM_WTSSESSION_CHANGE => {
                let code = wparam.0 as u32;
                APP.with(|cell| {
                    if let Some(st) = cell.borrow().as_ref() {
                        if code == WTS_SESSION_LOCK {
                            st.shared.session_locked.store(true, Ordering::Relaxed);
                        } else if code == WTS_SESSION_UNLOCK {
                            st.shared.session_locked.store(false, Ordering::Relaxed);
                            let _ = st.shared.cmd_tx.send(WorkerCommand::ForceRefresh);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        let prev = st.renderer.hit_test(st.flags.hover_x, st.flags.hover_y);
                        let next = st.renderer.hit_test(x, y);
                        st.flags.hover_x = x;
                        st.flags.hover_y = y;
                        if prev != next {
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if y <= 38.0 {
                    APP.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            st.flags.compact = !st.flags.compact;
                            st.flags.model_menu_open = false;
                            resize_widget(hwnd, st);
                        }
                    });
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let mut start_drag = false;
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        match st.renderer.hit_test(x, y) {
                            Some(HitAction::DragHeader) => start_drag = true,
                            Some(HitAction::ToggleCompact) => {
                                st.flags.compact = !st.flags.compact;
                                st.flags.model_menu_open = false;
                                resize_widget(hwnd, st);
                            }
                            Some(HitAction::TogglePin) => {
                                st.flags.pinned = !st.flags.pinned;
                                resize_widget(hwnd, st);
                            }
                            Some(HitAction::ToggleLock) => {
                                st.flags.locked = !st.flags.locked;
                                set_click_through(hwnd, st.flags.locked);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            Some(HitAction::HideToTray) => {
                                st.flags.model_menu_open = false;
                                toggle_visibility(hwnd, st);
                            }
                            Some(HitAction::SelectNode(n)) => {
                                st.flags.active_node = n;
                                st.flags.model_menu_open = false;
                                resize_widget(hwnd, st);
                            }
                            Some(HitAction::ToggleModelMenu) => {
                                st.flags.model_menu_open = !st.flags.model_menu_open;
                                resize_widget(hwnd, st);
                            }
                            Some(HitAction::PickModel(model)) => {
                                st.flags.model_menu_open = false;
                                resize_widget(hwnd, st);
                                let _ = st.shared.cmd_tx.send(WorkerCommand::LoadModel {
                                    node: st.flags.active_node,
                                    model,
                                });
                            }
                            Some(HitAction::UnloadModel) => {
                                let _ = st.shared.cmd_tx.send(WorkerCommand::UnloadModel {
                                    node: st.flags.active_node,
                                });
                            }
                            Some(HitAction::ToggleOllama) => {
                                let _ = st.shared.cmd_tx.send(WorkerCommand::ToggleOllama {
                                    node: st.flags.active_node,
                                });
                            }
                            None => {
                                if st.flags.model_menu_open {
                                    st.flags.model_menu_open = false;
                                    resize_widget(hwnd, st);
                                } else {
                                    start_drag = true;
                                }
                            }
                        }
                    }
                });
                if start_drag {
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        show_tray_menu(hwnd, st);
                    }
                });
                LRESULT(0)
            }
            WM_APP_TRAY => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONDBLCLK || ev == WM_LBUTTONDOWN {
                    APP.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
                            toggle_visibility(hwnd, st);
                        }
                    });
                } else if ev == WM_RBUTTONUP {
                    APP.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            show_tray_menu(hwnd, st);
                        }
                    });
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        match id {
                            CMD_TOGGLE_VIS => toggle_visibility(hwnd, st),
                            CMD_TOGGLE_COMPACT => {
                                st.flags.compact = !st.flags.compact;
                                st.flags.model_menu_open = false;
                                resize_widget(hwnd, st);
                            }
                            CMD_TOGGLE_PIN => {
                                st.flags.pinned = !st.flags.pinned;
                                resize_widget(hwnd, st);
                            }
                            CMD_TOGGLE_LOCK => {
                                st.flags.locked = !st.flags.locked;
                                set_click_through(hwnd, st.flags.locked);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            CMD_UNLOAD_LLM => {
                                let _ = st.shared.cmd_tx.send(WorkerCommand::UnloadModel {
                                    node: st.flags.active_node,
                                });
                            }
                            CMD_TOGGLE_OLLAMA => {
                                let _ = st.shared.cmd_tx.send(WorkerCommand::ToggleOllama {
                                    node: st.flags.active_node,
                                });
                            }
                            CMD_OPEN_CONFIG => {
                                let path = AppConfig::default_path();
                                let _ = Command::new("notepad.exe").arg(path).spawn();
                            }
                            CMD_QUIT => {
                                let _ = DestroyWindow(hwnd);
                            }
                            n if n >= CMD_MODEL_BASE => {
                                let idx = n - CMD_MODEL_BASE;
                                if let Some(model) = st.tray_models.get(idx).cloned() {
                                    let _ = st.shared.cmd_tx.send(WorkerCommand::LoadModel {
                                        node: st.flags.active_node,
                                        model,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                });
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => {
                let _ = size_of::<CREATESTRUCTW>();
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }
}
