use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LlmState {
    Loaded,
    Idle,
    Loading,
    #[default]
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provider {
    #[serde(alias = "OLLAMA")]
    Ollama,
    #[serde(rename = "LM Studio")]
    LmStudio,
    #[serde(rename = "llama.cpp")]
    LlamaCpp,
    #[serde(rename = "vLLM")]
    Vllm,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Self::Ollama, Self::LmStudio, Self::LlamaCpp, Self::Vllm];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
            Self::LlamaCpp => "llama.cpp",
            Self::Vllm => "vLLM",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledModel {
    pub name: String,
    pub size_bytes: u64,
    pub quant: String,
    pub provider: Provider,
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
pub struct LoadedModel {
    pub name: String,
    /// 언로드할 때 쓰는 식별자. Ollama는 모델 이름과 같고 LM Studio는 인스턴스 ID다.
    pub instance_id: String,
    pub provider: Provider,
    pub vram_mb: u64,
    pub ttl_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmSnapshot {
    pub provider: String,
    pub endpoint_label: String,
    pub state: LlmState,
    pub active_model: Option<String>,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub ttl_label: String,
    pub installed: Vec<InstalledModel>,
    pub loaded: Vec<LoadedModel>,
}

impl Default for LlmSnapshot {
    fn default() -> Self {
        Self {
            provider: String::new(),
            endpoint_label: String::new(),
            state: LlmState::Offline,
            active_model: None,
            vram_used_mb: 0,
            vram_total_mb: 0,
            ttl_label: "—".to_string(),
            installed: Vec::new(),
            loaded: Vec::new(),
        }
    }
}

impl LlmSnapshot {
    /// 응답한 서버 이름들. v0.2 에이전트가 붙이던 앞머리는 뺀다.
    pub fn servers(&self) -> &str {
        self.endpoint_label.strip_prefix("LOCAL LLM").map_or(&*self.endpoint_label, |s| s.trim_start_matches(" · "))
    }

    pub fn is_loaded(&self, m: &InstalledModel) -> bool {
        self.loaded.iter().any(|l| l.provider == m.provider && l.name == m.name)
    }

    pub fn ollama_online(&self) -> bool {
        self.endpoint_label.to_lowercase().contains("ollama")
    }

    /// llama.cpp와 vLLM은 서버를 끄기 전에는 모델을 내릴 수 없다.
    pub fn can_unload(&self) -> bool {
        self.loaded.iter().any(|l| matches!(l.provider, Provider::Ollama | Provider::LmStudio))
    }

    /// 여러 모델이 올라가 있으면 "이름 +1"처럼 나머지 개수를 붙인다.
    pub fn active_title(&self) -> Option<String> {
        let name = self.active_model.clone()?;
        match self.loaded.len() {
            0 | 1 => Some(name),
            n => Some(format!("{name} +{}", n - 1)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuInfo {
    pub name: String,
    pub pct: Option<u8>,
    pub temp_c: Option<u32>,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HwSnapshot {
    pub cpu_pct: u8,
    pub cpu_sub: String,
    pub ram_pct: u8,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    /// 아래 gpu_*·vram_* 값은 대표 GPU(전용 메모리가 가장 큰 것) 기준이다.
    pub gpu_pct: Option<u8>,
    pub gpu_temp_c: Option<u32>,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
    pub gpu_backend: String,
    pub gpus: Vec<GpuInfo>,
}

impl HwSnapshot {
    /// 전용 메모리가 큰 순서로 정렬하고 첫 번째를 대표 값으로 쓴다.
    pub fn set_gpus(&mut self, mut gpus: Vec<GpuInfo>) {
        gpus.sort_by_key(|g| std::cmp::Reverse(g.vram_total_mb.unwrap_or(0)));
        if let Some(g) = gpus.first() {
            self.gpu_pct = g.pct;
            self.gpu_temp_c = g.temp_c;
            self.vram_used_mb = g.vram_used_mb;
            self.vram_total_mb = g.vram_total_mb;
        }
        self.gpus = gpus;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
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

impl Default for NodeSnapshot {
    fn default() -> Self {
        Self::local_default()
    }
}

impl NodeSnapshot {
    pub fn local_default() -> Self {
        Self {
            name: "이 PC".to_string(),
            online: true,
            latency_ms: Some(0),
            hw: HwSnapshot::default(),
            llm: LlmSnapshot::default(),
            bridge_title: "원격 장비".to_string(),
            bridge_status: "사용 안 함".to_string(),
            bridge_left: "설정에서 에이전트 주소를 넣으면 연결됩니다".to_string(),
            bridge_right: String::new(),
            self_ram_kb: 0,
        }
    }

    pub fn remote_default(name: &str) -> Self {
        Self {
            name: name.to_string(),
            online: false,
            latency_ms: None,
            hw: HwSnapshot::default(),
            llm: LlmSnapshot::default(),
            bridge_title: "원격 에이전트".to_string(),
            bridge_status: "연결 안 됨".to_string(),
            bridge_left: "에이전트 응답을 기다리는 중".to_string(),
            bridge_right: String::new(),
            self_ram_kb: 0,
        }
    }

    pub fn tray_tooltip(&self) -> String {
        let llm_part = match self.llm.state {
            LlmState::Loaded => format!("LLM ON ({})", self.llm.active_title().unwrap_or_default()),
            LlmState::Loading => "LLM LOADING".to_string(),
            LlmState::Idle => "LLM IDLE".to_string(),
            LlmState::Offline => "LLM OFF".to_string(),
        };
        if let Some(gpu) = self.hw.gpu_pct {
            let temp = self.hw.gpu_temp_c.map(|t| format!(" {t}C")).unwrap_or_default();
            return format!("Nody Pulse | {llm_part} | GPU {gpu}%{temp} | CPU {}%", self.hw.cpu_pct);
        }
        format!("Nody Pulse | {llm_part} | CPU {}% | RAM {}%", self.hw.cpu_pct, self.hw.ram_pct)
    }
}

/// 지수 백오프 계산기: 포트가 닫혀 있을 때 불필요한 조회를 줄인다.
#[derive(Debug, Clone)]
pub struct AdaptiveBackoff {
    base_ms: u64,
    max_ms: u64,
    failures: u32,
}

impl AdaptiveBackoff {
    pub fn new(base_ms: u64, max_ms: u64) -> Self {
        let base_ms = base_ms.max(500);
        Self {
            base_ms,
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
        let mut seen = vec![b.next_delay_ms()];
        for _ in 0..3 {
            b.on_failure();
            seen.push(b.next_delay_ms());
        }
        b.on_success();
        seen.push(b.next_delay_ms());
        assert_eq!(seen, [3000, 6000, 12000, 20000, 3000]);
    }

    #[test]
    fn tray_tooltip_shows_extra_loaded_models() {
        let mut s = NodeSnapshot::local_default();
        s.hw.cpu_pct = 14;
        s.hw.set_gpus(vec![
            GpuInfo { name: "iGPU".into(), pct: Some(3), vram_total_mb: Some(128), ..Default::default() },
            GpuInfo { name: "dGPU".into(), pct: Some(22), temp_c: Some(48), vram_total_mb: Some(16384), ..Default::default() },
        ]);
        s.llm.state = LlmState::Loaded;
        s.llm.active_model = Some("a".into());
        let l = LoadedModel { name: "a".into(), instance_id: "a".into(), provider: Provider::Ollama, vram_mb: 1, ttl_label: String::new() };
        s.llm.loaded = vec![l.clone(), l];
        assert_eq!(s.tray_tooltip(), "Nody Pulse | LLM ON (a +1) | GPU 22% 48C | CPU 14%");
        assert_eq!(s.hw.gpus[0].name, "dGPU");
    }

    #[test]
    fn reads_snapshot_from_older_agent() {
        let s: NodeSnapshot = serde_json::from_str(r#"{"name":"Mac","online":true,"hw":{"cpu_pct":9}}"#).unwrap();
        assert_eq!((s.hw.cpu_pct, s.llm.loaded.len(), s.hw.gpus.len()), (9, 0, 0));
    }
}
