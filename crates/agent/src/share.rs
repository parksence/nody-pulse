//! 연결 코드를 만드는 데 필요한 값: 이 장비의 주소와 이름, 임의 토큰.

use nody_pulse_core::device::Device;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};

pub const DEFAULT_PORT: u16 = 19434;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Tailscale 주소라 어디서든 연결된다.
    Tailscale,
    /// 같은 공유기나 사내망 안에서만 연결된다.
    LocalNetwork,
}

/// 다른 장비에서 접속할 때 쓸 주소. Tailscale이 있으면 먼저 고른다.
pub fn reachable_address() -> Option<(Ipv4Addr, Reach)> {
    if let Some(ip) = route_source("100.100.100.100:53").filter(|ip| is_tailscale(*ip)) {
        return Some((ip, Reach::Tailscale));
    }
    // 문서용 주소(RFC 5737)라 실제 상대가 없다. 기본 경로로 나갈 때 쓰는 내 주소만 알아낸다.
    route_source("192.0.2.1:9").filter(|ip| !ip.is_loopback()).map(|ip| (ip, Reach::LocalNetwork))
}

/// UDP 소켓의 상대만 정한다. 패킷은 나가지 않는다.
fn route_source(target: &str) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(target).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn is_tailscale(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

pub fn connection_code(name: &str, token: &str, port: u16) -> Option<(String, Reach)> {
    let (ip, reach) = reachable_address()?;
    Some((Device { name: name.into(), addr: format!("{ip}:{port}"), token: token.into() }.code(), reach))
}

pub fn computer_name() -> String {
    let raw = raw_name().unwrap_or_default();
    let name = raw.trim().trim_end_matches(".local");
    match (name, std::env::consts::OS) {
        ("", "macos") => "Mac".into(),
        ("", "windows") => "Windows PC".into(),
        ("", _) => "Linux".into(),
        _ => name.to_string(),
    }
}

#[cfg(windows)]
fn raw_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(unix)]
fn raw_name() -> Option<String> {
    let mut buf = [0u8; 256];
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) } == 0;
    ok.then(|| String::from_utf8_lossy(buf.split(|b| *b == 0).next().unwrap_or(&[])).into_owned())
}

/// 운영체제의 암호용 난수로 만든 48자 토큰.
pub fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    fill_random(&mut bytes)?;
    Ok(nody_pulse_core::update::hex(&bytes))
}

#[cfg(windows)]
fn fill_random(buf: &mut [u8]) -> Result<(), String> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    unsafe { BCryptGenRandom(BCRYPT_ALG_HANDLE::default(), buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| e.message())
}

#[cfg(unix)]
fn fill_random(buf: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_and_differ() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert!(a.len() == 48 && a != b && a.len() >= crate::MIN_TOKEN);
    }

    #[test]
    fn computer_has_a_name() {
        let name = computer_name();
        assert!(!name.is_empty() && !name.ends_with(".local"), "{name}");
    }

    #[test]
    fn recognizes_tailscale_range() {
        assert!(is_tailscale(Ipv4Addr::new(100, 101, 2, 3)));
        assert!(!is_tailscale(Ipv4Addr::new(100, 128, 0, 1)));
    }
}
