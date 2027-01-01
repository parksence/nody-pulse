//! 새 버전을 백그라운드에서 받아 검증해 두고, 앱이 끝날 때 실행 파일을 바꾼다.
//!
//! Windows는 실행 중인 exe를 지우지는 못해도 이름은 바꿀 수 있다.
//! 그래서 지금 파일을 `.old`로 옮기고 받아 둔 `.new`를 제자리에 놓은 뒤 다시 실행한다.

use crate::platform;
use crate::state::{AppShared, Update};
use nody_pulse_core::update::{self, SUMS_FILE};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

const EXE_NAME: &str = "nody-pulse.exe";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// 해시 확인까지 끝나 바로 적용할 수 있는 새 버전
#[derive(Clone)]
pub struct Staged {
    pub tag: String,
    sha256: String,
}

fn with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

fn agent(redirects: u32, https_only: bool) -> Option<ureq::Agent> {
    let tls = native_tls::TlsConnector::new().ok()?;
    Some(
        ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls))
            .https_only(https_only)
            .redirects(redirects)
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
            .user_agent("nody-pulse")
            .build(),
    )
}

fn sha256(data: &[u8]) -> Result<String, String> {
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.ok().map_err(|e| e.message())?;
    Ok(update::hex(&out))
}

struct Releases {
    base: String,
}

impl Releases {
    fn new() -> Self {
        Self { base: update::base_url(std::env::var("NODY_PULSE_UPDATE_BASE").ok()) }
    }

    fn https(&self) -> bool {
        self.base.starts_with("https://")
    }

    /// 릴리스 페이지가 최신 태그 주소로 넘겨 주는 것만 읽는다. 기기 정보는 보내지 않는다.
    fn latest_tag(&self) -> Option<String> {
        let resp = agent(0, self.https())?.get(&format!("{}/releases/latest", self.base)).call().ok()?;
        update::tag_from_url(resp.header("location")?).map(str::to_string)
    }

    fn download(&self, tag: &str, file: &str) -> Result<Vec<u8>, String> {
        let url = format!("{}/releases/download/{tag}/{file}", self.base);
        let resp = agent(5, self.https()).ok_or("TLS를 쓸 수 없습니다")?.get(&url).call().map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("HTTP {code}"),
            ureq::Error::Transport(_) => "서버에 연결할 수 없습니다".to_string(),
        })?;
        let mut data = Vec::new();
        resp.into_reader().take(MAX_BYTES + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
        if data.len() as u64 > MAX_BYTES {
            return Err("파일이 너무 큽니다".into());
        }
        Ok(data)
    }

    fn fetch(&self, tag: &str) -> Result<(Vec<u8>, String), String> {
        let sums = String::from_utf8(self.download(tag, SUMS_FILE)?).map_err(|_| "체크섬 파일을 읽을 수 없습니다")?;
        let want = update::expected_sha256(&sums, EXE_NAME).ok_or("체크섬 목록에 실행 파일이 없습니다")?;
        let exe = self.download(tag, EXE_NAME)?;
        if !exe.starts_with(b"MZ") || sha256(&exe)? != want {
            return Err("받은 파일이 체크섬과 맞지 않습니다".into());
        }
        Ok((exe, want))
    }
}

/// 20초 뒤 처음 확인하고 여섯 시간마다 다시 확인한다. 메뉴에서 요청하면 바로 확인한다.
pub fn run(shared: Arc<AppShared>, asked: Receiver<()>) {
    cleanup();
    let releases = Releases::new();
    let mut wait = Duration::from_secs(20);
    loop {
        let manual = match asked.recv_timeout(wait) {
            Ok(()) => true,
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        wait = INTERVAL;
        if manual || shared.config().check_updates {
            check(&shared, &releases, manual);
        }
    }
}

fn check(shared: &AppShared, releases: &Releases, manual: bool) {
    let say = |text: String| {
        if manual {
            shared.balloon("업데이트", text);
        }
    };
    let Some(tag) = releases.latest_tag() else {
        return say("새 버전을 확인하지 못했습니다. 인터넷 연결을 확인해 주세요.".into());
    };
    if !update::is_newer(&tag, VERSION) {
        return say(format!("최신 버전(v{VERSION})을 쓰고 있습니다."));
    }
    if shared.staged().is_some_and(|s| s.tag == tag) {
        return say(format!("{tag} 업데이트가 준비되어 있습니다. 위젯에서 '다시 시작'을 누르면 적용됩니다."));
    }
    let already_told = shared.read().update == Update::Manual(tag.clone());

    let Ok(exe) = std::env::current_exe() else { return };
    let new = with_suffix(&exe, ".new");
    // 쓸 수 없는 폴더에 있으면 내려받기 전에 알 수 있다.
    if std::fs::write(&new, b"").is_err() {
        shared.set_update(Update::Manual(tag.clone()));
        if manual || !already_told {
            shared.balloon("업데이트", format!("{tag} 버전이 나왔습니다. 이 폴더에는 자동으로 설치할 수 없어 직접 내려받아야 합니다."));
        }
        return;
    }
    // 더 오래된 버전을 받아 둔 상태였다면 방금 덮어썼으므로 없던 일로 한다.
    shared.stage(None);
    shared.set_update(Update::None);
    let result = releases.fetch(&tag).and_then(|(data, sha)| std::fs::write(&new, data).map(|()| sha).map_err(|e| e.to_string()));
    match result {
        Ok(sha256) => {
            shared.stage(Some(Staged { tag: tag.clone(), sha256 }));
            shared.set_update(Update::Ready(tag.clone()));
            shared.balloon("업데이트 준비 완료", format!("위젯에서 '다시 시작'을 누르면 {tag}로 바뀝니다."));
        }
        Err(e) => {
            let _ = std::fs::remove_file(&new);
            say(format!("업데이트를 받지 못했습니다: {e}"));
        }
    }
}

/// 받아 둔 파일을 다시 검증하고 실행 파일과 바꾼다. 실패하면 원래대로 되돌린다.
pub fn install(staged: &Staged) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (new, old) = (with_suffix(&exe, ".new"), with_suffix(&exe, ".old"));
    let data = std::fs::read(&new).map_err(|e| e.to_string())?;
    if sha256(&data)? != staged.sha256 {
        let _ = std::fs::remove_file(&new);
        return Err("받아 둔 파일이 바뀌어 적용하지 않았습니다".into());
    }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(e.to_string());
    }
    Ok(())
}

/// 끝나기 직전에 exe를 다시 실행한다. 새 버전이 실행조차 되지 않으면 이전 버전으로 되돌려 실행한다.
///
/// `exe`는 파일을 바꾸기 전에 구한 경로여야 한다. 바꾼 뒤에 물으면 `.old`가 나올 수 있다.
pub fn relaunch(exe: &Path, updated: bool) {
    let arg = if updated { platform::UPDATED_ARG } else { platform::RESTARTED_ARG };
    if std::process::Command::new(exe).arg(arg).spawn().is_ok() {
        return;
    }
    let old = with_suffix(exe, ".old");
    if old.exists() && std::fs::rename(exe, with_suffix(exe, ".bad")).is_ok() {
        let _ = std::fs::rename(&old, exe);
        let _ = std::process::Command::new(exe).arg(platform::RESTARTED_ARG).spawn();
    }
}

/// 지난 업데이트가 남긴 파일을 지운다. 이전 프로세스가 막 끝나는 중일 수 있어 몇 번 더 시도한다.
fn cleanup() {
    let Ok(exe) = std::env::current_exe() else { return };
    for suffix in [".old", ".new", ".bad"] {
        let path = with_suffix(&exe, suffix);
        for _ in 0..10 {
            if !path.exists() || std::fs::remove_file(&path).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_with_system_crypto() {
        let want = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256(b"abc").unwrap(), want);
    }

    /// 네트워크가 필요해 CI에서만 따로 실행한다.
    #[test]
    #[ignore]
    fn downloads_and_verifies_latest_release() {
        let r = Releases::new();
        let tag = r.latest_tag().expect("태그를 읽지 못함");
        assert!(update::is_newer(&tag, "0.0.1"), "{tag}");
        let (exe, sha) = r.fetch(&tag).unwrap();
        assert!(exe.len() > 100_000 && sha.len() == 64);
    }
}
