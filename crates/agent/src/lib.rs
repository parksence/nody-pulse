//! 다른 장비의 위젯에 이 장비의 상태를 보여 주고 모델 교체 요청을 받는 작은 HTTP 서버.

use nody_pulse_core::llm::{Endpoints, LlmControl, LlmMonitor};
use nody_pulse_core::model::{LlmSnapshot, LlmState, NodeSnapshot, Provider};
use nody_pulse_telemetry::Sampler;
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub mod share;

/// 다른 장비에 열 때 필요한 최소 토큰 길이
pub const MIN_TOKEN: usize = 16;
const MAX_CONNECTIONS: usize = 32;
const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// 여러 위젯이 동시에 물어도 이 간격보다 자주 측정하지 않는다.
const MIN_SAMPLE_GAP: Duration = Duration::from_millis(900);

struct Collector {
    sampler: Sampler,
    monitor: LlmMonitor,
    last: Option<(Instant, NodeSnapshot)>,
}

struct Agent {
    name: String,
    token: String,
    endpoints: Endpoints,
    control: LlmControl,
    collector: Mutex<Collector>,
    /// 지금 올리고 있는 모델 이름
    loading: Mutex<Option<String>>,
}

#[derive(Deserialize)]
struct LoadBody {
    model: String,
    provider: Option<Provider>,
}

/// 서버 설정. 값이 같으면 다시 띄울 필요가 없다.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub name: String,
    pub token: String,
    pub bind: SocketAddr,
    pub endpoints: Endpoints,
}

/// 떠 있는 서버. 놓으면(drop) 포트를 닫고 끝난다.
pub struct Server {
    wake: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(opts: Options) -> Result<Self, String> {
        if !opts.bind.ip().is_loopback() && opts.token.len() < MIN_TOKEN {
            return Err(format!("{}은 다른 장비에서 접속할 수 있는 주소라 {MIN_TOKEN}자 이상의 토큰이 필요합니다", opts.bind));
        }
        let listener = TcpListener::bind(opts.bind).map_err(|e| format!("{}을 열 수 없습니다: {e}", opts.bind))?;
        let mut wake = listener.local_addr().map_err(|e| e.to_string())?;
        if wake.ip().is_unspecified() {
            wake.set_ip(Ipv4Addr::LOCALHOST.into());
        }
        let agent = Arc::new(Agent {
            name: opts.name,
            token: opts.token,
            endpoints: opts.endpoints,
            control: LlmControl::new(),
            collector: Mutex::new(Collector { sampler: Sampler::new(), monitor: LlmMonitor::new(), last: None }),
            loading: Mutex::new(None),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let active = Arc::new(AtomicUsize::new(0));
            for stream in listener.incoming() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(stream) = stream else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let allowed = stream.peer_addr().is_ok_and(|a| is_private(a.ip()));
                if !allowed || active.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                    continue; // 놓으면 연결이 닫힌다.
                }
                let (agent, active) = (Arc::clone(&agent), Arc::clone(&active));
                active.fetch_add(1, Ordering::Relaxed);
                std::thread::spawn(move || {
                    handle(stream, &agent);
                    active.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
        Ok(Self { wake, stop, thread: Some(thread) })
    }

    pub fn port(&self) -> u16 {
        self.wake.port()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // accept에서 기다리는 스레드를 깨운다.
        let woke = TcpStream::connect_timeout(&self.wake, Duration::from_millis(500)).is_ok();
        if let (true, Some(t)) = (woke, self.thread.take()) {
            let _ = t.join();
        }
    }
}

/// 공유기 안이나 Tailscale 같은 사설망 주소인지. 인터넷에서 바로 들어온 연결은 받지 않는다.
fn is_private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => v6.is_loopback() || matches!(v6.segments()[0] & 0xFE00, 0xFC00) || v6.segments()[0] & 0xFFC0 == 0xFE80,
    }
}

fn handle(mut stream: TcpStream, agent: &Agent) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let Some(req) = read_request(&mut stream) else { return };
    let (status, body) = match authorize(&req, &agent.token) {
        Err((status, msg)) => (status, error_json(msg)),
        Ok(()) => route(&req, agent),
    };
    let reason = if status == 200 { "OK" } else { "Error" };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn error_json(msg: &str) -> String {
    serde_json::json!({"ok": false, "error": msg}).to_string()
}

fn authorize(req: &Request, token: &str) -> Result<(), (u16, &'static str)> {
    // 웹 페이지가 브라우저를 통해 로컬 에이전트를 조작하지 못하게 한다. 위젯은 Origin을 보내지 않는다.
    if req.header("origin").is_some() {
        return Err((403, "브라우저에서 온 요청은 받지 않습니다"));
    }
    if token.is_empty() {
        return Ok(());
    }
    let given = req.header("authorization").and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    if same_secret(given.as_bytes(), token.as_bytes()) {
        Ok(())
    } else {
        Err((401, "연결 코드의 토큰이 맞지 않습니다. 새 코드를 받아 다시 등록해 주세요"))
    }
}

/// 비교에 걸리는 시간으로 토큰을 추측하지 못하게 끝까지 비교한다.
fn same_secret(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn route(req: &Request, agent: &Agent) -> (u16, String) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/metrics" | "/") => {
            (200, serde_json::to_string(&agent.snapshot()).unwrap_or_else(|_| "{}".to_string()))
        }
        ("POST", "/llm/load") => match serde_json::from_str::<LoadBody>(&req.body) {
            Ok(body) => reply(agent.load(body)),
            Err(_) => (400, error_json("요청 형식이 잘못됐습니다")),
        },
        ("POST", "/llm/unload") => {
            let loaded = agent.snapshot().llm.loaded;
            let result = agent.control.unload(&agent.endpoints, &loaded);
            agent.forget_sample();
            reply(result)
        }
        _ => (404, error_json("없는 주소입니다")),
    }
}

fn reply(result: Result<(), String>) -> (u16, String) {
    match result {
        Ok(()) => (200, r#"{"ok":true}"#.to_string()),
        Err(e) => (500, error_json(&e)),
    }
}

impl Agent {
    fn snapshot(&self) -> NodeSnapshot {
        let mut c = self.collector.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = c.last.as_ref().filter(|(t, _)| t.elapsed() < MIN_SAMPLE_GAP).map(|(_, s)| s.clone());
        let mut snap = match fresh {
            Some(s) => s,
            None => {
                let hw = c.sampler.sample();
                let llm: LlmSnapshot = c.monitor.poll(&self.endpoints, hw.vram_total_mb.unwrap_or(0), false);
                let s = NodeSnapshot {
                    name: self.name.clone(),
                    online: true,
                    hw,
                    llm,
                    ..Default::default()
                };
                c.last = Some((Instant::now(), s.clone()));
                s
            }
        };
        if let Some(model) = self.loading.lock().ok().and_then(|g| g.clone()) {
            snap.llm.state = LlmState::Loading;
            snap.llm.active_model = Some(model);
        }
        snap
    }

    fn forget_sample(&self) {
        if let Ok(mut c) = self.collector.lock() {
            c.last = None;
        }
    }

    fn load(&self, body: LoadBody) -> Result<(), String> {
        let llm = self.snapshot().llm;
        // 목록에 있는 모델만 받는다.
        let target = llm
            .installed
            .iter()
            .find(|m| m.name == body.model && body.provider.map_or(true, |p| p == m.provider))
            .ok_or("설치된 모델 목록에 없습니다")?;
        {
            let mut loading = self.loading.lock().map_err(|_| "내부 오류")?;
            if loading.is_some() {
                return Err("다른 모델을 올리는 중입니다".to_string());
            }
            *loading = Some(target.name.clone());
        }
        let result = self.control.load(&self.endpoints, target.provider, &target.name, &llm.loaded, "15m");
        if let Ok(mut loading) = self.loading.lock() {
            *loading = None;
        }
        self.forget_sample();
        result
    }
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn parse_head(head: &str) -> Self {
        let mut lines = head.lines();
        let mut first = lines.next().unwrap_or("").split_whitespace();
        Self {
            method: first.next().unwrap_or("").to_string(),
            path: first.next().unwrap_or("").to_string(),
            headers: lines
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
                .collect(),
            body: String::new(),
        }
    }
}

/// 헤더와 본문이 다른 TCP 패킷으로 나뉘어 와도 Content-Length만큼 모두 읽는다.
fn read_request(stream: &mut impl Read) -> Option<Request> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let (mut req, body_at) = loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break (Request::parse_head(&String::from_utf8_lossy(&data[..end])), end + 4);
        }
        read_more(stream, &mut data, &mut buf)?;
    };
    let body_len = match req.header("content-length") {
        Some(v) => v.parse::<usize>().ok().filter(|n| *n <= MAX_REQUEST_BYTES)?,
        None => 0,
    };
    while data.len() < body_at + body_len {
        read_more(stream, &mut data, &mut buf)?;
    }
    req.body = String::from_utf8_lossy(&data[body_at..body_at + body_len]).into_owned();
    Some(req)
}

fn read_more(stream: &mut impl Read, data: &mut Vec<u8>, buf: &mut [u8]) -> Option<()> {
    if data.len() > MAX_REQUEST_BYTES {
        return None;
    }
    match stream.read(buf) {
        Ok(0) | Err(_) => None,
        Ok(n) => {
            data.extend_from_slice(&buf[..n]);
            Some(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 한 번에 한 조각씩만 돌려주는 가짜 소켓.
    struct Chunks(Vec<&'static [u8]>);

    impl Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Ok(0);
            }
            let c = self.0.remove(0);
            buf[..c.len()].copy_from_slice(c);
            Ok(c.len())
        }
    }

    fn get(headers: &str) -> Request {
        Request::parse_head(&format!("GET /metrics HTTP/1.1\r\n{headers}"))
    }

    #[test]
    fn reads_body_split_from_headers() {
        let mut s = Chunks(vec![
            b"POST /llm/load HTTP/1.1\r\nContent-",
            b"Length: 13\r\n\r\n",
            b"{\"model\":",
            b"\"a\"}",
        ]);
        let r = read_request(&mut s).unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.body.as_str()), ("POST", "/llm/load", "{\"model\":\"a\"}"));
    }

    #[test]
    fn rejects_truncated_or_oversized_body() {
        assert!(read_request(&mut Chunks(vec![b"POST / HTTP/1.1\r\nContent-Length: 99\r\n\r\n", b"{}"])).is_none());
        assert!(read_request(&mut Chunks(vec![b"POST / HTTP/1.1\r\nContent-Length: 999999999\r\n\r\n"])).is_none());
    }

    #[test]
    fn checks_token_and_origin() {
        let code = |r: Result<(), (u16, &str)>| r.err().map(|e| e.0);
        assert_eq!(code(authorize(&get(""), "")), None);
        assert_eq!(code(authorize(&get(""), "secret")), Some(401));
        assert_eq!(code(authorize(&get("Authorization: Bearer secre"), "secret")), Some(401));
        assert_eq!(code(authorize(&get("authorization: Bearer secret"), "secret")), None);
        assert_eq!(code(authorize(&get("Origin: https://evil.example"), "")), Some(403));
    }

    #[test]
    fn accepts_private_networks_only() {
        for ok in ["127.0.0.1", "192.168.0.9", "10.1.2.3", "172.20.0.1", "100.101.1.1", "::1", "fd7a::1", "fe80::1", "::ffff:10.0.0.1"] {
            assert!(is_private(ok.parse().unwrap()), "{ok}");
        }
        for bad in ["8.8.8.8", "100.63.0.1", "100.128.0.1", "172.32.0.1", "2001:4860::8888", "::ffff:8.8.8.8"] {
            assert!(!is_private(bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn serves_then_releases_the_port() {
        let none = || String::new();
        let endpoints =
            Endpoints { ollama: none(), lm_studio: none(), lm_studio_token: none(), llama_cpp: none(), vllm: none() };
        let opts = |port| Options {
            name: "시험".into(),
            token: "t".repeat(MIN_TOKEN),
            bind: SocketAddr::from(([127, 0, 0, 1], port)),
            endpoints: endpoints.clone(),
        };
        let open = Options { token: "short".into(), bind: "0.0.0.0:0".parse().unwrap(), ..opts(0) };
        assert!(Server::start(open).is_err());

        let server = Server::start(opts(0)).unwrap();
        let port = server.port();
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET /metrics HTTP/1.1\r\nAuthorization: Bearer {}\r\n\r\n", "t".repeat(MIN_TOKEN)).unwrap();
        let mut body = String::new();
        s.read_to_string(&mut body).unwrap();
        assert!(body.starts_with("HTTP/1.1 200") && body.contains("시험"), "{body}");
        drop(server);
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }
}
