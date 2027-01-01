pub const RELEASES_URL: &str = "https://github.com/parksence/nody-pulse/releases/latest";

/// `.../releases/tag/v1.2.3` 형태의 주소에서 태그를 꺼낸다.
pub fn tag_from_url(url: &str) -> Option<&str> {
    url.rsplit_once("/releases/tag/").map(|(_, t)| t).filter(|t| parse(t).is_some())
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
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
}
