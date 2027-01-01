//! 백그라운드 스레드. 측정, LLM 조회, 모델 교체를 따로 돌려서 로드가 길어져도 수치가 멈추지 않는다.

use crate::platform;
use crate::state::{device_id, ActiveNode, AppShared, Wake};
use nody_pulse_core::config::{ConfigFile, Reload};
use nody_pulse_core::device::Device;
use nody_pulse_core::llm::{Endpoints, LlmMonitor};
use nody_pulse_core::model::{AdaptiveBackoff, InstalledModel, LlmState, NodeSnapshot};
use nody_pulse_core::monitor::{Alert, AlertTracker};
use nody_pulse_telemetry::{self_ram_kb, Sampler};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::atomic::Ordering;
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
            Reload::Broken => shared.notice(ActiveNode::Local, shared.lang().text().config_err_keep),
        }

        let hw = sampler.sample();
        let cfg = shared.config();
        let lang = shared.lang();
        if cfg.alerts {
            for a in alerts.check(&hw, cfg.gpu_temp_alert_c, cfg.vram_alert_pct) {
                let msg = match a {
                    Alert::GpuHot { temp_c } => lang.gpu_hot(temp_c),
                    Alert::VramFull { pct } => lang.vram_full(pct),
                };
                shared.balloon(lang.text().this_pc, msg);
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
    let mut force = true;
    loop {
        if !shared.is_locked() {
            let cfg = shared.config();
            let vram_total = shared.read().local.snap.hw.vram_total_mb.unwrap_or(0);
            let llm = monitor.poll(&Endpoints::from(&*cfg), vram_total, force);
            shared.update_local_llm(llm);
        }
        let ms = shared.config().llm_poll_visible_ms;
        let ms = if shared.is_visible() { ms } else { ms * 3 };
        match wait(&rx, ms) {
            Some(f) => force = f,
            None => return,
        }
    }
}

/// 등록한 장비가 처음 생겼을 때 한 번만 조회 스레드를 띄운다.
pub fn start_remotes(shared: &Arc<AppShared>) {
    if shared.read().remotes.is_empty() {
        return;
    }
    if let Some(rx) = shared.open_remote_channel() {
        let shared = Arc::clone(shared);
        std::thread::spawn(move || remote_loop(shared, rx));
    }
}

/// 등록한 장비들을 동시에 조회한다. 꺼진 장비가 있어도 다른 장비나 이 PC의 조회는 늦어지지 않는다.
fn remote_loop(shared: Arc<AppShared>, rx: Receiver<Wake>) {
    let mut pollers: HashMap<u64, RemotePoller> = HashMap::new();
    let mut force = true;
    loop {
        let devices: Vec<Device> = shared.read().remotes.iter().map(|(d, _)| d.clone()).collect();
        if !shared.is_locked() && !devices.is_empty() {
            pollers.retain(|id, _| devices.iter().any(|d| device_id(d) == *id));
            for d in &devices {
                pollers.entry(device_id(d)).or_insert_with(RemotePoller::new);
            }
            let mut jobs: Vec<_> =
                pollers.iter_mut().filter_map(|(id, p)| Some((p, devices.iter().find(|d| device_id(d) == *id)?))).collect();
            if let [(poller, d)] = &mut jobs[..] {
                // 한 대뿐이면 이 스레드에서 바로 묻는다.
                poller.poll(&shared, d, force);
            } else {
                std::thread::scope(|scope| {
                    for (poller, d) in jobs {
                        let shared = &*shared;
                        scope.spawn(move || poller.poll(shared, d, force));
                    }
                });
            }
        }
        // 등록한 장비가 없으면 설정이 바뀔 때까지 깨어나지 않는다.
        let ms = match (devices.is_empty(), shared.is_visible()) {
            (true, _) => 24 * 60 * 60 * 1000,
            (_, true) => shared.config().llm_poll_visible_ms,
            (_, false) => shared.config().llm_poll_visible_ms * 3,
        };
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
            .timeout_connect(Duration::from_millis(1500))
            .timeout_read(Duration::from_secs(4))
            .build();
        Self { agent, backoff: AdaptiveBackoff::new(1_500, 20_000), last: None, alerts: AlertTracker::default() }
    }

    fn poll(&mut self, shared: &AppShared, device: &Device, force: bool) {
        let due = self.last.map_or(true, |t| t.elapsed() >= Duration::from_millis(self.backoff.next_delay_ms()));
        if !due && !force {
            return;
        }
        self.last = Some(Instant::now());
        let started = Instant::now();
        let mut req = self.agent.get(&device.url("/metrics"));
        if !device.token.is_empty() {
            req = req.set("Authorization", &format!("Bearer {}", device.token));
        }
        let result = match req.call() {
            Ok(r) => r.into_json::<NodeSnapshot>().map_err(|_| shared.lang().text().bad_response.to_string()),
            Err(e) => Err(nody_pulse_core::llm::error_text(e)),
        };
        let (mut snap, error) = match result {
            Ok(mut snap) => {
                self.backoff.on_success();
                snap.latency_ms = Some(started.elapsed().as_millis() as u32);
                snap.online = true;
                (snap, None)
            }
            Err(reason) => {
                self.backoff.on_failure();
                (NodeSnapshot::remote_default(&device.name), Some(reason))
            }
        };
        snap.name = device.name.clone();
        let cfg = shared.config();
        let lang = shared.lang();
        if error.is_none() && cfg.alerts {
            for a in self.alerts.check(&snap.hw, cfg.gpu_temp_alert_c, cfg.vram_alert_pct) {
                let msg = match a {
                    Alert::GpuHot { temp_c } => lang.gpu_hot(temp_c),
                    Alert::VramFull { pct } => lang.vram_full(pct),
                };
                shared.balloon(&snap.name, msg);
            }
        }
        if let Some(node) = shared.write().node_mut(ActiveNode::Remote(device_id(device))) {
            if error.is_none() {
                node.history.push(shared.started.elapsed().as_millis() as u64, &snap.hw);
            }
            node.error = error;
            let llm = std::mem::take(&mut snap.llm);
            node.snap = snap;
            node.set_llm(llm);
        }
        shared.repaint();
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
            shared.notice(which, shared.lang().text().busy_notice);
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
            shared.balloon(shared.lang().text().model_job_failed, e);
        }
        shared.wake(Wake::Now);
    });
}

fn post_remote(shared: &AppShared, id: u64, path: &str, body: serde_json::Value) -> Result<(), String> {
    let device = shared.read().remotes.iter().map(|(d, _)| d).find(|d| device_id(d) == id).cloned();
    let device = device.ok_or_else(|| shared.lang().text().removed_device.to_string())?;
    shared.control.post(&device.url(path), &device.token, body)
}

pub fn load_model(shared: &Arc<AppShared>, which: ActiveNode, model: InstalledModel) {
    start_job(shared, which, model.name.clone(), move |shared| match which {
        ActiveNode::Remote(id) => {
            post_remote(shared, id, "/llm/load", serde_json::json!({"model": model.name, "provider": model.provider}))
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
    start_job(shared, which, shared.lang().text().unloading_model.to_string(), move |shared| match which {
        ActiveNode::Remote(id) => post_remote(shared, id, "/llm/unload", serde_json::json!({})),
        ActiveNode::Local => shared.control.unload(&Endpoints::from(&*shared.config()), &loaded),
    });
}

/// 다른 프로그램이 당장 쓰지 않는 메모리를 비우고 결과를 위젯에 보여 준다.
pub fn clean_memory(shared: &Arc<AppShared>) {
    if shared.cleaning.swap(true, Ordering::Relaxed) {
        return;
    }
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        let freed_mb = platform::trim_memory();
        let lang = shared.lang();
        // 이보다 적으면 측정 오차와 구분되지 않는다.
        shared.info(if freed_mb >= 100 { lang.memory_freed(freed_mb as f64 / 1024.0) } else { lang.text().clean_none.into() });
        shared.cleaning.store(false, Ordering::Relaxed);
        shared.wake(Wake::Now);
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
            shared.notice(ActiveNode::Local, shared.lang().text().ollama_missing);
            return;
        }
        std::thread::sleep(Duration::from_millis(1200));
        shared.wake(Wake::Now);
    });
}
