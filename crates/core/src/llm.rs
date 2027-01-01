use crate::model::{InstalledModel, LlmSnapshot, LlmState};
use serde::Deserialize;
use std::time::Duration;

/// 단일 Keep-Alive HTTP 에이전트로 로컬 LLM(Ollama / LM Studio)을 초저지연 조회·제어한다.
pub struct LlmClient {
    agent: ureq::Agent,
    slow_agent: ureq::Agent,
}

impl Default for LlmClient {
    fn default() -> Self {
        Self::new()
    }
}

impl LlmClient {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(180))
            .timeout_read(Duration::from_millis(600))
            .timeout_write(Duration::from_millis(400))
            .build();
        let slow_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(500))
            .timeout_read(Duration::from_secs(90))
            .timeout_write(Duration::from_secs(5))
            .build();
        Self { agent, slow_agent }
    }

    pub fn poll_local(&self, ollama_url: &str, lm_studio_url: &str, vram_total_mb: u64) -> LlmSnapshot {
        if let Some(snap) = self.poll_ollama(ollama_url, vram_total_mb) {
            return snap;
        }
        if !lm_studio_url.trim().is_empty() {
            if let Some(snap) = self.poll_lm_studio(lm_studio_url, vram_total_mb) {
                return snap;
            }
        }
        LlmSnapshot {
            vram_total_mb,
            ..LlmSnapshot::default()
        }
    }

    pub fn poll_ollama(&self, base_url: &str, vram_total_mb: u64) -> Option<LlmSnapshot> {
        let base = base_url.trim_end_matches('/');
        let ps_resp = self.agent.get(&format!("{base}/api/ps")).call().ok()?;
        let ps: OllamaPsResponse = ps_resp.into_json().ok()?;

        let mut installed = Vec::new();
        if let Ok(tags_resp) = self.agent.get(&format!("{base}/api/tags")).call() {
            if let Ok(tags) = tags_resp.into_json::<OllamaTagsResponse>() {
                installed = parse_ollama_tags(tags);
            }
        }

        let (state, active_model, vram_used_mb, ttl_label) = if let Some(first) = ps.models.first() {
            let vram = first.size_vram.unwrap_or(first.size.unwrap_or(0)) / 1_048_576;
            let ttl = first
                .expires_at
                .as_deref()
                .map(format_expiry_hint)
                .unwrap_or_else(|| "Active".to_string());
            (LlmState::Loaded, Some(first.name.clone()), vram, ttl)
        } else {
            (
                LlmState::Idle,
                None,
                0,
                if installed.is_empty() {
                    "설치 모델 없음".to_string()
                } else {
                    format!("설치 {}개 대기", installed.len())
                },
            )
        };

        Some(LlmSnapshot {
            provider: "OLLAMA".to_string(),
            endpoint_label: "LOCAL LLM · OLLAMA (:11434)".to_string(),
            state,
            active_model,
            vram_used_mb,
            vram_total_mb,
            ttl_label,
            installed,
        })
    }

    pub fn poll_lm_studio(&self, base_url: &str, vram_total_mb: u64) -> Option<LlmSnapshot> {
        let base = base_url.trim_end_matches('/');
        // /v1/models는 로드되지 않은 모델까지 돌려주므로 상태가 들어 있는 네이티브 API를 쓴다.
        let resp = self.agent.get(&format!("{base}/api/v0/models")).call().ok()?;
        let body: LmStudioModelsResponse = resp.into_json().ok()?;
        let (installed, active_model) = parse_lm_studio_models(body);
        let state = if active_model.is_some() {
            LlmState::Loaded
        } else {
            LlmState::Idle
        };
        Some(LlmSnapshot {
            provider: "LMSTUDIO".to_string(),
            endpoint_label: "LOCAL LLM · LM STUDIO (:1234)".to_string(),
            state,
            active_model,
            vram_used_mb: 0,
            vram_total_mb,
            ttl_label: "API Ready".to_string(),
            installed,
        })
    }

    /// 현재 메모리에 올라온 Ollama 모델을 즉시 언로드해 VRAM을 회수한다 (`keep_alive: 0`).
    pub fn unload_ollama_model(&self, base_url: &str, model: &str) -> Result<(), String> {
        let base = base_url.trim_end_matches('/');
        let payload = serde_json::json!({
            "model": model,
            "prompt": "",
            "keep_alive": 0
        });
        self.slow_agent
            .post(&format!("{base}/api/generate"))
            .send_json(payload)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 선택한 설치 모델을 VRAM에 예열 로드한다. auto_swap=true면 기존 로드 모델을 먼저 언로드해 OOM을 방지한다.
    pub fn load_ollama_model(
        &self,
        base_url: &str,
        target_model: &str,
        current_model: Option<&str>,
        auto_swap: bool,
        keep_alive: &str,
    ) -> Result<(), String> {
        if auto_swap {
            if let Some(cur) = current_model {
                if cur != target_model {
                    let _ = self.unload_ollama_model(base_url, cur);
                }
            }
        }
        let base = base_url.trim_end_matches('/');
        let payload = serde_json::json!({
            "model": target_model,
            "prompt": "",
            "stream": false,
            "keep_alive": keep_alive
        });
        self.slow_agent
            .post(&format!("{base}/api/generate"))
            .send_json(payload)
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct OllamaPsResponse {
    #[serde(default)]
    models: Vec<OllamaRunningModel>,
}

#[derive(Debug, Deserialize)]
struct OllamaRunningModel {
    name: String,
    size: Option<u64>,
    size_vram: Option<u64>,
    expires_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaTagModel>,
}

#[derive(Debug, Deserialize)]
struct OllamaTagModel {
    name: String,
    #[serde(default)]
    size: u64,
    details: Option<OllamaTagDetails>,
}

#[derive(Debug, Deserialize)]
struct OllamaTagDetails {
    quantization_level: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LmStudioModelsResponse {
    #[serde(default)]
    data: Vec<LmStudioModel>,
}

#[derive(Debug, Deserialize)]
struct LmStudioModel {
    id: String,
    state: Option<String>,
    quantization: Option<String>,
}

fn parse_lm_studio_models(resp: LmStudioModelsResponse) -> (Vec<InstalledModel>, Option<String>) {
    let active = resp
        .data
        .iter()
        .find(|m| m.state.as_deref() == Some("loaded"))
        .map(|m| m.id.clone());
    let installed = resp
        .data
        .into_iter()
        .map(|m| InstalledModel {
            name: m.id,
            size_bytes: 0,
            quant: m.quantization.unwrap_or_else(|| "LOCAL".to_string()),
            provider: "LM Studio".to_string(),
        })
        .collect();
    (installed, active)
}

fn parse_ollama_tags(resp: OllamaTagsResponse) -> Vec<InstalledModel> {
    let mut out: Vec<InstalledModel> = resp
        .models
        .into_iter()
        .map(|m| InstalledModel {
            name: m.name,
            size_bytes: m.size,
            quant: m
                .details
                .and_then(|d| d.quantization_level)
                .unwrap_or_else(|| "LOCAL".to_string()),
            provider: "Ollama".to_string(),
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn format_expiry_hint(expires_at: &str) -> String {
    if expires_at.starts_with("0001-") {
        return "Pinned".to_string();
    }
    if let Some(t_idx) = expires_at.find('T') {
        let time = &expires_at[t_idx + 1..];
        if time.len() >= 5 {
            return format!("~{}", &time[..5]);
        }
    }
    "Loaded".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ollama_tags_and_sorts() {
        let raw = r#"{
            "models": [
                {"name": "qwen2.5-coder:14b", "size": 9878424780, "details": {"quantization_level": "Q4_K_M"}},
                {"name": "gemma3:12b", "size": 8697308774, "details": {"quantization_level": "Q4_K_M"}}
            ]
        }"#;
        let parsed: OllamaTagsResponse = serde_json::from_str(raw).unwrap();
        let list = parse_ollama_tags(parsed);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "gemma3:12b");
        assert_eq!(list[1].quant, "Q4_K_M");
        assert_eq!(list[1].size_gb_str(), "9.2 GB");
    }

    #[test]
    fn lm_studio_active_model_is_the_loaded_one() {
        let raw = r#"{"data": [
            {"id": "gemma-3-12b", "state": "not-loaded", "quantization": "Q4_K_M"},
            {"id": "qwen3-8b", "state": "loaded", "quantization": "4bit"}
        ]}"#;
        let (installed, active) = parse_lm_studio_models(serde_json::from_str(raw).unwrap());
        assert_eq!(installed.len(), 2);
        assert_eq!(active.as_deref(), Some("qwen3-8b"));
    }

    #[test]
    fn formats_expiry_hint() {
        assert_eq!(format_expiry_hint("0001-01-01T00:00:00Z"), "Pinned");
        assert_eq!(format_expiry_hint("2027-01-01T14:45:00.123Z"), "~14:45");
    }
}
