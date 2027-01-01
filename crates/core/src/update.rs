//! 새 버전 확인에 쓰는 주소와 검증 규칙. 내려받기와 교체는 각 앱이 한다.

pub const REPO_URL: &str = "https://github.com/parksence/nody-pulse";
pub const RELEASES_URL: &str = "https://github.com/parksence/nody-pulse/releases/latest";
pub const SUMS_FILE: &str = "SHA256SUMS.txt";

/// `.../releases/tag/v1.2.3` 형태의 주소에서 태그를 꺼낸다.
pub fn tag_from_url(url: &str) -> Option<&str> {
    url.rsplit_once("/releases/tag/").map(|(_, t)| t).filter(|t| parse(t).is_some())
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
}

/// 릴리스 저장소 주소. 테스트에서만 이 컴퓨터의 모의 서버로 바꿀 수 있다.
pub fn base_url(overridden: Option<String>) -> String {
    overridden.filter(|u| u.starts_with("http://127.0.0.1:")).unwrap_or_else(|| REPO_URL.to_string())
}

/// `sha256sum` 출력에서 파일 하나의 해시를 찾는다.
pub fn expected_sha256(sums: &str, file: &str) -> Option<String> {
    sums.lines()
        .filter_map(|l| l.split_once(char::is_whitespace))
        .find(|(_, name)| name.trim().trim_start_matches('*') == file)
        .map(|(hash, _)| hash.to_ascii_lowercase())
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let out = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_numerically() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.3.0-beta", "0.2.0"));
    }

    #[test]
    fn reads_tag_from_redirect() {
        let url = "https://github.com/parksence/nody-pulse/releases/tag/v0.1.0";
        assert_eq!(tag_from_url(url), Some("v0.1.0"));
        assert_eq!(tag_from_url("https://github.com/login"), None);
    }

    #[test]
    fn finds_hash_by_exact_name() {
        let h = "a".repeat(64);
        let sums = format!("{}  nody-pulse-agent.exe\n{h} *nody-pulse.exe\nshort  other.zip\n", "b".repeat(64));
        assert_eq!(expected_sha256(&sums, "nody-pulse.exe"), Some(h));
        assert_eq!(expected_sha256(&sums, "other.zip"), None);
        assert_eq!(expected_sha256(&sums, "missing"), None);
    }

    #[test]
    fn only_loopback_can_replace_the_release_server() {
        assert_eq!(base_url(Some("http://127.0.0.1:9000".into())), "http://127.0.0.1:9000");
        assert_eq!(base_url(Some("http://127.0.0.1.evil.example".into())), REPO_URL);
        assert_eq!(base_url(Some("https://evil.example".into())), REPO_URL);
        assert_eq!(base_url(None), REPO_URL);
    }
}
