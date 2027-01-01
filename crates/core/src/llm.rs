//! 로컬 LLM 서버 네 종류의 상태를 모으고, Ollama와 LM Studio의 모델을 올리고 내린다.

use crate::config::AppConfig;
use crate::model::{AdaptiveBackoff, InstalledModel, LlmSnapshot, LlmState, LoadedModel, Provider};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct Endpoints {
    pub ollama: String,
    pub lm_studio: String,
    pub lm_studio_token: String,
    pub llama_cpp: String,
    pub vllm: String,
}

impl From<&AppConfig> for Endpoints {
    fn from(c: &AppConfig) -> Self {
        Self {
            ollama: c.ollama_url.clone(),
            lm_studio: c.lm_studio_url.clone(),
            lm_studio_token: c.lm_studio_token.clone(),
            llama_cpp: c.llama_cpp_url.clone(),
            vllm: c.vllm_url.clone(),
        }
    }
}

impl Endpoints {
    fn base(&self, p: Provider) -> &str {
        match p {
            Provider::Ollama => &self.ollama,
            Provider::LmStudio => &self.lm_studio,
            Provider::LlamaCpp => &self.llama_cpp,
            Provider::Vllm => &self.vllm,
        }
        .trim()
        .trim_end_matches('/')
    }
}

/// 서버 하나에서 읽은 결과.
#[derive(Debug, Default, PartialEq)]
struct ServerStatus {
    installed: Vec<InstalledModel>,
    loaded: Vec<LoadedModel>,
}

/// 상태 조회기. 꺼져 있는 서버는 서버별 백오프에 따라 드물게 확인한다.
pub struct LlmMonitor {
    agent: ureq::Agent,
    slots: Vec<(Provider, AdaptiveBackoff, Option<Instant>)>,
    tags: Option<TagCache>,
}

/// Ollama에 설치된 모델 목록. 거의 바뀌지 않아 매번 묻지 않는다.
struct TagCache {
    base: String,
    at: Instant,
    installed: Vec<InstalledModel>,
    /// 새로 받아 온 목록에도 없던 실행 중 모델. 이것 때문에 매번 다시 묻지 않는다.
    unlisted: Vec<String>,
}

const TAGS_TTL: Duration = Duration::from_secs(60);

impl TagCache {
    fn is_fresh(&self, base: &str, ps: &OllamaPs) -> bool {
        let known = |name: &String| self.unlisted.contains(name) || self.installed.iter().any(|m| m.name == *name);
        self.base == base && self.at.elapsed() < TAGS_TTL && ps.models.iter().all(|m| known(&m.name))
    }
}

impl Default for LlmMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl LlmMonitor {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(180))
            .timeout_read(Duration::from_millis(900))
            .timeout_write(Duration::from_millis(400))
            .build();
        let slots = Provider::ALL.map(|p| (p, AdaptiveBackoff::new(1_500, 20_000), None)).to_vec();
        Self { agent, slots, tags: None }
    }

    pub fn poll(&mut self, ep: &Endpoints, vram_total_mb: u64, force: bool) -> LlmSnapshot {
        let mut online = Vec::new();
        for (provider, backoff, offline_since) in &mut self.slots {
            if ep.base(*provider).is_empty() {
                continue;
            }
            let waiting = offline_since.is_some_and(|t| t.elapsed() < Duration::from_millis(backoff.next_delay_ms()));
            if waiting && !force {
                continue;
            }
            match read_server(&self.agent, ep, *provider, &mut self.tags, force) {
                Some(status) => {
                    backoff.on_success();
                    *offline_since = None;
                    online.push((*provider, status));
                }
                None => {
                    backoff.on_failure();
                    *offline_since = Some(Instant::now());
                }
            }
        }
        merge(online, vram_total_mb)
    }
}

/// 설치 목록은 1분 동안 다시 쓰고, 목록에 없는 모델이 돌고 있거나 `force`면 새로 받는다.
fn read_ollama(agent: &ureq::Agent, base: &str, cache: &mut Option<TagCache>, force: bool) -> Option<ServerStatus> {
    let ps: OllamaPs = get_json(agent, &format!("{base}/api/ps"), "")?;
    if force || !cache.as_ref().is_some_and(|c| c.is_fresh(base, &ps)) {
        // 받지 못했으면 다음 조회에서 다시 묻는다.
        *cache = get_json::<OllamaTags>(agent, &format!("{base}/api/tags"), "").map(|tags| {
            let installed = installed_from(tags);
            let unlisted = ps.models.iter().map(|m| &m.name).filter(|n| installed.iter().all(|i| i.name != **n)).cloned().collect();
            TagCache { base: base.to_string(), at: Instant::now(), installed, unlisted }
        });
    }
    let installed = cache.as_ref().map(|c| c.installed.clone()).unwrap_or_default();
    Some(ServerStatus { installed, loaded: loaded_from(ps) })
}

fn read_server(
    agent: &ureq::Agent,
    ep: &Endpoints,
    p: Provider,
    tags: &mut Option<TagCache>,
    force: bool,
) -> Option<ServerStatus> {
    let base = ep.base(p);
    match p {
        Provider::Ollama => read_ollama(agent, base, tags, force),
        Provider::LmStudio => {
            let token = &ep.lm_studio_token;
            if let Some(v1) = get_json::<LmV1>(agent, &format!("{base}/api/v1/models"), token) {
                return Some(from_lm_v1(v1));
            }
            // 0.4 이전 버전은 상태만 볼 수 있다.
            get_json::<LmV0>(agent, &format!("{base}/api/v0/models"), token).map(from_lm_v0)
        }
        Provider::LlamaCpp | Provider::Vllm => {
            let list: OpenAiModels = get_json(agent, &format!("{base}/v1/models"), "")?;
            from_openai(list, p)
        }
    }
}

fn merge(online: Vec<(Provider, ServerStatus)>, vram_total_mb: u64) -> LlmSnapshot {
    let Some((first, _)) = online.first() else {
        return LlmSnapshot { vram_total_mb, ..Default::default() };
    };
    let labels: Vec<&str> = online.iter().map(|(p, _)| p.label()).collect();
    let labels = labels.join(" · ");
    let first = first.label().to_string();

    let (mut installed, mut loaded) = (Vec::new(), Vec::new());
    for (_, s) in online {
        installed.extend(s.installed);
        loaded.extend(s.loaded);
    }
    let active = loaded.first();
    LlmSnapshot {
        provider: active.map(|l: &LoadedModel| l.provider.label().to_string()).unwrap_or(first),
        endpoint_label: labels,
        state: if active.is_some() { LlmState::Loaded } else { LlmState::Idle },
        active_model: active.map(|l| l.name.clone()),
        vram_used_mb: loaded.iter().map(|l| l.vram_mb).sum(),
        vram_total_mb,
        ttl_label: match active {
            Some(l) => l.ttl_label.clone(),
            None if installed.is_empty() => "설치 모델 없음".to_string(),
            None => format!("설치 {}개 대기", installed.len()),
        },
        installed,
        loaded,
    }
}

/// 모델을 올리고 내리는 쪽. 오래 걸리므로 조회와 다른 스레드에서 쓴다.
pub struct LlmControl {
    agent: ureq::Agent,
}

impl Default for LlmControl {
    fn default() -> Self {
        Self::new()
    }
}

impl LlmControl {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(1))
            .timeout_read(Duration::from_secs(300))
            .timeout_write(Duration::from_secs(5))
            .build();
        Self { agent }
    }

    /// `replace`에 든 모델을 먼저 내린 뒤 새 모델을 올린다.
    pub fn load(
        &self,
        ep: &Endpoints,
        provider: Provider,
        model: &str,
        replace: &[LoadedModel],
        keep_alive: &str,
    ) -> Result<(), String> {
        if replace.iter().any(|l| l.provider == provider && l.name == model) && provider == Provider::LmStudio {
            return Ok(()); // LM Studio는 같은 모델을 다시 요청하면 인스턴스가 하나 더 생긴다.
        }
        let others: Vec<_> = replace.iter().filter(|l| !(l.provider == provider && l.name == model)).cloned().collect();
        self.unload(ep, &others)?;
        let base = ep.base(provider);
        match provider {
            Provider::Ollama => self.post(
                &format!("{base}/api/generate"),
                "",
                serde_json::json!({"model": model, "prompt": "", "stream": false, "keep_alive": keep_alive}),
            ),
            Provider::LmStudio => self.post(
                &format!("{base}/api/v1/models/load"),
                &ep.lm_studio_token,
                serde_json::json!({"model": model}),
            ),
            p => Err(format!("{}는 실행 중에 모델을 바꿀 수 없습니다", p.label())),
        }
    }

    /// 실행 중에 내릴 수 없는 llama.cpp·vLLM 모델은 건너뛴다.
    pub fn unload(&self, ep: &Endpoints, loaded: &[LoadedModel]) -> Result<(), String> {
        for l in loaded {
            let base = ep.base(l.provider);
            let result = match l.provider {
                Provider::Ollama => self.post(
                    &format!("{base}/api/generate"),
                    "",
                    serde_json::json!({"model": l.instance_id, "prompt": "", "stream": false, "keep_alive": 0}),
                ),
                Provider::LmStudio => self.post(
                    &format!("{base}/api/v1/models/unload"),
                    &ep.lm_studio_token,
                    serde_json::json!({"instance_id": l.instance_id}),
                ),
                Provider::LlamaCpp | Provider::Vllm => Ok(()),
            };
            result.map_err(|e| format!("{} 언로드 실패: {e}", l.name))?;
        }
        Ok(())
    }

    /// JSON을 보내고, 실패하면 서버가 알려 준 이유를 돌려준다.
    pub fn post(&self, url: &str, token: &str, body: serde_json::Value) -> Result<(), String> {
        with_token(self.agent.post(url), token).send_json(body).map(drop).map_err(error_text)
    }
}

fn with_token(req: ureq::Request, token: &str) -> ureq::Request {
    if token.is_empty() {
        req
    } else {
        req.set("Authorization", &format!("Bearer {token}"))
    }
}

fn get_json<T: DeserializeOwned>(agent: &ureq::Agent, url: &str, token: &str) -> Option<T> {
    with_token(agent.get(url), token).call().ok()?.into_json().ok()
}

pub fn error_text(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let body: serde_json::Value = resp.into_json().unwrap_or_default();
            let err = &body["error"];
            err.as_str()
                .or_else(|| err["message"].as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {code}"))
        }
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::ConnectionFailed | ureq::ErrorKind::Dns => "서버에 연결할 수 없습니다".to_string(),
            _ => "서버 응답이 끊겼습니다".to_string(),
        },
    }
}

// ---- 서버별 응답 형식 ----

#[derive(Deserialize)]
struct OllamaPs {
    #[serde(default)]
    models: Vec<OllamaRunning>,
}

#[derive(Deserialize)]
struct OllamaRunning {
    name: String,
    size: Option<u64>,
    size_vram: Option<u64>,
    expires_at: Option<String>,
}

#[derive(Deserialize)]
struct OllamaTags {
    #[serde(default)]
    models: Vec<OllamaTag>,
}

#[derive(Deserialize)]
struct OllamaTag {
    name: String,
    #[serde(default)]
    size: u64,
    details: Option<OllamaDetails>,
}

#[derive(Deserialize)]
struct OllamaDetails {
    quantization_level: Option<String>,
}

fn loaded_from(ps: OllamaPs) -> Vec<LoadedModel> {
    let model = |m: OllamaRunning| LoadedModel {
        instance_id: m.name.clone(),
        name: m.name,
        provider: Provider::Ollama,
        vram_mb: m.size_vram.or(m.size).unwrap_or(0) / 1_048_576,
        ttl_label: m.expires_at.as_deref().map(expiry_hint).unwrap_or_default(),
    };
    ps.models.into_iter().map(model).collect()
}

fn installed_from(tags: OllamaTags) -> Vec<InstalledModel> {
    let model = |m: OllamaTag| InstalledModel {
        name: m.name,
        size_bytes: m.size,
        quant: m.details.and_then(|d| d.quantization_level).unwrap_or_default(),
        provider: Provider::Ollama,
    };
    let mut installed: Vec<_> = tags.models.into_iter().map(model).collect();
    installed.sort_by(|a, b| a.name.cmp(&b.name));
    installed
}

#[derive(Deserialize)]
struct LmV1 {
    models: Vec<LmV1Model>,
}

#[derive(Deserialize)]
struct LmV1Model {
    #[serde(rename = "type")]
    kind: String,
    key: String,
    #[serde(default)]
    size_bytes: u64,
    quantization: Option<LmQuant>,
    #[serde(default)]
    loaded_instances: Vec<LmInstance>,
}

#[derive(Deserialize)]
struct LmQuant {
    name: Option<String>,
}

#[derive(Deserialize)]
struct LmInstance {
    id: String,
}

fn from_lm_v1(resp: LmV1) -> ServerStatus {
    let mut out = ServerStatus::default();
    for m in resp.models.into_iter().filter(|m| m.kind == "llm") {
        out.loaded.extend(m.loaded_instances.into_iter().map(|i| LoadedModel {
            name: m.key.clone(),
            instance_id: i.id,
            provider: Provider::LmStudio,
            vram_mb: m.size_bytes / 1_048_576,
            ttl_label: "LM Studio".to_string(),
        }));
        out.installed.push(InstalledModel {
            name: m.key,
            size_bytes: m.size_bytes,
            quant: m.quantization.and_then(|q| q.name).unwrap_or_default(),
            provider: Provider::LmStudio,
        });
    }
    out
}

#[derive(Deserialize)]
struct LmV0 {
    data: Vec<LmV0Model>,
}

#[derive(Deserialize)]
struct LmV0Model {
    id: String,
    state: Option<String>,
}

fn from_lm_v0(resp: LmV0) -> ServerStatus {
    let loaded = resp
        .data
        .into_iter()
        .filter(|m| m.state.as_deref() == Some("loaded"))
        .map(|m| LoadedModel {
            instance_id: m.id.clone(),
            name: m.id,
            provider: Provider::LmStudio,
            vram_mb: 0,
            ttl_label: "LM Studio".to_string(),
        })
        .collect();
    ServerStatus { installed: Vec::new(), loaded }
}

#[derive(Deserialize)]
struct OpenAiModels {
    data: Vec<OpenAiModel>,
}

#[derive(Deserialize)]
struct OpenAiModel {
    id: String,
    #[serde(default)]
    owned_by: String,
    meta: Option<OpenAiMeta>,
    /// llama.cpp 라우터 모드는 올라가지 않은 모델도 목록에 넣고 상태로 구분한다.
    status: Option<RouterStatus>,
}

#[derive(Deserialize)]
struct RouterStatus {
    value: String,
}

#[derive(Deserialize)]
struct OpenAiMeta {
    size: Option<u64>,
}

/// 8080·8000은 흔한 포트라, 응답한 서버가 정말 그 종류인지 `owned_by`로 확인한다.
fn from_openai(list: OpenAiModels, p: Provider) -> Option<ServerStatus> {
    let owner = match p {
        Provider::LlamaCpp => "llamacpp",
        _ => "vllm",
    };
    let loaded: Vec<_> = list
        .data
        .into_iter()
        .filter(|m| m.owned_by == owner && m.status.as_ref().map_or(true, |s| s.value == "loaded"))
        .map(|m| LoadedModel {
            // llama.cpp는 기본 이름이 파일 경로라 마지막 부분만 보여 준다.
            name: m.id.rsplit(['/', '\\']).next().unwrap_or(&m.id).trim_end_matches(".gguf").to_string(),
            instance_id: m.id,
            provider: p,
            vram_mb: m.meta.and_then(|x| x.size).unwrap_or(0) / 1_048_576,
            ttl_label: "상시 실행".to_string(),
        })
        .collect();
    (!loaded.is_empty()).then_some(ServerStatus { installed: Vec::new(), loaded })
}

fn expiry_hint(expires_at: &str) -> String {
    if expires_at.starts_with("0001-") {
        return "계속 유지".to_string();
    }
    expires_at
        .split_once('T')
        .and_then(|(_, time)| time.get(..5))
        .map(|t| format!("~{t}"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn json<T: DeserializeOwned>(raw: &str) -> T {
        serde_json::from_str(raw).unwrap()
    }

    /// 경로별로 정해 둔 응답을 돌려주고 받은 POST를 기록하는 서버.
    fn fake_server(routes: &'static [(&'static str, u16, &'static str)]) -> (String, Arc<Mutex<Vec<String>>>) {
        let (url, posts, _) = recording_server(routes);
        (url, posts)
    }

    type Log = Arc<Mutex<Vec<String>>>;

    /// 주소, 받은 POST, 받은 GET 경로
    fn recording_server(routes: &'static [(&'static str, u16, &'static str)]) -> (String, Log, Log) {
        let asked = Log::default();
        let gets = Arc::clone(&asked);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&log);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut first, mut len, mut auth) = (String::new(), 0usize, String::new());
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let lower = line.to_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    if let Some(v) = lower.strip_prefix("authorization:") {
                        auth = v.trim().to_string();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                let path = first.split(' ').nth(1).unwrap().to_string();
                if first.starts_with("GET") {
                    gets.lock().unwrap().push(path.clone());
                } else {
                    seen.lock().unwrap().push(format!("{path} {auth} {}", String::from_utf8(body).unwrap()));
                }
                let (code, reply) =
                    routes.iter().find(|r| r.0 == path).map(|r| (r.1, r.2)).unwrap_or((404, "{}"));
                let mut s = stream;
                let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            }
        });
        (url, log, asked)
    }

    fn endpoints() -> Endpoints {
        Endpoints {
            ollama: String::new(),
            lm_studio: String::new(),
            lm_studio_token: String::new(),
            llama_cpp: String::new(),
            vllm: String::new(),
        }
    }

    const OLLAMA: &[(&str, u16, &str)] = &[
        ("/api/ps", 200, r#"{"models":[{"name":"a","size_vram":1073741824,"expires_at":"2027-01-01T14:45:00Z"},{"name":"b","size":2147483648}]}"#),
        ("/api/tags", 200, r#"{"models":[{"name":"c","size":1},{"name":"a","size":9878424780,"details":{"quantization_level":"Q4_K_M"}}]}"#),
        ("/api/generate", 200, "{}"),
    ];
    const LM: &[(&str, u16, &str)] = &[
        ("/api/v1/models", 200, r#"{"models":[
            {"type":"llm","key":"google/gemma","size_bytes":1048576,"quantization":{"name":"Q4_K_M"},"loaded_instances":[{"id":"gemma:2"}]},
            {"type":"llm","key":"qwen","size_bytes":5,"quantization":null,"loaded_instances":[]},
            {"type":"embedding","key":"nomic","size_bytes":5,"loaded_instances":[{"id":"nomic"}]}]}"#),
        ("/api/v1/models/load", 200, "{}"),
        ("/api/v1/models/unload", 200, "{}"),
    ];

    #[test]
    fn merges_every_running_server() {
        let ep = Endpoints { ollama: fake_server(OLLAMA).0, lm_studio: fake_server(LM).0, ..endpoints() };
        let s = LlmMonitor::new().poll(&ep, 16384, true);
        assert_eq!(s.endpoint_label, "Ollama · LM Studio");
        assert_eq!(s.active_title().as_deref(), Some("a +2"));
        assert_eq!(s.vram_used_mb, 1024 + 2048 + 1);
        assert_eq!(s.ttl_label, "~14:45");
        let names: Vec<_> = s.installed.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["a", "c", "google/gemma", "qwen"]);
        assert_eq!(s.installed[0].size_gb_str(), "9.2 GB");
    }

    #[test]
    fn ollama_tags_are_cached_until_forced_or_stale() {
        let (ollama, _, gets) = recording_server(OLLAMA);
        let ep = Endpoints { ollama, ..endpoints() };
        let count = |path: &str| gets.lock().unwrap().iter().filter(|p| *p == path).count();
        let mut m = LlmMonitor::new();
        let first = m.poll(&ep, 0, false);
        for _ in 0..4 {
            assert_eq!(m.poll(&ep, 0, false), first);
        }
        // "b"는 목록에 없지만 이미 확인했으므로 다시 묻지 않는다.
        assert_eq!((count("/api/ps"), count("/api/tags")), (5, 1));
        m.poll(&ep, 0, true);
        assert_eq!(count("/api/tags"), 2, "force면 새로 받는다");

        // 목록에 없는 모델이 새로 돌고 있으면 새로 받는다.
        m.tags.as_mut().unwrap().installed.retain(|i| i.name != "a");
        m.poll(&ep, 0, false);
        assert_eq!(count("/api/tags"), 3);

        // 1분이 지나면 새로 받는다.
        if let Some(old) = Instant::now().checked_sub(TAGS_TTL) {
            m.tags.as_mut().unwrap().at = old;
            m.poll(&ep, 0, false);
            assert_eq!(count("/api/tags"), 4);
        }
    }

    #[test]
    fn swap_unloads_across_servers_first() {
        let (ollama, ollama_log) = fake_server(OLLAMA);
        let (lm_studio, lm_log) = fake_server(LM);
        let ep = Endpoints { ollama, lm_studio, lm_studio_token: "t0k".into(), ..endpoints() };
        let loaded = LlmMonitor::new().poll(&ep, 0, true).loaded;
        LlmControl::new().load(&ep, Provider::LmStudio, "qwen", &loaded, "15m").unwrap();
        assert_eq!(ollama_log.lock().unwrap().len(), 2);
        let lm = lm_log.lock().unwrap();
        assert_eq!(
            *lm,
            [
                r#"/api/v1/models/unload bearer t0k {"instance_id":"gemma:2"}"#,
                r#"/api/v1/models/load bearer t0k {"model":"qwen"}"#
            ]
        );
    }

    #[test]
    fn load_failure_reports_server_reason() {
        let (ollama, _) = fake_server(&[("/api/generate", 500, r#"{"error":"model requires more system memory"}"#)]);
        let ep = Endpoints { ollama, ..endpoints() };
        let err = LlmControl::new().load(&ep, Provider::Ollama, "big", &[], "15m").unwrap_err();
        assert_eq!(err, "model requires more system memory");
    }

    #[test]
    fn offline_server_is_not_retried_immediately() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let ep = Endpoints { ollama: format!("http://{port}"), ..endpoints() };
        let mut m = LlmMonitor::new();
        assert_eq!(m.poll(&ep, 0, false).state, LlmState::Offline);
        let first = m.slots[0].2;
        m.poll(&ep, 0, false);
        assert_eq!(m.slots[0].2, first);
        m.poll(&ep, 0, true);
        assert_ne!(m.slots[0].2, first);
    }

    #[test]
    fn identifies_llama_cpp_and_ignores_other_services() {
        let raw = r#"{"data":[{"id":"../models/Llama-3.1-8B-Q4_K_M.gguf","owned_by":"llamacpp","meta":{"size":4912898304}}]}"#;
        let s = from_openai(json(raw), Provider::LlamaCpp).unwrap();
        assert_eq!((s.loaded[0].name.as_str(), s.loaded[0].vram_mb), ("Llama-3.1-8B-Q4_K_M", 4685));
        assert_eq!(from_openai(json(raw), Provider::Vllm), None);
    }

    #[test]
    fn old_lm_studio_shows_only_loaded_models() {
        let s = from_lm_v0(json(r#"{"data":[{"id":"x","state":"not-loaded"},{"id":"y","state":"loaded"}]}"#));
        assert_eq!(s.loaded.len(), 1);
        assert_eq!(s.loaded[0].name, "y");
    }

    #[test]
    fn formats_expiry_hint() {
        assert_eq!(expiry_hint("0001-01-01T00:00:00Z"), "계속 유지");
        assert_eq!(expiry_hint("2027-01-01T14:45:00.123Z"), "~14:45");
    }
}
