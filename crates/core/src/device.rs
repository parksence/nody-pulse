//! 다른 장비에 연결하는 데 필요한 정보와, 그것을 한 줄로 옮기는 연결 코드.
//!
//! 형식: `nodypulse://토큰@주소:포트/이름`

const SCHEME: &str = "nodypulse://";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    /// `호스트:포트`
    pub addr: String,
    pub token: String,
}

impl Device {
    pub fn parse(code: &str) -> Result<Self, &'static str> {
        const BAD: &str = "연결 코드가 올바르지 않습니다. nodypulse://로 시작하는 코드를 그대로 붙여 넣어 주세요.";
        let rest = code.trim().strip_prefix(SCHEME).ok_or(BAD)?;
        let (rest, name) = rest.split_once('/').unwrap_or((rest, ""));
        let (token, addr) = rest.split_once('@').unwrap_or(("", rest));
        let (host, port) = addr.rsplit_once(':').ok_or(BAD)?;
        // 주소는 그대로 URL에 들어가므로 호스트에 쓸 수 있는 글자만 받는다.
        let host_ok = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b));
        if !host_ok || !matches!(port.parse::<u16>(), Ok(p) if p > 0) {
            return Err(BAD);
        }
        let token = decode(token).filter(|t| t.bytes().all(|b| b.is_ascii_graphic())).ok_or(BAD)?;
        let name = decode(name).ok_or(BAD)?.chars().filter(|c| !c.is_control()).take(40).collect::<String>();
        let name = if name.trim().is_empty() { host.to_string() } else { name.trim().to_string() };
        Ok(Self { name, addr: addr.to_string(), token })
    }

    pub fn code(&self) -> String {
        let token = if self.token.is_empty() { String::new() } else { format!("{}@", encode(&self.token)) };
        format!("{SCHEME}{token}{}/{}", self.addr, encode(&self.name))
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
}

/// 코드 목록을 읽는다. 잘못된 줄과 같은 주소의 중복은 건너뛴다.
pub fn parse_list(codes: &[String]) -> Vec<Device> {
    let mut out: Vec<Device> = Vec::new();
    for d in codes.iter().filter_map(|c| Device::parse(c).ok()) {
        if out.iter().all(|o| o.addr != d.addr) {
            out.push(d);
        }
    }
    out
}

/// 구분 기호로 쓰이는 ASCII 기호와 공백만 바꾸고, 한글은 읽을 수 있게 둔다.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "-_.~".contains(c) || !c.is_ascii() {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", c as u32));
        }
    }
    out
}

fn decode(s: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_round_trips() {
        for (name, token) in [("거실 PC", "a1b2"), ("A/B@C %", "se/cr@et:1%"), ("열린 장비", "")] {
            let d = Device { name: name.into(), addr: "100.64.1.2:19434".into(), token: token.into() };
            assert_eq!(Device::parse(&d.code()), Ok(d.clone()), "{}", d.code());
        }
        let d = Device::parse(" nodypulse://tok@desk.local:19434/%EA%B1%B0%EC%8B%A4\n").unwrap();
        assert_eq!((d.name.as_str(), d.url("/metrics").as_str()), ("거실", "http://desk.local:19434/metrics"));
        assert_eq!(Device::parse("nodypulse://t@10.0.0.2:19434").unwrap().name, "10.0.0.2");
    }

    #[test]
    fn rejects_malformed_codes() {
        for bad in [
            "", "http://10.0.0.2:19434", "nodypulse://t@10.0.0.2", "nodypulse://t@10.0.0.2:0/x", "nodypulse://t@:19434/x",
            "nodypulse://t@evil.example?x=:80/a", "nodypulse://a%0d%0ab@10.0.0.2:1/x", "nodypulse://t@10.0.0.2:1/%zz",
        ] {
            assert!(Device::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn list_skips_duplicates_and_broken_lines() {
        let codes = ["nodypulse://a@h:1/one", "oops", "nodypulse://b@h:1/two", "nodypulse://a@h:2/three"].map(String::from);
        let names: Vec<_> = parse_list(&codes).into_iter().map(|d| d.name).collect();
        assert_eq!(names, ["one", "three"]);
    }
}
