use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LlmState {
    Loaded,
    Idle,
    Loading,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledModel {
    pub name: String,
    pub size_bytes: u64,
    pub quant: String,
    pub provider: String,
}

impl InstalledModel {
    pub fn size_gb_str(&self) -> String {
        if self.size_bytes == 0 {
            return "-".to_string();
        }
        format!("{:.1} GB", self.size_bytes as f64 / 1_073_741_824.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmSnapshot {
    pub provider: String,
    pub endpoint_label: String,
    pub state: LlmState,
    pub active_model: Option<String>,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub ttl_label: String,
    pub installed: Vec<InstalledModel>,
}

impl Default for LlmSnapshot {
    fn default() -> Self {
        Self {
            provider: "OLLAMA".to_string(),
            endpoint_label: "LOCAL LLM · OLLAMA (:11434)".to_string(),
            state: LlmState::Offline,
            active_model: None,
            vram_used_mb: 0,
            vram_total_mb: 0,
            ttl_label: "—".to_string(),
            installed: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HwSnapshot {
    pub cpu_pct: u8,
    pub cpu_sub: String,
    pub ram_pct: u8,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub gpu_pct: Option<u8>,
    pub gpu_temp_c: Option<u32>,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
    pub gpu_backend: String,
}

impl Default for HwSnapshot {
    fn default() -> Self {
        Self {
            cpu_pct: 0,
            cpu_sub: "Win32 PDH".to_string(),
            ram_pct: 0,
            ram_used_mb: 0,
            ram_total_mb: 0,
            gpu_pct: None,
            gpu_temp_c: None,
            vram_used_mb: None,
            vram_total_mb: None,
            gpu_backend: "Direct".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeSnapshot {
    pub name: String,
    pub online: bool,
    pub latency_ms: Option<u32>,
    pub hw: HwSnapshot,
    pub llm: LlmSnapshot,
    pub bridge_title: String,
    pub bridge_status: String,
    pub bridge_left: String,
    pub bridge_right: String,
    pub self_ram_kb: u64,
}

impl NodeSnapshot {
    pub fn local_default() -> Self {
        Self {
            name: "Windows PC".to_string(),
            online: true,
            latency_ms: Some(0),
            hw: HwSnapshot::default(),
            llm: LlmSnapshot::default(),
            bridge_title: "AI AGENT · BRIDGE".to_string(),
            bridge_status: "Local Only".to_string(),
            bridge_left: "nody-pulse.toml에서 원격 노드 설정".to_string(),
            bridge_right: "Direct2D".to_string(),
            self_ram_kb: 0,
        }
    }

    pub fn remote_default(name: &str) -> Self {
        Self {
            name: name.to_string(),
            online: false,
            latency_ms: None,
            hw: HwSnapshot {
                cpu_sub: "Remote".to_string(),
                gpu_backend: "Agent".to_string(),
                ..HwSnapshot::default()
            },
            llm: LlmSnapshot {
                endpoint_label: format!("{} · OLLAMA", name.to_uppercase()),
                ..LlmSnapshot::default()
            },
            bridge_title: "REMOTE AGENT · TAILSCALE".to_string(),
            bridge_status: "Offline".to_string(),
            bridge_left: "원격 에이전트 응답 대기 중".to_string(),
            bridge_right: "HTTP Keep-Alive".to_string(),
            self_ram_kb: 0,
        }
    }

    pub fn tray_tooltip(&self) -> String {
        let llm_part = match self.llm.state {
            LlmState::Loaded => format!(
                "LLM ON ({})",
                self.llm.active_model.as_deref().unwrap_or("model")
            ),
            LlmState::Loading => "LLM LOADING".to_string(),
            LlmState::Idle => "LLM IDLE".to_string(),
            LlmState::Offline => "LLM OFF".to_string(),
        };
        if let Some(gpu) = self.hw.gpu_pct {
            if let Some(t) = self.hw.gpu_temp_c {
                return format!("Nody Pulse | {llm_part} | GPU {gpu}% {t}C | CPU {}%", self.hw.cpu_pct);
            }
            return format!("Nody Pulse | {llm_part} | GPU {gpu}% | CPU {}%", self.hw.cpu_pct);
        }
        format!("Nody Pulse | {llm_part} | CPU {}% | RAM {}%", self.hw.cpu_pct, self.hw.ram_pct)
    }
}

/// 지수 백오프 계산기: 포트가 닫혀 있을 때 불필요한 네트워크/CPU 낭비를 차단한다.
#[derive(Debug, Clone)]
pub struct AdaptiveBackoff {
    base_ms: u64,
    max_ms: u64,
    failures: u32,
}

impl AdaptiveBackoff {
    pub fn new(base_ms: u64, max_ms: u64) -> Self {
        Self {
            base_ms: base_ms.max(500),
            max_ms: max_ms.max(base_ms),
            failures: 0,
        }
    }

    pub fn on_success(&mut self) {
        self.failures = 0;
    }

    pub fn on_failure(&mut self) {
        self.failures = self.failures.saturating_add(1).min(8);
    }

    pub fn next_delay_ms(&self) -> u64 {
        if self.failures == 0 {
            return self.base_ms;
        }
        let mult = 1u64 << self.failures.min(4);
        self.base_ms.saturating_mul(mult).min(self.max_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_scales_and_resets() {
        let mut b = AdaptiveBackoff::new(3000, 20000);
        assert_eq!(b.next_delay_ms(), 3000);
        b.on_failure();
        assert_eq!(b.next_delay_ms(), 6000);
        b.on_failure();
        assert_eq!(b.next_delay_ms(), 12000);
        b.on_failure();
        assert_eq!(b.next_delay_ms(), 20000);
        b.on_success();
        assert_eq!(b.next_delay_ms(), 3000);
    }

    #[test]
    fn tray_tooltip_formats_cleanly() {
        let mut s = NodeSnapshot::local_default();
        s.hw.cpu_pct = 14;
        s.hw.gpu_pct = Some(22);
        s.hw.gpu_temp_c = Some(48);
        s.llm.state = LlmState::Loaded;
        s.llm.active_model = Some("qwen2.5-coder:14b".to_string());
        assert_eq!(
            s.tray_tooltip(),
            "Nody Pulse | LLM ON (qwen2.5-coder:14b) | GPU 22% 48C | CPU 14%"
        );
    }
}
