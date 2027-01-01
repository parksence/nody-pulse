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
        SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, CS_DBLCLKS,
        CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
        IDI_APPLICATION, LWA_ALPHA, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
        SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN,
        TPM_RIGHTALIGN, WM_APP, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_HOTKEY,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP,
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

    /// 창 상태를 잠깐 빌려 읽고 쓴다.
    ///
    /// `SetWindowPos`·`TrackPopupMenu`처럼 메시지를 동기로 다시 보내는 Win32 호출은
    /// `wnd_proc`에 재진입하므로, 반드시 이 클로저 밖에서 불러야 한다.
    fn with_app<R>(f: impl FnOnce(&mut WindowState) -> R) -> Option<R> {
        APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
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
            let _ = shared.cmd_tx.send(WorkerCommand::ForceRefresh);
            let worker_shared = Arc::clone(&shared);
            let hwnd_raw = hwnd.0 as isize;
            let worker = std::thread::spawn(move || background_worker(worker_shared, cmd_rx, hwnd_raw));

            let _ = ShowWindow(hwnd, SW_SHOW);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // NVML을 정리할 수 있게 수집 스레드가 끝나기를 잠깐 기다린다. LLM 로드 중이면 그냥 나간다.
            let _ = shared.cmd_tx.send(WorkerCommand::Shutdown);
            let deadline = Instant::now() + Duration::from_secs(1);
            while !worker.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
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

        let mut last_llm_poll: Option<Instant> = None;
        let mut last_remote_poll: Option<Instant> = None;
        let is_due = |last: Option<Instant>, delay_ms: u64| {
            last.map_or(true, |t| t.elapsed() >= Duration::from_millis(delay_ms))
        };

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
                force_llm || is_due(last_llm_poll, ollama_backoff.next_delay_ms());
            let new_llm = if should_poll_llm {
                last_llm_poll = Some(Instant::now());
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
                    && (force_llm || is_due(last_remote_poll, remote_backoff.next_delay_ms()))
                {
                    last_remote_poll = Some(Instant::now());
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
                ActiveNode::Remote => {
                    if let Some(ref mut r) = guard.remote {
                        r
                    } else {
                        &mut guard.local
                    }
                }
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

    fn resize_widget(hwnd: HWND) {
        let Some((w, h, z_order)) = with_app(|st| {
            let (has_remote, installed_len) = st
                .shared
                .snapshots
                .read()
                .map(|s| (s.has_remote, s.node(st.flags.active_node).llm.installed.len()))
                .unwrap_or((false, 0));
            let (w, h) = window_size_for(st.flags.compact, has_remote, st.flags.model_menu_open, installed_len);
            (w, h, if st.flags.pinned { HWND_TOPMOST } else { HWND_NOTOPMOST })
        }) else {
            return;
        };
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

    fn toggle_visibility(hwnd: HWND) {
        let Some((shared, pinned)) = with_app(|st| (Arc::clone(&st.shared), st.flags.pinned)) else {
            return;
        };
        unsafe {
            if shared.is_visible() {
                shared.visible.store(false, Ordering::Relaxed);
                let _ = ShowWindow(hwnd, SW_HIDE);
                // 숨길 때 당장 쓰지 않는 메모리 페이지를 OS에 돌려준다.
                let _ = EmptyWorkingSet(GetCurrentProcess());
            } else {
                shared.visible.store(true, Ordering::Relaxed);
                let z = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
                let _ = SetWindowPos(hwnd, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                let _ = SetForegroundWindow(hwnd);
                let _ = shared.cmd_tx.send(WorkerCommand::ForceRefresh);
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }

    /// 위젯 클릭과 트레이 메뉴가 함께 쓰는 단일 동작 처리기.
    fn apply_action(hwnd: HWND, action: HitAction) {
        match action {
            HitAction::DragHeader => unsafe {
                let _ = ReleaseCapture();
                let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            },
            HitAction::HideToTray => {
                with_app(|st| st.flags.model_menu_open = false);
                resize_widget(hwnd);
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
            HitAction::ToggleCompact => {
                with_app(|st| {
                    st.flags.compact = !st.flags.compact;
                    st.flags.model_menu_open = false;
                });
                resize_widget(hwnd);
            }
            HitAction::TogglePin => {
                with_app(|st| st.flags.pinned = !st.flags.pinned);
                resize_widget(hwnd);
            }
            HitAction::SelectNode(n) => {
                with_app(|st| {
                    st.flags.active_node = n;
                    st.flags.model_menu_open = false;
                });
                resize_widget(hwnd);
            }
            HitAction::ToggleModelMenu => {
                with_app(|st| st.flags.model_menu_open = !st.flags.model_menu_open);
                resize_widget(hwnd);
            }
            HitAction::PickModel(model) => {
                with_app(|st| {
                    st.flags.model_menu_open = false;
                    let node = st.flags.active_node;
                    let _ = st.shared.cmd_tx.send(WorkerCommand::LoadModel { node, model });
                });
                resize_widget(hwnd);
            }
            HitAction::UnloadModel => {
                with_app(|st| {
                    let node = st.flags.active_node;
                    let _ = st.shared.cmd_tx.send(WorkerCommand::UnloadModel { node });
                });
            }
            HitAction::ToggleOllama => {
                with_app(|st| {
                    let node = st.flags.active_node;
                    let _ = st.shared.cmd_tx.send(WorkerCommand::ToggleOllama { node });
                });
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
        let max_len = buf.len().saturating_sub(1);
        for (dst, src) in buf.iter_mut().zip(text.encode_utf16().take(max_len)) {
            *dst = src;
        }
    }

    unsafe fn show_tray_menu(hwnd: HWND) {
        // 메뉴가 떠 있는 동안에도 wnd_proc가 돌기 때문에 필요한 값만 복사하고 바로 놓는다.
        let Some((visible, flags, models, active)) = with_app(|st| {
            let (models, active) = st
                .shared
                .snapshots
                .read()
                .map(|s| {
                    let llm = &s.node(st.flags.active_node).llm;
                    (llm.installed.iter().take(16).cloned().collect::<Vec<_>>(), llm.active_model.clone())
                })
                .unwrap_or_default();
            st.tray_models = models.iter().map(|m| m.name.clone()).collect();
            (st.shared.is_visible(), st.flags.clone(), models, active)
        }) else {
            return;
        };
        let checked = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };

        let Ok(menu) = CreatePopupMenu() else { return };
        let vis_lbl = if visible {
            w!("위젯 숨기기 (Win+Shift+L)")
        } else {
            w!("위젯 보이기 (Win+Shift+L)")
        };
        let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE_VIS, vis_lbl);
        let _ = AppendMenuW(menu, checked(flags.compact), CMD_TOGGLE_COMPACT, w!("미니 위젯 모드"));
        let _ = AppendMenuW(menu, checked(flags.pinned), CMD_TOGGLE_PIN, w!("항상 위 고정 (Pin)"));
        let _ = AppendMenuW(menu, checked(flags.locked), CMD_TOGGLE_LOCK, w!("클릭 통과 잠금 (Lock)"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        if let Ok(sub) = CreatePopupMenu() {
            if models.is_empty() {
                let _ = AppendMenuW(sub, MF_STRING, 0, w!("(설치된 모델 없음)"));
            }
            for (i, m) in models.iter().enumerate() {
                let wide: Vec<u16> = format!("{} ({})\0", m.name, m.size_gb_str()).encode_utf16().collect();
                let is_active = active.as_deref() == Some(m.name.as_str());
                let _ = AppendMenuW(sub, checked(is_active), CMD_MODEL_BASE + i, PCWSTR(wide.as_ptr()));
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
                let (w, h) = client_size(hwnd);
                with_app(|st| {
                    if let Ok(snaps) = st.shared.snapshots.read() {
                        let _ = st.renderer.paint(hwnd, w, h, &snaps, &st.flags);
                    }
                });
                let _ = ValidateRect(hwnd, None);
                LRESULT(0)
            }
            WM_SIZE | WM_DISPLAYCHANGE => {
                // 렌더 타깃 크기는 다음 WM_PAINT에서 맞춘다.
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_APP_REFRESH => {
                let info = with_app(|st| {
                    let tip = st.shared.snapshots.read().ok().map(|s| s.local.tray_tooltip());
                    (tip, st.shared.is_visible())
                });
                if let Some((tip, visible)) = info {
                    if let Some(tip) = tip {
                        update_tray_tip(hwnd, &tip);
                    }
                    if visible {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_TOGGLE_ID {
                    toggle_visibility(hwnd);
                }
                LRESULT(0)
            }
            WM_WTSSESSION_CHANGE => {
                let code = wparam.0 as u32;
                with_app(|st| {
                    if code == WTS_SESSION_LOCK {
                        st.shared.session_locked.store(true, Ordering::Relaxed);
                    } else if code == WTS_SESSION_UNLOCK {
                        st.shared.session_locked.store(false, Ordering::Relaxed);
                        let _ = st.shared.cmd_tx.send(WorkerCommand::ForceRefresh);
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = mouse_pos(lparam);
                let hover_changed = with_app(|st| {
                    let prev = st.renderer.hit_test(st.flags.hover_x, st.flags.hover_y);
                    st.flags.hover_x = x;
                    st.flags.hover_y = y;
                    prev != st.renderer.hit_test(x, y)
                });
                if hover_changed == Some(true) {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK | WM_LBUTTONDOWN => {
                let (x, y) = mouse_pos(lparam);
                let action = with_app(|st| {
                    st.renderer.hit_test(x, y).unwrap_or(if st.flags.model_menu_open {
                        HitAction::ToggleModelMenu
                    } else {
                        HitAction::DragHeader
                    })
                });
                match action {
                    Some(HitAction::DragHeader) if msg == WM_LBUTTONDBLCLK => {
                        if y <= 38.0 {
                            apply_action(hwnd, HitAction::ToggleCompact);
                        }
                    }
                    Some(action) => apply_action(hwnd, action),
                    None => {}
                }
                LRESULT(0)
            }
            WM_NCLBUTTONDBLCLK => LRESULT(0),
            WM_RBUTTONUP => {
                show_tray_menu(hwnd);
                LRESULT(0)
            }
            WM_APP_TRAY => {
                match (lparam.0 & 0xFFFF) as u32 {
                    WM_LBUTTONDOWN => toggle_visibility(hwnd),
                    WM_RBUTTONUP => show_tray_menu(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                match wparam.0 & 0xFFFF {
                    CMD_TOGGLE_VIS => toggle_visibility(hwnd),
                    CMD_TOGGLE_COMPACT => apply_action(hwnd, HitAction::ToggleCompact),
                    CMD_TOGGLE_PIN => apply_action(hwnd, HitAction::TogglePin),
                    CMD_TOGGLE_LOCK => apply_action(hwnd, HitAction::ToggleLock),
                    CMD_UNLOAD_LLM => apply_action(hwnd, HitAction::UnloadModel),
                    CMD_TOGGLE_OLLAMA => apply_action(hwnd, HitAction::ToggleOllama),
                    CMD_OPEN_CONFIG => {
                        let _ = Command::new("notepad.exe").arg(AppConfig::default_path()).spawn();
                    }
                    CMD_QUIT => {
                        let _ = DestroyWindow(hwnd);
                    }
                    n if n >= CMD_MODEL_BASE => {
                        let model = with_app(|st| st.tray_models.get(n - CMD_MODEL_BASE).cloned()).flatten();
                        if let Some(model) = model {
                            apply_action(hwnd, HitAction::PickModel(model));
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                // 창 핸들이 살아 있을 때 정리해야 유령 트레이 아이콘이 남지 않는다.
                let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
                let _ = WTSUnRegisterSessionNotification(hwnd);
                remove_tray_icon(hwnd);
                // Direct2D 객체를 스레드 로컬 소멸자(프로세스 종료 단계)에 맡기면 비정상 종료한다.
                drop(APP.with(|cell| cell.borrow_mut().take()));
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn client_size(hwnd: HWND) -> (u32, u32) {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32)
    }

    fn mouse_pos(lparam: LPARAM) -> (f32, f32) {
        let x = (lparam.0 & 0xFFFF) as i16 as f32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
        (x, y)
    }
}
