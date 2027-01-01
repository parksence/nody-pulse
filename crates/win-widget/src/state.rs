//! UI 스레드와 작업 스레드가 함께 보는 상태.

use crate::updater::Staged;
use crate::app::{WM_APP_BALLOON, WM_APP_CONFIG, WM_APP_REFRESH};
use nody_pulse_core::config::AppConfig;
use nody_pulse_core::llm::LlmControl;
use nody_pulse_core::model::{LlmSnapshot, LlmState, NodeSnapshot};
use nody_pulse_core::monitor::History;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveNode {
    Local,
    Remote,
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
    notice: Option<(String, Instant)>,
}

impl Node {
    fn new(snap: NodeSnapshot) -> Self {
        Self { snap, history: History::default(), busy: None, notice: None }
    }

    pub fn set_llm(&mut self, llm: LlmSnapshot) {
        self.snap.llm = llm;
        if let Some(model) = &self.busy {
            self.snap.llm.state = LlmState::Loading;
            self.snap.llm.active_model = Some(model.clone());
        }
    }

    pub fn clear_notice(&mut self) {
        self.notice = None;
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().filter(|(_, until)| Instant::now() < *until).map(|(t, _)| t.as_str())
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
    pub remote: Option<Node>,
    pub update: Update,
}

impl Snapshots {
    pub fn node(&self, which: ActiveNode) -> &Node {
        match which {
            ActiveNode::Local => &self.local,
            ActiveNode::Remote => self.remote.as_ref().unwrap_or(&self.local),
        }
    }

    pub fn node_mut(&mut self, which: ActiveNode) -> Option<&mut Node> {
        match which {
            ActiveNode::Local => Some(&mut self.local),
            ActiveNode::Remote => self.remote.as_mut(),
        }
    }
}

pub struct AppShared {
    pub config_path: PathBuf,
    config: RwLock<Arc<AppConfig>>,
    snapshots: RwLock<Snapshots>,
    balloons: Mutex<Vec<(String, String)>>,
    staged: Mutex<Option<Staged>>,
    /// 끝난 뒤 새 버전으로 다시 실행할지
    pub relaunch: AtomicBool,
    pub control: LlmControl,
    pub visible: AtomicBool,
    pub session_locked: AtomicBool,
    pub hwnd: AtomicIsize,
    pub started: Instant,
    wake_hw: Sender<Wake>,
    wake_llm: Sender<Wake>,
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
        Arc::new(Self {
            snapshots: RwLock::new(Snapshots {
                local: Node::new(NodeSnapshot::local_default()),
                remote: remote_node(&config),
                update: Update::None,
            }),
            config: RwLock::new(Arc::new(config)),
            config_path,
            balloons: Mutex::default(),
            staged: Mutex::default(),
            relaunch: AtomicBool::new(false),
            control: LlmControl::new(),
            visible: AtomicBool::new(true),
            session_locked: AtomicBool::new(false),
            hwnd: AtomicIsize::new(0),
            started: Instant::now(),
            wake_hw,
            wake_llm,
            ask_update,
        })
    }

    pub fn config(&self) -> Arc<AppConfig> {
        Arc::clone(&self.config.read().unwrap_or_else(|e| e.into_inner()))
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
        if (&prev.remote_agent_url, &prev.remote_node_name) != (&next.remote_agent_url, &next.remote_node_name) {
            let mut s = self.write();
            s.remote = remote_node(&next);
            if s.remote.is_none() {
                let d = NodeSnapshot::local_default();
                s.local.snap.bridge_status = d.bridge_status;
                s.local.snap.bridge_left = d.bridge_left;
            }
        }
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(next);
        self.post(WM_APP_CONFIG);
        self.wake(Wake::Now);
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
    }

    pub fn repaint(&self) {
        self.post(WM_APP_REFRESH);
    }

    /// 위젯 안에 잠시 보이는 오류 문구.
    pub fn notice(&self, which: ActiveNode, text: impl Into<String>) {
        if let Some(n) = self.write().node_mut(which) {
            n.notice = Some((text.into(), Instant::now() + Duration::from_secs(12)));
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

fn remote_node(cfg: &AppConfig) -> Option<Node> {
    cfg.has_remote().then(|| Node::new(NodeSnapshot::remote_default(&cfg.remote_node_name)))
}
