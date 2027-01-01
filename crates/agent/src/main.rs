use nody_pulse_core::llm::LlmClient;
use nody_pulse_core::model::{HwSnapshot, NodeSnapshot};
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_REQUEST_BYTES: usize = 64 * 1024;

struct AgentState {
    ollama_url: String,
    lm_studio_url: String,
    node_name: String,
    llm: LlmClient,
    last_snapshot: Mutex<NodeSnapshot>,
}

#[derive(Deserialize)]
struct LoadBody {
    model: String,
}

fn main() {
    let bind = std::env::var("NODY_PULSE_BIND").unwrap_or_else(|_| "127.0.0.1:19434".to_string());
    let ollama_url = std::env::var("OLLAMA_URL").unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
    let lm_studio_url = std::env::var("LM_STUDIO_URL").unwrap_or_else(|_| "http://127.0.0.1:1234".to_string());
    let node_name = std::env::var("NODY_PULSE_NAME").unwrap_or_else(|_| default_node_name());

    let state = Arc::new(AgentState {
        ollama_url,
        lm_studio_url,
        node_name: node_name.clone(),
        llm: LlmClient::new(),
        last_snapshot: Mutex::new(NodeSnapshot::remote_default(&node_name)),
    });

    let listener = TcpListener::bind(&bind).expect("Failed to bind nody-pulse-agent port");
    println!("nody-pulse-agent listening on http://{bind} ({node_name})");

    for stream in listener.incoming().flatten() {
        let st = Arc::clone(&state);
        std::thread::spawn(move || handle_conn(stream, &st));
    }
}

fn default_node_name() -> String {
    if cfg!(target_os = "macos") {
        "Mac".to_string()
    } else if cfg!(target_os = "windows") {
        "Windows Node".to_string()
    } else {
        "Linux Node".to_string()
    }
}

fn handle_conn(mut stream: TcpStream, st: &AgentState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let Some(req) = read_request(&mut stream) else { return };
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");

    match (method, path) {
        ("GET", "/metrics") | ("GET", "/") => {
            let snap = collect_snapshot(st);
            if let Ok(mut guard) = st.last_snapshot.lock() {
                *guard = snap.clone();
            }
            let body = serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string());
            write_json(&mut stream, 200, &body);
        }
        ("POST", "/llm/load") => {
            let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("").trim();
            match serde_json::from_str::<LoadBody>(body_str) {
                Ok(payload) => {
                    let cur = st
                        .last_snapshot
                        .lock()
                        .ok()
                        .and_then(|g| g.llm.active_model.clone());
                    match st
                        .llm
                        .load_ollama_model(&st.ollama_url, &payload.model, cur.as_deref(), true, "15m")
                    {
                        Ok(()) => write_json(&mut stream, 200, r#"{"ok":true}"#),
                        Err(e) => write_json(&mut stream, 500, &serde_json::json!({"ok":false,"error":e}).to_string()),
                    }
                }
                Err(_) => write_json(&mut stream, 400, r#"{"ok":false,"error":"invalid json"}"#),
            }
        }
        ("POST", "/llm/unload") => {
            let cur = st
                .llm
                .poll_ollama(&st.ollama_url, 0)
                .and_then(|l| l.active_model);
            if let Some(model) = cur {
                let _ = st.llm.unload_ollama_model(&st.ollama_url, &model);
            }
            write_json(&mut stream, 200, r#"{"ok":true}"#);
        }
        _ => write_json(&mut stream, 404, r#"{"error":"not found"}"#),
    }
}

/// 헤더와 본문이 다른 TCP 패킷으로 나뉘어 와도 Content-Length만큼 모두 읽는다.
fn read_request(stream: &mut impl Read) -> Option<String> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if let Some(head_end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..head_end]);
            let body_len = head
                .lines()
                .filter_map(|l| l.split_once(':'))
                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if data.len() - (head_end + 4) >= body_len {
                return Some(String::from_utf8_lossy(&data).into_owned());
            }
        }
        if data.len() > MAX_REQUEST_BYTES {
            return None;
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return None,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    }
}

fn write_json(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Internal Server Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn collect_snapshot(st: &AgentState) -> NodeSnapshot {
    let hw = sample_host_hw();
    let total_mem = hw.ram_total_mb;
    let mut llm = st.llm.poll_local(&st.ollama_url, &st.lm_studio_url, total_mem);
    llm.endpoint_label = format!("{} · {}", st.node_name.to_uppercase(), llm.provider);

    NodeSnapshot {
        name: st.node_name.clone(),
        online: true,
        latency_ms: Some(0),
        hw,
        llm,
        bridge_title: "REMOTE AGENT · DIRECT".to_string(),
        bridge_status: "Online".to_string(),
        bridge_left: format!("{} 상태 정상", st.node_name),
        bridge_right: "Rust Agent".to_string(),
        self_ram_kb: 0,
    }
}

fn sample_host_hw() -> HwSnapshot {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    #[cfg(target_os = "macos")]
    {
        let total_mb = read_macos_total_mem_mb();
        let used_mb = read_macos_used_mem_mb(total_mb);
        let ram_pct = if total_mb > 0 {
            ((used_mb * 100) / total_mb).min(100) as u8
        } else {
            0
        };
        let cpu_pct = read_unix_load_pct(cores);
        HwSnapshot {
            cpu_pct,
            cpu_sub: format!("Apple {cores}-Core"),
            ram_pct,
            ram_used_mb: used_mb,
            ram_total_mb: total_mb,
            gpu_pct: None,
            gpu_temp_c: None,
            vram_used_mb: Some(used_mb),
            vram_total_mb: Some(total_mb),
            gpu_backend: "Unified Mem".to_string(),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let cpu_pct = read_unix_load_pct(cores);
        HwSnapshot {
            cpu_pct,
            cpu_sub: format!("{cores} cores"),
            ram_pct: 0,
            ram_used_mb: 0,
            ram_total_mb: 0,
            gpu_pct: None,
            gpu_temp_c: None,
            vram_used_mb: None,
            vram_total_mb: None,
            gpu_backend: "Agent".to_string(),
        }
    }
}

#[cfg(target_os = "macos")]
fn read_macos_total_mem_mb() -> u64 {
    Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|b| b / 1_048_576)
        .unwrap_or(0)
}

#[cfg(target_os = "macos")]
fn read_macos_used_mem_mb(total_mb: u64) -> u64 {
    let out = Command::new("vm_stat").output().ok();
    let Some(text) = out.and_then(|o| String::from_utf8(o.stdout).ok()) else {
        return 0;
    };
    let page_size: u64 = text
        .lines()
        .next()
        .and_then(|l| l.split("page size of ").nth(1))
        .and_then(|r| r.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(16384);

    let mut active = 0u64;
    let mut wired = 0u64;
    let mut compressed = 0u64;
    for line in text.lines() {
        let val = line
            .split(':')
            .nth(1)
            .map(|v| v.trim().trim_end_matches('.'))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        if line.starts_with("Pages active") {
            active = val;
        } else if line.starts_with("Pages wired down") {
            wired = val;
        } else if line.starts_with("Pages occupied by compressor") {
            compressed = val;
        }
    }
    let used = (active + wired + compressed).saturating_mul(page_size) / 1_048_576;
    used.min(total_mb)
}

/// CPU 순간 사용률이 아니라 1분 load average를 코어 수로 나눈 근삿값이다.
#[cfg_attr(not(unix), allow(unused_variables))]
fn read_unix_load_pct(cores: usize) -> u8 {
    #[cfg(unix)]
    {
        if let Ok(out) = Command::new("sysctl").args(["-n", "vm.loadavg"]).output() {
            if let Ok(s) = String::from_utf8(out.stdout) {
                let first = s
                    .trim()
                    .trim_matches(|c| c == '{' || c == '}')
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(0.0);
                return ((first / cores.max(1) as f64) * 100.0).clamp(0.0, 100.0) as u8;
            }
        }
    }
    0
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

    #[test]
    fn reads_body_split_from_headers() {
        let mut s = Chunks(vec![
            b"POST /llm/load HTTP/1.1\r\nContent-Length: 13\r\n\r\n",
            b"{\"model\":",
            b"\"a\"}",
        ]);
        assert!(read_request(&mut s).unwrap().ends_with("{\"model\":\"a\"}"));
    }

    #[test]
    fn rejects_truncated_body() {
        let mut s = Chunks(vec![b"POST / HTTP/1.1\r\nContent-Length: 99\r\n\r\n", b"{}"]);
        assert!(read_request(&mut s).is_none());
    }
}
