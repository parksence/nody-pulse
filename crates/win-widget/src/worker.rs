//! 백그라운드 스레드. 측정, LLM 조회, 모델 교체를 따로 돌려서 로드가 길어져도 수치가 멈추지 않는다.

use crate::platform;
use crate::state::{ActiveNode, AppShared, Wake};
use nody_pulse_core::config::{ConfigFile, Reload};
use nody_pulse_core::llm::{Endpoints, LlmMonitor};
use nody_pulse_core::model::{AdaptiveBackoff, InstalledModel, LlmState, NodeSnapshot};
use nody_pulse_core::monitor::AlertTracker;
use nody_pulse_core::update;
use nody_pulse_telemetry::{self_ram_kb, Sampler};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 신호가 오면 true, 시간이 지나면 false, 끝내야 하면 None.
fn wait(rx: &Receiver<Wake>, ms: u64) -> Option<bool> {
    let first = match rx.recv_timeout(Duration::from_millis(ms)) {
        Ok(w) => w,
        Err(RecvTimeoutError::Timeout) => return Some(false),
        Err(RecvTimeoutError::Disconnected) => return None,
    };
    // 그사이 쌓인 신호는 한 번으로 합친다.
    (!std::iter::once(first).chain(rx.try_iter()).any(|w| w == Wake::Quit)).then_some(true)
}

pub fn hardware_loop(shared: Arc<AppShared>, rx: Receiver<Wake>, mut file: ConfigFile) {
    let mut sampler = Sampler::new();
    let mut alerts = AlertTracker::default();
    loop {
        let cfg = shared.config();
        let ms = if shared.is_visible() { cfg.hw_poll_visible_ms } else { cfg.hw_poll_tray_ms };
        if wait(&rx, ms).is_none() {
            return;
        }
        if shared.is_locked() {
            continue;
        }
        match file.poll() {
            Reload::Unchanged => {}
            Reload::Changed(next) => shared.apply_config(*next),
            Reload::Broken => shared.notice(ActiveNode::Local, "설정 파일에 오류가 있어 이전 설정을 유지합니다"),
        }

        let hw = sampler.sample();
        let cfg = shared.config();
        if cfg.alerts {
            for a in alerts.check(&hw, cfg.gpu_temp_alert_c, cfg.vram_alert_pct) {
                shared.balloon("이 PC", a.message());
            }
        }
        {
            let mut s = shared.write();
            let at = shared.started.elapsed().as_millis() as u64;
            s.local.history.push(at, &hw);
            s.local.snap.hw = hw;
            s.local.snap.self_ram_kb = self_ram_kb();
        }
        shared.repaint();
    }
}

pub fn llm_loop(shared: Arc<AppShared>, rx: Receiver<Wake>) {
    let mut monitor = LlmMonitor::new();
    let mut remote = RemotePoller::new();
    let mut force = true;
    loop {
        if !shared.is_locked() {
            let cfg = shared.config();
            let vram_total = shared.read().local.snap.hw.vram_total_mb.unwrap_or(0);
            let llm = monitor.poll(&Endpoints::from(&*cfg), vram_total, force);
            shared.write().local.set_llm(llm);
            if cfg.has_remote() {
                remote.poll(&shared, force);
            }
            shared.repaint();
        }
        let ms = shared.config().llm_poll_visible_ms;
        let ms = if shared.is_visible() { ms } else { ms * 3 };
        match wait(&rx, ms) {
            Some(f) => force = f,
            None => return,
        }
    }
}

struct RemotePoller {
    agent: ureq::Agent,
    backoff: AdaptiveBackoff,
    last: Option<Instant>,
    alerts: AlertTracker,
}

impl RemotePoller {
    fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(500))
            .timeout_read(Duration::from_secs(4))
            .build();
        Self { agent, backoff: AdaptiveBackoff::new(1_500, 20_000), last: None, alerts: AlertTracker::default() }
    }

    fn poll(&mut self, shared: &AppShared, force: bool) {
        let due = self.last.map_or(true, |t| t.elapsed() >= Duration::from_millis(self.backoff.next_delay_ms()));
        if !due && !force {
            return;
        }
        self.last = Some(Instant::now());
        let cfg = shared.config();
        let started = Instant::now();
        let url = format!("{}/metrics", cfg.remote_agent_url.trim().trim_end_matches('/'));
        let mut req = self.agent.get(&url);
        if !cfg.remote_agent_token.is_empty() {
            req = req.set("Authorization", &format!("Bearer {}", cfg.remote_agent_token));
        }
        let result = match req.call() {
            Ok(r) => r.into_json::<NodeSnapshot>().map_err(|_| "응답을 해석할 수 없습니다".to_string()),
            Err(e) => Err(nody_pulse_core::llm::error_text(e)),
        };
        let (mut snap, status) = match result {
            Ok(mut snap) => {
                self.backoff.on_success();
                let ms = started.elapsed().as_millis() as u32;
                snap.latency_ms = Some(ms);
                snap.online = true;
                (snap, Ok(ms))
            }
            Err(reason) => {
                self.backoff.on_failure();
                (NodeSnapshot::remote_default(&cfg.remote_node_name), Err(reason))
            }
        };
        snap.name = cfg.remote_node_name.clone();
        if let Err(reason) = &status {
            snap.bridge_left = reason.clone();
        }
        if status.is_ok() && cfg.alerts {
            for a in self.alerts.check(&snap.hw, cfg.gpu_temp_alert_c, cfg.vram_alert_pct) {
                shared.balloon(&snap.name, a.message());
            }
        }

        let mut s = shared.write();
        s.local.snap.bridge_status = match &status {
            Ok(ms) => format!("{ms}ms"),
            Err(_) => "연결 안 됨".to_string(),
        };
        s.local.snap.bridge_left = match &status {
            Ok(_) => format!("{} 연결됨", snap.name),
            Err(reason) => format!("{}: {reason}", snap.name),
        };
        if let Some(node) = s.remote.as_mut() {
            if status.is_ok() {
                node.history.push(shared.started.elapsed().as_millis() as u64, &snap.hw);
            }
            let llm = std::mem::take(&mut snap.llm);
            node.snap = snap;
            node.set_llm(llm);
        }
    }
}

/// 한 장비에서 한 번에 하나의 모델 작업만 돌린다.
fn start_job(
    shared: &Arc<AppShared>,
    which: ActiveNode,
    label: String,
    job: impl FnOnce(&AppShared) -> Result<(), String> + Send + 'static,
) {
    {
        let mut s = shared.write();
        let Some(node) = s.node_mut(which) else { return };
        if node.busy.is_some() {
            drop(s);
            shared.notice(which, "다른 모델 작업이 끝난 뒤 다시 시도해 주세요");
            return;
        }
        node.busy = Some(label.clone());
        node.clear_notice();
        node.snap.llm.state = LlmState::Loading;
        node.snap.llm.active_model = Some(label);
    }
    shared.repaint();
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        let result = job(&shared);
        if let Some(node) = shared.write().node_mut(which) {
            node.busy = None;
            if result.is_err() {
                // 기존 모델은 이미 내려갔을 수 있다. 정확한 상태는 바로 이어지는 조회가 채운다.
                node.snap.llm.state = LlmState::Idle;
                node.snap.llm.active_model = None;
            }
        }
        if let Err(e) = result {
            shared.notice(which, e.clone());
            shared.balloon("모델 작업 실패", e);
        }
        shared.wake(Wake::Now);
    });
}

fn post_remote(shared: &AppShared, path: &str, body: serde_json::Value) -> Result<(), String> {
    let cfg = shared.config();
    let url = format!("{}{path}", cfg.remote_agent_url.trim().trim_end_matches('/'));
    shared.control.post(&url, &cfg.remote_agent_token, body)
}

pub fn load_model(shared: &Arc<AppShared>, which: ActiveNode, model: InstalledModel) {
    start_job(shared, which, model.name.clone(), move |shared| match which {
        ActiveNode::Remote => {
            post_remote(shared, "/llm/load", serde_json::json!({"model": model.name, "provider": model.provider}))
        }
        ActiveNode::Local => {
            let cfg = shared.config();
            let replace = if cfg.auto_swap_unload { shared.read().local.snap.llm.loaded.clone() } else { Vec::new() };
            shared.control.load(&Endpoints::from(&*cfg), model.provider, &model.name, &replace, &cfg.keep_alive)
        }
    });
}

pub fn unload_models(shared: &Arc<AppShared>, which: ActiveNode) {
    let loaded = shared.read().node(which).snap.llm.loaded.clone();
    if loaded.is_empty() {
        return;
    }
    start_job(shared, which, "모델 내리는 중".to_string(), move |shared| match which {
        ActiveNode::Remote => post_remote(shared, "/llm/unload", serde_json::json!({})),
        ActiveNode::Local => shared.control.unload(&Endpoints::from(&*shared.config()), &loaded),
    });
}

pub fn toggle_ollama(shared: &Arc<AppShared>) {
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        if shared.read().local.snap.llm.ollama_online() {
            for name in ["ollama app.exe", "ollama.exe"] {
                let _ = Command::new("taskkill").args(["/IM", name, "/F"]).creation_flags(CREATE_NO_WINDOW).output();
            }
        } else if Command::new("ollama").arg("serve").creation_flags(CREATE_NO_WINDOW).spawn().is_err() {
            shared.notice(ActiveNode::Local, "ollama 명령을 찾지 못했습니다. 설치되어 있는지 확인해 주세요");
            return;
        }
        std::thread::sleep(Duration::from_millis(1200));
        shared.wake(Wake::Now);
    });
}

/// 하루에 한 번 새 버전을 확인한다. 내려받지는 않는다.
pub fn update_loop(shared: Arc<AppShared>) {
    std::thread::sleep(Duration::from_secs(20));
    loop {
        if shared.config().check_updates {
            if let Some(tag) = platform::latest_tag() {
                let known = shared.read().update.as_deref() == Some(tag.as_str());
                if update::is_newer(&tag, env!("CARGO_PKG_VERSION")) && !known {
                    shared.balloon("새 버전", format!("{tag} 버전이 나왔습니다. 트레이 메뉴에서 받을 수 있습니다."));
                    shared.write().update = Some(tag);
                }
            }
        }
        std::thread::sleep(Duration::from_secs(24 * 60 * 60));
    }
}
