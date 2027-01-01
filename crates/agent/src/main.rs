//! 화면 없이 이 장비의 상태를 보여 주는 프로그램. 리눅스 서버처럼 위젯을 띄울 수 없는 곳에서 쓴다.
//!
//! `--share`를 붙이면 토큰을 만들어 저장하고, 다른 장비에 등록할 연결 코드를 출력한다.

use nody_pulse_agent::share::{self, Reach, DEFAULT_PORT};
use nody_pulse_agent::{Options, Server};
use nody_pulse_core::config::AppConfig;
use nody_pulse_core::llm::Endpoints;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::PathBuf;

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let has = |flag: &str| std::env::args().skip(1).any(|a| a == flag);
    let sharing = has("--share");
    let default_bind = if sharing { format!("0.0.0.0:{DEFAULT_PORT}") } else { format!("127.0.0.1:{DEFAULT_PORT}") };
    let bind = env("NODY_PULSE_BIND", &default_bind);
    let bind: SocketAddr = bind.parse().map_err(|_| format!("NODY_PULSE_BIND는 'IP:포트' 형식이어야 합니다: {bind}"))?;
    let mut token = env("NODY_PULSE_TOKEN", "").trim().to_string();
    if token.is_empty() && sharing {
        token = saved_token()?;
    }
    let name = match env("NODY_PULSE_NAME", "") {
        n if n.trim().is_empty() => share::computer_name(),
        n => n,
    };
    let cfg = AppConfig::default();
    let server = Server::start(Options {
        name: name.clone(),
        token: token.clone(),
        bind,
        endpoints: Endpoints {
            ollama: env("OLLAMA_URL", &cfg.ollama_url),
            lm_studio: env("LM_STUDIO_URL", &cfg.lm_studio_url),
            lm_studio_token: env("LM_API_TOKEN", ""),
            llama_cpp: env("LLAMA_CPP_URL", &cfg.llama_cpp_url),
            vllm: env("VLLM_URL", &cfg.vllm_url),
        },
    })?;

    println!("nody-pulse-agent {} - http://{bind} ({name})", env!("CARGO_PKG_VERSION"));
    if sharing {
        match share::connection_code(&name, &token, server.port()) {
            Some((code, reach)) => {
                println!("연결 코드: {code}");
                println!("{}", match reach {
                    Reach::Tailscale => "Tailscale 주소입니다. 같은 Tailscale 네트워크의 장비에서 연결됩니다.",
                    Reach::LocalNetwork => "같은 공유기나 사내망 안의 장비에서만 연결됩니다.",
                });
                println!("이 코드를 아는 사람은 상태를 보고 모델을 바꿀 수 있으니 공개하지 마세요.");
            }
            None => println!("네트워크 주소를 찾지 못해 연결 코드를 만들지 못했습니다."),
        }
    }
    let _ = std::io::stdout().flush();

    // 앱이 띄운 경우, 앱이 끝나 입력이 닫히면 함께 끝난다.
    if has("--until-stdin-closes") {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        return Ok(());
    }
    loop {
        std::thread::park();
    }
}

/// 다시 실행해도 연결 코드가 바뀌지 않도록 토큰을 사용자 폴더에 둔다.
fn saved_token() -> Result<String, String> {
    let home = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
        Some(PathBuf::from(home).join(".config"))
    });
    let dir = home.ok_or("사용자 폴더를 찾을 수 없습니다")?.join("nody-pulse");
    let path = dir.join("agent-token");
    if let Ok(t) = std::fs::read_to_string(&path) {
        if t.trim().len() >= nody_pulse_agent::MIN_TOKEN {
            return Ok(t.trim().to_string());
        }
    }
    let token = share::random_token()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    write_private(&path, &token).map_err(|e| format!("토큰을 저장하지 못했습니다: {e}"))?;
    Ok(token)
}

fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(path)?.write_all(text.as_bytes())
}
