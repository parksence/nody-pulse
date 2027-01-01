use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Local Ollama HTTP endpoint (default: http://127.0.0.1:11434)
    pub ollama_url: String,
    /// Optional local LM Studio HTTP endpoint (default: http://127.0.0.1:1234)
    pub lm_studio_url: String,
    /// Optional remote M4 Mac mini nody-pulse-agent URL over Tailscale (e.g. "http://100.x.y.z:19434")
    pub remote_agent_url: Option<String>,
    /// Display name for the remote node tab
    pub remote_node_name: String,
    /// Unload current model before loading a new one to prevent VRAM OOM
    pub auto_swap_unload: bool,
    /// Keep-alive duration when warming up a selected model (e.g. "15m", "30m")
    pub keep_alive: String,
    /// Hardware polling interval in ms when widget is visible
    pub hw_poll_visible_ms: u64,
    /// Hardware polling interval in ms when hidden in tray only
    pub hw_poll_tray_ms: u64,
    /// LLM status polling interval in ms when widget is visible
    pub llm_poll_visible_ms: u64,
    /// Start widget pinned on top
    pub start_pinned: bool,
    /// Start in compact mini mode
    pub start_compact: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ollama_url: "http://127.0.0.1:11434".to_string(),
            lm_studio_url: "http://127.0.0.1:1234".to_string(),
            remote_agent_url: None,
            remote_node_name: "M4 Mac mini".to_string(),
            auto_swap_unload: true,
            keep_alive: "15m".to_string(),
            hw_poll_visible_ms: 2000,
            hw_poll_tray_ms: 5000,
            llm_poll_visible_ms: 3000,
            start_pinned: true,
            start_compact: false,
        }
    }
}

impl AppConfig {
    pub fn default_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("nody-pulse.toml")))
            .unwrap_or_else(|| PathBuf::from("nody-pulse.toml"))
    }

    pub fn load_or_create(path: &Path) -> Self {
        if path.exists() {
            // 오타가 있어도 사용자가 적어 둔 파일은 덮어쓰지 않고 이번 실행만 기본값을 쓴다.
            return fs::read_to_string(path)
                .ok()
                .and_then(|raw| toml::from_str(raw.trim_start_matches('\u{feff}')).ok())
                .unwrap_or_default();
        }
        let cfg = AppConfig::default();
        if let Ok(rendered) = toml::to_string_pretty(&cfg) {
            let header = "# Nody Pulse 설정 파일 (exe와 같은 폴더에 저장)\n# remote_agent_url = \"http://100.x.y.z:19434\"\n\n";
            let _ = fs::write(path, format!("{header}{rendered}"));
        }
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrip() {
        let cfg = AppConfig::default();
        let raw = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&raw).unwrap();
        assert_eq!(parsed.ollama_url, "http://127.0.0.1:11434");
        assert!(parsed.auto_swap_unload);
        assert_eq!(parsed.hw_poll_visible_ms, 2000);
    }

    #[test]
    fn broken_config_is_kept_on_disk() {
        let path = std::env::temp_dir().join(format!("nody-pulse-test-{}.toml", std::process::id()));
        fs::write(&path, "remote_agent_url = \"http://oops").unwrap();
        let cfg = AppConfig::load_or_create(&path);
        let on_disk = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(cfg.remote_agent_url, None);
        assert_eq!(on_disk, "remote_agent_url = \"http://oops");
    }
}
