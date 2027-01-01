//! UI 스레드와 작업 스레드가 함께 보는 상태.

use crate::updater::Staged;
use crate::app::{WM_APP_BALLOON, WM_APP_CONFIG, WM_APP_LLM, WM_APP_REFRESH};
use nody_pulse_agent::share;
use nody_pulse_agent::{Options, Server};
use nody_pulse_core::config::AppConfig;
use nody_pulse_core::device::Device;
use nody_pulse_core::i18n::Lang;
use nody_pulse_core::llm::{Endpoints, LlmControl};
use nody_pulse_core::model::{LlmSnapshot, LlmState, NodeSnapshot};
use nody_pulse_core::monitor::History;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveNode {
    Local,
    /// 연결 주소로 만든 식별자. 목록 순서가 바뀌어도 같은 장비를 가리킨다.
    Remote(u64),
}

/// 작업 스레드를 기다림에서 깨우는 신호.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    Now,
    Quit,
}

pub struct Node {
    pub snap: NodeSnapshot,
    pub history: History,
    /// 지금 올리거나 내리는 모델. 끝날 때까지 조회 결과보다 우선해 보여 준다.
    pub busy: Option<String>,
    /// 연결하지 못한 이유
    pub error: Option<String>,
    /// 문구, 사라질 시각, 좋은 소식인지
    notice: Option<(String, Instant, bool)>,
}

impl Node {
    fn new(snap: NodeSnapshot) -> Self {
        Self { snap, history: History::default(), busy: None, error: None, notice: None }
    }

    /// 조회한 값을 화면에 보일 값으로 바꾼다. 작업 중인 모델이 있으면 그쪽이 우선이다.
    fn shown_llm(&self, mut llm: LlmSnapshot) -> LlmSnapshot {
        if let Some(model) = &self.busy {
            llm.state = LlmState::Loading;
            llm.active_model = Some(model.clone());
        }
        llm
    }

    pub fn set_llm(&mut self, llm: LlmSnapshot) {
        self.snap.llm = self.shown_llm(llm);
    }

    pub fn clear_notice(&mut self) {
        self.notice = None;
    }

    /// 보여 줄 문구와 좋은 소식인지
    pub fn notice(&self) -> Option<(&str, bool)> {
        self.notice.as_ref().filter(|(_, until, _)| Instant::now() < *until).map(|(t, _, ok)| (t.as_str(), *ok))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    None,
    /// 받아서 검증까지 끝났다. 다시 시작하면 적용된다.
    Ready(String),
    /// 폴더에 쓸 수 없어 사용자가 직접 받아야 한다.
    Manual(String),
}

pub struct Snapshots {
    pub local: Node,
    pub remotes: Vec<(Device, Node)>,
    pub update: Update,
}

impl Snapshots {
    pub fn node(&self, which: ActiveNode) -> &Node {
        match which {
            ActiveNode::Local => &self.local,
            ActiveNode::Remote(id) => self.remotes.iter().find(|(d, _)| device_id(d) == id).map_or(&self.local, |(_, n)| n),
        }
    }

    pub fn node_mut(&mut self, which: ActiveNode) -> Option<&mut Node> {
        match which {
            ActiveNode::Local => Some(&mut self.local),
            ActiveNode::Remote(id) => self.remotes.iter_mut().find(|(d, _)| device_id(d) == id).map(|(_, n)| n),
        }
    }
}

pub struct AppShared {
    pub config_path: PathBuf,
    config: RwLock<Arc<AppConfig>>,
    snapshots: RwLock<Snapshots>,
    balloons: Mutex<Vec<(String, String)>>,
    staged: Mutex<Option<Staged>>,
    server: Mutex<Option<(Options, Server)>>,
    /// 끝난 뒤 새 버전으로 다시 실행할지
    pub relaunch: AtomicBool,
    /// 메모리를 비우는 중인지
    pub cleaning: AtomicBool,
    pub control: LlmControl,
    pub visible: AtomicBool,
    pub session_locked: AtomicBool,
    pub hwnd: AtomicIsize,
    /// 마지막으로 화면에 알린 트레이 상태
    tray: Mutex<(LlmState, String)>,
    pub started: Instant,
    wake_hw: Sender<Wake>,
    wake_llm: Sender<Wake>,
    /// 등록한 장비가 생겨 조회 스레드를 띄운 뒤에만 있다.
    wake_remote: Mutex<Option<Sender<Wake>>>,
    ask_update: Sender<()>,
}

impl AppShared {
    pub fn new(
        config: AppConfig,
        config_path: PathBuf,
        wake_hw: Sender<Wake>,
        wake_llm: Sender<Wake>,
        ask_update: Sender<()>,
    ) -> Arc<Self> {
        let lang = Lang::resolve(&config.language, &crate::platform::system_locale());
        let mut local = NodeSnapshot::local_default();
        local.name = lang.text().this_pc.to_string();
        Arc::new(Self {
            snapshots: RwLock::new(Snapshots {
                local: Node::new(local),
                remotes: remote_nodes(&config, Vec::new()),
                update: Update::None,
            }),
            config: RwLock::new(Arc::new(config)),
            config_path,
            balloons: Mutex::default(),
            staged: Mutex::default(),
            server: Mutex::default(),
            relaunch: AtomicBool::new(false),
            cleaning: AtomicBool::new(false),
            control: LlmControl::new(),
            visible: AtomicBool::new(true),
            session_locked: AtomicBool::new(false),
            hwnd: AtomicIsize::new(0),
            tray: Mutex::default(),
            started: Instant::now(),
            wake_hw,
            wake_llm,
            wake_remote: Mutex::default(),
            ask_update,
        })
    }

    pub fn config(&self) -> Arc<AppConfig> {
        Arc::clone(&self.config.read().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn lang(&self) -> Lang {
        Lang::resolve(&self.config().language, &crate::platform::system_locale())
    }

    pub fn read(&self) -> RwLockReadGuard<'_, Snapshots> {
        self.snapshots.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn write(&self) -> RwLockWriteGuard<'_, Snapshots> {
        self.snapshots.write().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }

    pub fn is_locked(&self) -> bool {
        self.session_locked.load(Ordering::Relaxed)
    }

    pub fn apply_config(&self, next: AppConfig) {
        let prev = self.config();
        if *prev == next {
            return;
        }
        if prev.devices != next.devices {
            let mut s = self.write();
            let old = std::mem::take(&mut s.remotes);
            s.remotes = remote_nodes(&next, old);
        }
        if prev.language != next.language {
            let lang = Lang::resolve(&next.language, &crate::platform::system_locale());
            self.write().local.snap.name = lang.text().this_pc.to_string();
        }
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(next);
        self.sync_server();
        self.post(WM_APP_CONFIG);
        self.wake(Wake::Now);
    }

    /// 설정에 맞춰 공유 서버를 켜거나 끄고, 값이 바뀌었으면 다시 띄운다.
    pub fn sync_server(&self) {
        let t = self.lang().text();
        let mut cfg = (*self.config()).clone();
        if cfg.share && cfg.share_token.len() < nody_pulse_agent::MIN_TOKEN {
            match share::random_token() {
                Ok(tok) => cfg.share_token = tok,
                Err(e) => return self.balloon(t.share_failed_title, e),
            }
            let _ = cfg.save(&self.config_path);
            *self.config.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(cfg.clone());
        }
        let want = cfg.share.then(|| Options {
            name: share::computer_name(),
            token: cfg.share_token.clone(),
            bind: SocketAddr::from(([0, 0, 0, 0], cfg.share_port)),
            endpoints: Endpoints::from(&cfg),
        });
        let mut server = self.server.lock().unwrap_or_else(|e| e.into_inner());
        if server.as_ref().map(|(o, _)| o) == want.as_ref() {
            return;
        }
        *server = None; // 같은 포트를 다시 열 수 있게 먼저 닫는다.
        if let Some(opts) = want {
            match Server::start(opts.clone()) {
                Ok(s) => *server = Some((opts, s)),
                Err(e) => self.balloon(t.share_failed_title, e),
            }
        }
    }

    pub fn is_sharing_active(&self) -> bool {
        self.server.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// 다른 장비에 등록할 코드. 공유가 켜져 있을 때만 있다.
    pub fn connection_code(&self) -> Option<(String, share::Reach)> {
        let server = self.server.lock().unwrap_or_else(|e| e.into_inner());
        let (opts, s) = server.as_ref()?;
        share::connection_code(&opts.name, &opts.token, s.port())
    }

    pub fn stage(&self, next: Option<Staged>) {
        *self.staged.lock().unwrap_or_else(|e| e.into_inner()) = next;
    }

    pub fn staged(&self) -> Option<Staged> {
        self.staged.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_update(&self, next: Update) {
        self.write().update = next;
        self.post(WM_APP_CONFIG); // 안내 줄이 생기면 창 크기도 바뀐다.
    }

    pub fn check_update(&self) {
        let _ = self.ask_update.send(());
    }

    pub fn wake(&self, signal: Wake) {
        let _ = self.wake_hw.send(signal);
        let _ = self.wake_llm.send(signal);
        if let Some(tx) = &*self.wake_remote.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = tx.send(signal);
        }
    }

    /// 처음 부를 때만 원격 조회 스레드가 쓸 신호 통로를 만든다.
    pub fn open_remote_channel(&self) -> Option<Receiver<Wake>> {
        let mut slot = self.wake_remote.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return None;
        }
        let (tx, rx) = channel();
        *slot = Some(tx);
        Some(rx)
    }

    /// 이 PC의 LLM 상태를 바꾼다. 달라진 것이 없으면 잠그지도, 다시 그리지도 않는다.
    pub fn update_local_llm(&self, llm: LlmSnapshot) {
        let llm = {
            let s = self.read();
            let next = s.local.shown_llm(llm);
            if next == s.local.snap.llm {
                return;
            }
            next
        };
        self.write().local.set_llm(llm);
        self.repaint();
        self.post(WM_APP_LLM);
    }

    /// 화면을 새로 그리게 한다. 숨겨 둔 동안에는 트레이에 보이는 값이 달라졌을 때만 알린다.
    pub fn repaint(&self) {
        if !self.is_visible() {
            let next = {
                let s = self.read();
                (s.local.snap.llm.state, s.local.snap.tray_tooltip())
            };
            let mut last = self.tray.lock().unwrap_or_else(|e| e.into_inner());
            if *last == next {
                return;
            }
            *last = next;
        }
        self.post(WM_APP_REFRESH);
    }

    /// 위젯 안에 잠시 보이는 오류 문구.
    pub fn notice(&self, which: ActiveNode, text: impl Into<String>) {
        self.show_notice(which, text.into(), 12, false);
    }

    /// 잘 끝난 일을 잠깐 알린다.
    pub fn info(&self, text: impl Into<String>) {
        self.show_notice(ActiveNode::Local, text.into(), 6, true);
    }

    fn show_notice(&self, which: ActiveNode, text: String, secs: u64, ok: bool) {
        if let Some(n) = self.write().node_mut(which) {
            n.notice = Some((text, Instant::now() + Duration::from_secs(secs), ok));
        }
        self.repaint();
    }

    pub fn balloon(&self, title: impl Into<String>, text: impl Into<String>) {
        if let Ok(mut q) = self.balloons.lock() {
            q.push((title.into(), text.into()));
        }
        self.post(WM_APP_BALLOON);
    }

    pub fn take_balloons(&self) -> Vec<(String, String)> {
        self.balloons.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }

    fn post(&self, msg: u32) {
        let hwnd = self.hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut _), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn device_id(d: &Device) -> u64 {
    let mut h = DefaultHasher::new();
    d.addr.hash(&mut h);
    h.finish()
}

/// 이미 보고 있던 장비는 그래프 기록을 이어 쓴다.
fn remote_nodes(cfg: &AppConfig, mut old: Vec<(Device, Node)>) -> Vec<(Device, Node)> {
    let keep = |d: Device| match old.iter().position(|(o, _)| o.addr == d.addr) {
        Some(i) => {
            let mut node = old.swap_remove(i).1;
            node.snap.name = d.name.clone();
            (d, node)
        }
        None => {
            let node = Node::new(NodeSnapshot::remote_default(&d.name));
            (d, node)
        }
    };
    cfg.device_list().into_iter().map(keep).collect()
}
