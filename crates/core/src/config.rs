use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ollama_url: String,
    pub lm_studio_url: String,
    /// LM Studio에서 API 인증을 켰을 때만 필요하다.
    pub lm_studio_token: String,
    pub llama_cpp_url: String,
    pub vllm_url: String,
    /// 원격 nody-pulse-agent 주소 (예: "http://100.x.y.z:19434"). 비우면 쓰지 않는다.
    pub remote_agent_url: String,
    /// 원격 에이전트의 NODY_PULSE_TOKEN과 같은 값
    pub remote_agent_token: String,
    pub remote_node_name: String,
    /// 새 모델을 올리기 전에 기존 모델을 내린다
    pub auto_swap_unload: bool,
    pub keep_alive: String,
    pub hw_poll_visible_ms: u64,
    pub hw_poll_tray_ms: u64,
    pub llm_poll_visible_ms: u64,
    pub start_pinned: bool,
    pub start_compact: bool,
    /// 화면 배율. 0이면 Windows 설정을 따른다 (예: 1.5)
    pub ui_scale: f32,
    pub alerts: bool,
    pub gpu_temp_alert_c: u32,
    pub vram_alert_pct: u32,
    /// 새 버전을 자동으로 받아 두고, 다시 시작할 때 적용한다
    pub check_updates: bool,
    /// 화면 모드: "auto"(Windows 설정을 따름), "light", "dark"
    pub theme: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ollama_url: "http://127.0.0.1:11434".into(),
            lm_studio_url: "http://127.0.0.1:1234".into(),
            lm_studio_token: String::new(),
            llama_cpp_url: "http://127.0.0.1:8080".into(),
            vllm_url: "http://127.0.0.1:8000".into(),
            remote_agent_url: String::new(),
            remote_agent_token: String::new(),
            remote_node_name: "Mac mini".into(),
            auto_swap_unload: true,
            keep_alive: "15m".into(),
            hw_poll_visible_ms: 2000,
            hw_poll_tray_ms: 5000,
            llm_poll_visible_ms: 3000,
            start_pinned: true,
            start_compact: false,
            ui_scale: 0.0,
            alerts: true,
            gpu_temp_alert_c: 85,
            vram_alert_pct: 95,
            check_updates: true,
            theme: "auto".into(),
        }
    }
}

impl AppConfig {
    pub fn default_path() -> PathBuf {
        beside_exe("nody-pulse.toml")
    }

    pub fn has_remote(&self) -> bool {
        !self.remote_agent_url.trim().is_empty()
    }

    /// 잘못 적은 값 때문에 쉬지 않고 조회하거나 화면이 사라지지 않게 범위를 제한한다.
    fn clamped(mut self) -> Self {
        for ms in [&mut self.hw_poll_visible_ms, &mut self.hw_poll_tray_ms, &mut self.llm_poll_visible_ms] {
            *ms = (*ms).clamp(500, 60_000);
        }
        self.ui_scale = if self.ui_scale > 0.0 { self.ui_scale.clamp(0.75, 4.0) } else { 0.0 };
        self
    }

    fn parse(raw: &str) -> Option<Self> {
        toml::from_str::<Self>(raw.trim_start_matches('\u{feff}')).ok().map(Self::clamped)
    }

    /// 파일의 주석과 모르는 항목은 그대로 두고 값만 바꿔 저장한다.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let raw = fs::read_to_string(path).unwrap_or_default();
        let mut doc = match raw.trim_start_matches('\u{feff}').parse::<toml_edit::DocumentMut>() {
            Ok(doc) => doc,
            Err(_) => {
                // 읽을 수 없는 파일은 지우지 않고 옆에 남겨 둔다.
                fs::copy(path, path.with_extension("toml.bak")).map_err(|e| e.to_string())?;
                toml_edit::DocumentMut::new()
            }
        };
        let values = toml_edit::ser::to_document(self).map_err(|e| e.to_string())?;
        for (key, item) in values.iter() {
            let Some(mut value) = item.as_value().cloned() else { continue };
            match doc.get_mut(key).and_then(|i| i.as_value_mut()) {
                Some(old) => {
                    *value.decor_mut() = old.decor().clone();
                    *old = value;
                }
                None => {
                    doc.insert(key, toml_edit::Item::Value(value));
                }
            }
        }
        fs::write(path, doc.to_string()).map_err(|e| e.to_string())
    }
}

#[derive(Debug, PartialEq)]
pub enum Reload {
    Unchanged,
    Changed(Box<AppConfig>),
    Broken,
}

/// 설정 파일을 읽고, 저장될 때마다 다시 읽는다.
pub struct ConfigFile {
    path: PathBuf,
    seen: Option<(SystemTime, u64)>,
}

impl ConfigFile {
    /// 파일이 없으면 기본값으로 만든다. 오타가 있으면 덮어쓰지 않고 기본값으로 실행한다.
    pub fn open(path: PathBuf) -> (Self, AppConfig, bool) {
        if !path.exists() {
            let _ = fs::write(&path, "# Nody Pulse 설정. 저장하면 바로 반영됩니다.\n\n");
            let _ = AppConfig::default().save(&path);
        }
        let parsed = fs::read_to_string(&path).ok().and_then(|raw| AppConfig::parse(&raw));
        let ok = parsed.is_some() || !path.exists();
        let seen = stamp(&path);
        (Self { path, seen }, parsed.unwrap_or_default(), ok)
    }

    pub fn poll(&mut self) -> Reload {
        let now = stamp(&self.path);
        if now == self.seen || now.is_none() {
            return Reload::Unchanged;
        }
        self.seen = now;
        match fs::read_to_string(&self.path).ok().and_then(|raw| AppConfig::parse(&raw)) {
            Some(cfg) => Reload::Changed(Box::new(cfg)),
            None => Reload::Broken,
        }
    }
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let m = fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn beside_exe(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// 마지막 위젯 위치. 사용자가 고치는 설정 파일과 섞지 않으려고 따로 저장한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPos {
    pub x: i32,
    pub y: i32,
}

impl WindowPos {
    pub fn default_path() -> PathBuf {
        beside_exe("nody-pulse.state.toml")
    }

    pub fn load(path: &Path) -> Option<Self> {
        toml::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    pub fn save(&self, path: &Path) {
        if let Ok(raw) = toml::to_string(self) {
            let _ = fs::write(path, raw);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("nody-pulse-{}-{name}.toml", std::process::id()));
        let _ = fs::remove_file(&p);
        p
    }

    #[test]
    fn creates_default_file_then_reloads_edits() {
        let path = temp("reload");
        let (mut file, cfg, ok) = ConfigFile::open(path.clone());
        assert!(ok);
        assert_eq!(cfg, AppConfig::default());
        assert_eq!(file.poll(), Reload::Unchanged);
        fs::write(&path, "ui_scale = 1.5\nhw_poll_visible_ms = 1\n").unwrap();
        let Reload::Changed(cfg) = file.poll() else { panic!() };
        assert_eq!((cfg.ui_scale, cfg.hw_poll_visible_ms), (1.5, 500));
        fs::write(&path, "ui_scale = ").unwrap();
        assert_eq!(file.poll(), Reload::Broken);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn broken_config_is_kept_on_disk() {
        let path = temp("broken");
        fs::write(&path, "remote_agent_url = \"http://oops").unwrap();
        let (_, cfg, ok) = ConfigFile::open(path.clone());
        assert!(!ok);
        assert_eq!(cfg, AppConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), "remote_agent_url = \"http://oops");
        cfg.save(&path).unwrap();
        let bak = path.with_extension("toml.bak");
        assert_eq!(fs::read_to_string(&bak).unwrap(), "remote_agent_url = \"http://oops");
        fs::remove_file(path).unwrap();
        fs::remove_file(bak).unwrap();
    }

    #[test]
    fn save_keeps_comments_and_unknown_keys() {
        let path = temp("comments");
        fs::write(&path, "# 내 메모\nkeep_alive = \"5m\" # 짧게\nmine = 1\n").unwrap();
        let cfg = AppConfig { keep_alive: "30m".into(), ..Default::default() };
        cfg.save(&path).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.starts_with("# 내 메모\nkeep_alive = \"30m\" # 짧게\nmine = 1\n"), "{raw}");
        assert_eq!(AppConfig::parse(&raw).unwrap(), cfg);
        fs::remove_file(path).unwrap();
    }
}
