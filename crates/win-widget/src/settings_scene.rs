//! 설정 창의 화면 구성. 창이나 Win32 호출 없이 "무엇을 어디에 둘지"만 정한다.

use crate::draw::{glyph, rect};
use nody_pulse_core::config::AppConfig;
use nody_pulse_core::device::Device;
use nody_pulse_core::i18n::{Lang, Text};
use nody_pulse_core::model::{LlmSnapshot, LlmState, Provider};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub const W: f32 = 720.0;
pub const H: f32 = 592.0;
pub const SIDE: f32 = 184.0;
const L: f32 = SIDE + 24.0;
const R: f32 = W - 24.0;
const IN: f32 = 16.0;

/// 컨트롤 번호. 스모크 테스트도 이 번호로 찾는다.
pub mod id {
    pub const ENTER: usize = 1; // IDOK
    pub const ESCAPE: usize = 2; // IDCANCEL
    pub const NAV: usize = 10;
    pub const BACK: usize = 20;
    pub const START: usize = 21;
    pub const GET: usize = 22;
    pub const SWAP: usize = 30;
    pub const ADDRESSES: usize = 31;
    pub const THEME: usize = 40;
    pub const LANGUAGE: usize = 45;
    pub const SIZE: usize = 50;
    pub const AUTOSTART: usize = 60;
    pub const UPDATES: usize = 61;
    pub const CHECK_UPDATE: usize = 62;
    pub const ALERTS: usize = 70;
    pub const TEMP_DOWN: usize = 71;
    pub const TEMP_UP: usize = 72;
    pub const VRAM_DOWN: usize = 73;
    pub const VRAM_UP: usize = 74;
    pub const SHARE: usize = 80;
    pub const COPY: usize = 81;
    pub const MORE: usize = 82;
    pub const FIELD: usize = 100;
    pub const CODE: usize = 150;
    pub const ADD: usize = 310;
    pub const REMOVE: usize = 400;
}

pub const THEMES: [&str; 3] = ["auto", "light", "dark"];
pub const SIZES: [f32; 5] = [0.0, 1.0, 1.25, 1.5, 2.0];
pub const DEVICES_PER_PAGE: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Models,
    General,
    Alerts,
    Devices,
    /// 모델 화면에서 들어가는 하위 화면
    Addresses,
}

pub const NAV: [Page; 4] = [Page::Models, Page::General, Page::Alerts, Page::Devices];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Heading,
    Title,
    Body,
    Strong,
    /// 여러 줄로 이어지는 설명
    Note,
    Icon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Text,
    Sub,
    Dim,
    Good,
    Danger,
    White,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Art {
    Card(D2D_RECT_F),
    /// 나란한 선택 버튼들의 바탕
    Track(D2D_RECT_F),
    Line(f32),
    Dot(f32, f32, f32, Tone),
    Text(Face, String, D2D_RECT_F, Tone, Align),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    Nav { icon: &'static str, on: bool },
    Toggle(bool),
    Segment(bool),
    Primary,
    Plain,
    /// 더 들어가는 화면이 있는 한 줄
    Link,
    Menu,
    Back,
    Step,
    Edit { secret: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Child {
    pub id: usize,
    /// 버튼에 적히거나 화면 낭독기가 읽는 이름. 입력칸에서는 처음 값이다.
    pub text: String,
    pub look: Look,
    pub r: D2D_RECT_F,
}

/// 화면을 정하는 데 필요한 모든 값.
pub struct Input<'a> {
    pub page: Page,
    pub lang: Lang,
    pub cfg: &'a AppConfig,
    pub llm: &'a LlmSnapshot,
    pub autostart: bool,
    pub sharing: bool,
    pub device_page: usize,
    pub error: Option<(usize, String)>,
    pub message: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Scene {
    pub art: Vec<Art>,
    pub children: Vec<Child>,
    y: f32,
}

pub fn field(cfg: &AppConfig, i: usize) -> &String {
    [&cfg.ollama_url, &cfg.lm_studio_url, &cfg.llama_cpp_url, &cfg.vllm_url, &cfg.lm_studio_token][i]
}

pub fn field_mut(cfg: &mut AppConfig, i: usize) -> &mut String {
    match i {
        0 => &mut cfg.ollama_url,
        1 => &mut cfg.lm_studio_url,
        2 => &mut cfg.llama_cpp_url,
        3 => &mut cfg.vllm_url,
        _ => &mut cfg.lm_studio_token,
    }
}

/// 비밀 값인 마지막 칸을 빼고는 모두 주소다.
pub const FIELDS: usize = 5;
pub const TOKEN_FIELD: usize = 4;

fn page_name(page: Page, t: &Text) -> (&'static str, &'static str) {
    match page {
        Page::Models => (t.nav_models, glyph::CHIP),
        Page::General => (t.nav_general, glyph::SETTINGS),
        Page::Alerts => (t.sec_alerts, glyph::BELL),
        Page::Devices => (t.sec_devices, glyph::DEVICES),
        Page::Addresses => (t.addresses, ""),
    }
}

pub fn build(i: &Input) -> Scene {
    let t = i.lang.text();
    let mut s = Scene::default();
    for (n, page) in NAV.into_iter().enumerate() {
        let (name, icon) = page_name(page, t);
        let on = page == i.page || (page == Page::Models && i.page == Page::Addresses);
        let y = 20.0 + n as f32 * 38.0;
        s.child(id::NAV + n, name, Look::Nav { icon, on }, rect(12.0, y, SIDE - 12.0, y + 34.0));
    }
    let mut title_left = L;
    if i.page == Page::Addresses {
        s.child(id::BACK, t.nav_models, Look::Back, rect(L - 4.0, 20.0, L + 26.0, 50.0));
        title_left = L + 34.0;
    }
    s.text(Face::Heading, page_name(i.page, t).0, rect(title_left, 16.0, R, 54.0), Tone::Text, Align::Left);
    s.y = 66.0;
    match i.page {
        Page::Models => models(&mut s, i, t),
        Page::Addresses => addresses(&mut s, i, t),
        Page::General => general(&mut s, i, t),
        Page::Alerts => alerts(&mut s, i, t),
        Page::Devices => devices(&mut s, i, t),
    }
    s
}

impl Scene {
    fn child(&mut self, id: usize, text: impl Into<String>, look: Look, r: D2D_RECT_F) {
        self.children.push(Child { id, text: text.into(), look, r });
    }

    fn text(&mut self, face: Face, text: impl Into<String>, r: D2D_RECT_F, tone: Tone, align: Align) {
        self.art.push(Art::Text(face, text.into(), r, tone, align));
    }

    /// 둥근 상자를 깔고 윗변을 돌려준다.
    fn card(&mut self, height: f32) -> f32 {
        let top = self.y;
        self.art.push(Art::Card(rect(L, top, R, top + height)));
        self.y += height + 14.0;
        top
    }

    /// 상자 안 한 줄의 제목과 설명. `right`부터는 컨트롤 자리다.
    fn label(&mut self, top: f32, height: f32, title: &str, desc: &str, right: f32) {
        if desc.is_empty() {
            self.text(Face::Body, title, rect(L + IN, top, right, top + height), Tone::Text, Align::Left);
        } else {
            self.text(Face::Body, title, rect(L + IN, top + 9.0, right, top + 29.0), Tone::Text, Align::Left);
            self.text(Face::Note, desc, rect(L + IN, top + 28.0, right, top + height - 6.0), Tone::Dim, Align::Left);
        }
    }

    fn toggle(&mut self, id: usize, top: f32, height: f32, title: &str, desc: &str, on: bool) {
        self.label(top, height, title, desc, R - IN - 56.0);
        let y = top + height / 2.0;
        self.child(id, title, Look::Toggle(on), rect(R - IN - 46.0, y - 14.0, R - IN, y + 14.0));
    }

    fn segments(&mut self, id: usize, top: f32, height: f32, width: f32, names: &[String], on: Option<usize>) {
        let y = top + height / 2.0;
        let left = R - 12.0 - width * names.len() as f32;
        self.art.push(Art::Track(rect(left - 2.0, y - 16.0, R - 10.0, y + 16.0)));
        for (n, name) in names.iter().enumerate() {
            let x = left + width * n as f32;
            self.child(id + n, name, Look::Segment(on == Some(n)), rect(x, y - 14.0, x + width, y + 14.0));
        }
    }

    fn stepper(&mut self, id: usize, top: f32, title: &str, value: String) {
        self.label(top, 50.0, title, "", R - 150.0);
        let y = top + 25.0;
        self.child(id, format!("{title} −"), Look::Step, rect(R - 136.0, y - 14.0, R - 104.0, y + 14.0));
        self.text(Face::Strong, value, rect(R - 102.0, y - 14.0, R - 46.0, y + 14.0), Tone::Text, Align::Center);
        self.child(id + 1, format!("{title} +"), Look::Step, rect(R - 44.0, y - 14.0, R - 12.0, y + 14.0));
    }

    fn error(&mut self, i: &Input, ids: std::ops::Range<usize>) {
        if let Some((_, why)) = i.error.as_ref().filter(|(at, _)| ids.contains(at)) {
            self.text(Face::Note, why, rect(L + IN, self.y - 8.0, R - IN, self.y + 28.0), Tone::Danger, Align::Left);
        }
    }
}

fn models(s: &mut Scene, i: &Input, t: &Text) {
    let servers: Vec<&str> = i.llm.servers().split(" · ").collect();
    let online = |p: Provider| servers.contains(&p.label());
    let ready = Provider::ALL.into_iter().any(online);

    // 처음 보는 사람이 지금 할 일이 있는지 바로 알 수 있게 맨 위에 적는다.
    let top = s.card(if ready { 82.0 } else { 126.0 });
    let (title, body) = if ready { (t.ready_title, t.ready_body) } else { (t.none_title, t.none_body) };
    s.art.push(Art::Dot(L + 34.0, top + 41.0, 16.0, if ready { Tone::Good } else { Tone::Dim }));
    let icon = if ready { glyph::CHECK } else { glyph::CHIP };
    s.text(Face::Icon, icon, rect(L + 18.0, top + 25.0, L + 50.0, top + 57.0), Tone::White, Align::Center);
    s.text(Face::Title, title, rect(L + 64.0, top + 12.0, R - IN, top + 34.0), Tone::Text, Align::Left);
    s.text(Face::Note, body, rect(L + 64.0, top + 34.0, R - IN, top + 72.0), Tone::Sub, Align::Left);
    if !ready {
        s.child(id::START, t.start_ollama, Look::Primary, rect(L + 64.0, top + 82.0, L + 204.0, top + 112.0));
        s.child(id::GET, t.get_ollama, Look::Plain, rect(L + 212.0, top + 82.0, L + 352.0, top + 112.0));
    }

    // 널리 쓰는 두 서버는 늘 보여 주고, 나머지는 켜져 있을 때만 보여 준다.
    let shown: Vec<Provider> =
        Provider::ALL.into_iter().filter(|p| matches!(p, Provider::Ollama | Provider::LmStudio) || online(*p)).collect();
    let top = s.card(shown.len() as f32 * 42.0);
    for (n, p) in shown.into_iter().enumerate() {
        let y = top + n as f32 * 42.0;
        if n > 0 {
            s.art.push(Art::Line(y));
        }
        let on = online(p);
        let count = i.llm.installed.iter().filter(|m| m.provider == p).count();
        let state = match (on, count) {
            (false, _) => t.not_running.to_string(),
            (true, 0) => t.connected.to_string(),
            (true, n) => format!("{}  ·  {}", t.connected, i.lang.installed_count(n)),
        };
        s.art.push(Art::Dot(L + IN + 4.0, y + 21.0, 4.0, if on { Tone::Good } else { Tone::Dim }));
        s.text(Face::Body, p.label(), rect(L + IN + 18.0, y, L + 150.0, y + 42.0), Tone::Text, Align::Left);
        s.text(Face::Body, state, rect(L + 150.0, y, R - IN, y + 42.0), Tone::Dim, Align::Right);
    }

    let top = s.card(104.0);
    s.toggle(id::SWAP, top, 60.0, t.chk_swap, t.swap_desc, i.cfg.auto_swap_unload);
    s.art.push(Art::Line(top + 60.0));
    s.child(id::ADDRESSES, t.addresses, Look::Link, rect(L + 4.0, top + 62.0, R - 4.0, top + 102.0));
}

fn addresses(s: &mut Scene, i: &Input, t: &Text) {
    s.text(Face::Note, t.addresses_desc, rect(L, s.y - 10.0, R, s.y + 14.0), Tone::Dim, Align::Left);
    s.y += 22.0;
    let top = s.card(FIELDS as f32 * 46.0);
    for n in 0..FIELDS {
        let y = top + n as f32 * 46.0;
        if n > 0 {
            s.art.push(Art::Line(y));
        }
        let name = ["Ollama", "LM Studio", "llama.cpp", "vLLM", t.lm_token][n];
        s.label(y, 46.0, name, "", L + 190.0);
        s.child(id::FIELD + n, field(i.cfg, n), Look::Edit { secret: n == TOKEN_FIELD }, rect(L + 194.0, y + 8.0, R - 10.0, y + 38.0));
    }
    s.error(i, id::FIELD..id::FIELD + FIELDS);
}

fn general(s: &mut Scene, i: &Input, t: &Text) {
    let top = s.card(150.0);
    s.label(top, 50.0, t.theme_label, "", L + 190.0);
    let names = [t.auto, t.theme_light, t.theme_dark].map(String::from);
    s.segments(id::THEME, top, 50.0, 84.0, &names, THEMES.iter().position(|k| *k == i.cfg.theme));
    s.art.push(Art::Line(top + 50.0));
    s.label(top + 50.0, 50.0, t.language_label, "", L + 190.0);
    let chosen = Lang::ALL.into_iter().find(|l| l.code().eq_ignore_ascii_case(&i.cfg.language));
    s.child(id::LANGUAGE, chosen.map_or(t.lang_auto, Lang::native_name), Look::Menu, rect(R - 212.0, top + 60.0, R - 10.0, top + 90.0));
    s.art.push(Art::Line(top + 100.0));
    s.label(top + 100.0, 50.0, t.size_label, "", L + 150.0);
    let names = SIZES.map(|v| if v == 0.0 { t.auto.to_string() } else { format!("{:.0}%", v * 100.0) });
    s.segments(id::SIZE, top + 100.0, 50.0, 56.0, &names, SIZES.iter().position(|v| *v == i.cfg.ui_scale));

    let top = s.card(108.0);
    s.toggle(id::AUTOSTART, top, 48.0, t.autostart_win, "", i.autostart);
    s.art.push(Art::Line(top + 48.0));
    s.toggle(id::UPDATES, top + 48.0, 60.0, t.chk_updates, t.updates_desc, i.cfg.check_updates);

    let top = s.card(50.0);
    s.label(top, 50.0, &format!("{}  {}", t.version, env!("CARGO_PKG_VERSION")), "", L + 250.0);
    s.child(id::CHECK_UPDATE, t.check_updates, Look::Plain, rect(R - 192.0, top + 10.0, R - 10.0, top + 40.0));
}

fn alerts(s: &mut Scene, i: &Input, t: &Text) {
    let on = i.cfg.alerts;
    let top = s.card(if on { 164.0 } else { 64.0 });
    s.toggle(id::ALERTS, top, 64.0, t.alerts_title, t.alerts_desc, on);
    if on {
        s.art.push(Art::Line(top + 64.0));
        s.stepper(id::TEMP_DOWN, top + 64.0, t.gpu_temp, format!("{}°C", i.cfg.gpu_temp_alert_c));
        s.art.push(Art::Line(top + 114.0));
        s.stepper(id::VRAM_DOWN, top + 114.0, t.vram_usage, format!("{}%", i.cfg.vram_alert_pct));
    }
}

fn devices(s: &mut Scene, i: &Input, t: &Text) {
    s.text(Face::Note, t.devices_optional, rect(L, s.y - 12.0, R, s.y + 18.0), Tone::Dim, Align::Left);
    s.y += 26.0;

    let note = i.message.as_ref().filter(|_| i.cfg.share);
    let top = s.card(72.0 + if i.sharing { 46.0 } else { 0.0 } + if note.is_some() { 92.0 } else { 0.0 });
    s.toggle(id::SHARE, top, 72.0, t.share_title, t.share_desc, i.cfg.share);
    let mut y = top + 72.0;
    if i.sharing {
        s.child(id::COPY, t.copy_code_btn, Look::Plain, rect(L + IN, y, L + IN + 190.0, y + 32.0));
        y += 42.0;
    }
    if let Some(note) = note {
        s.text(Face::Note, note, rect(L + IN, y, R - IN, y + 88.0), Tone::Sub, Align::Left);
    }

    let list: Vec<Device> = i.cfg.device_list();
    let pages = list.len().div_ceil(DEVICES_PER_PAGE).max(1);
    let page = i.device_page.min(pages - 1);
    let first = page * DEVICES_PER_PAGE;
    let rows = list.len().min(first + DEVICES_PER_PAGE) - first;
    let top = s.card(104.0 + rows as f32 * 40.0);
    s.label(top, 54.0, t.add_title, t.add_desc, R - IN - if pages > 1 { 70.0 } else { 0.0 });
    if pages > 1 {
        s.child(id::MORE, format!("{} / {pages}", page + 1), Look::Plain, rect(R - 72.0, top + 10.0, R - 10.0, top + 38.0));
    }
    s.child(id::CODE, "", Look::Edit { secret: false }, rect(L + IN, top + 60.0, R - 122.0, top + 90.0));
    s.child(id::ADD, t.add, Look::Primary, rect(R - 114.0, top + 60.0, R - IN, top + 90.0));
    for (n, d) in list.iter().enumerate().skip(first).take(DEVICES_PER_PAGE) {
        let y = top + 102.0 + (n - first) as f32 * 40.0;
        s.art.push(Art::Line(y));
        s.text(Face::Body, &d.name, rect(L + IN, y, L + 190.0, y + 40.0), Tone::Text, Align::Left);
        s.text(Face::Body, &d.addr, rect(L + 194.0, y, R - 122.0, y + 40.0), Tone::Dim, Align::Left);
        s.child(id::REMOVE + n, t.remove, Look::Plain, rect(R - 114.0, y + 6.0, R - IN, y + 34.0));
    }
    s.error(i, id::CODE..id::CODE + 1);
}

/// 지금 상태에서 서버가 하나라도 답하는지
pub fn is_offline(llm: &LlmSnapshot) -> bool {
    llm.state == LlmState::Offline
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Fonts;
    use windows::core::HSTRING;
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_TEXT_METRICS,
    };

    fn every_scene(check: impl Fn(&str, Lang, &Scene)) {
        let code = |n: usize| Device { name: format!("PC {n}"), addr: format!("10.0.0.{n}:19434"), token: "t".into() }.code();
        for lang in Lang::ALL {
            for page in [Page::Models, Page::General, Page::Alerts, Page::Devices, Page::Addresses] {
                for full in [false, true] {
                    let mut cfg = AppConfig { share: full, ..Default::default() };
                    let mut llm = LlmSnapshot::default();
                    if full {
                        cfg.devices = (1..=7).map(code).collect();
                        llm.endpoint_label = "Ollama · LM Studio · llama.cpp · vLLM".into();
                    }
                    let t = lang.text();
                    let scene = build(&Input {
                        page,
                        lang,
                        cfg: &cfg,
                        llm: &llm,
                        autostart: full,
                        sharing: full,
                        device_page: 0,
                        error: Some(if page == Page::Devices { (id::CODE, t.err_bad_code.into()) } else { (id::FIELD, t.err_bad_url.into()) }),
                        message: full.then(|| t.copied_lan.replace("\n\n", "\n")),
                    });
                    check(&format!("{lang:?} {page:?} full={full}"), lang, &scene);
                }
            }
        }
    }

    fn art_rect(a: &Art) -> D2D_RECT_F {
        match a {
            Art::Card(r) | Art::Track(r) | Art::Text(_, _, r, ..) => *r,
            Art::Line(y) => rect(L, *y, R, *y),
            Art::Dot(x, y, d, _) => rect(x - d, y - d, x + d, y + d),
        }
    }

    #[test]
    fn everything_fits_in_the_window_without_overlap() {
        every_scene(|name, _, s| {
            let rects = s.art.iter().map(art_rect).chain(s.children.iter().map(|c| c.r));
            for r in rects {
                assert!(r.left >= 0.0 && r.top >= 0.0 && r.right <= W && r.bottom <= H && r.left < r.right, "{name}: {r:?}");
            }
            for (n, a) in s.children.iter().enumerate() {
                for b in &s.children[n + 1..] {
                    let apart = a.r.right <= b.r.left || b.r.right <= a.r.left || a.r.bottom <= b.r.top || b.r.bottom <= a.r.top;
                    assert!(apart && a.id != b.id, "{name}: {a:?} / {b:?}");
                }
            }
        });
    }

    /// 어느 언어에서도 글자가 잘리지 않는지 실제 글꼴로 잰다.
    #[test]
    fn labels_are_not_cut_off_in_any_language() {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
        let size = |f: &IDWriteTextFormat, s: &str, w: f32| unsafe {
            let wide: Vec<u16> = HSTRING::from(s).as_wide().to_vec();
            let mut m = DWRITE_TEXT_METRICS::default();
            dw.CreateTextLayout(&wide, f, w, 1000.0).unwrap().GetMetrics(&mut m).unwrap();
            (m.widthIncludingTrailingWhitespace, m.height)
        };
        let bad = std::cell::RefCell::new(Vec::new());
        every_scene(|name, lang, s| {
            let fonts = Fonts::new(lang).unwrap();
            for a in &s.art {
                let Art::Text(face, text, r, ..) = a else { continue };
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let fits = match face {
                    Face::Note => size(&fonts.notice, text, w).1 <= h + 1.0,
                    Face::Heading => size(&fonts.value, text, 2000.0).0 <= w,
                    Face::Title => size(&fonts.title, text, 2000.0).0 <= w,
                    Face::Body => size(&fonts.body, text, 2000.0).0 <= w,
                    Face::Strong => size(&fonts.strong, text, 2000.0).0 <= w,
                    Face::Icon => true,
                };
                if !fits {
                    bad.borrow_mut().push(format!("{name}: {text}"));
                }
            }
            for c in &s.children {
                let spare = match c.look {
                    Look::Nav { .. } => 42.0,
                    Look::Link | Look::Menu => 38.0,
                    Look::Segment(_) => 6.0,
                    Look::Primary | Look::Plain => 12.0,
                    _ => continue,
                };
                if size(&fonts.strong, &c.text, 2000.0).0 > c.r.right - c.r.left - spare {
                    bad.borrow_mut().push(format!("{name}: [{}]", c.text));
                }
            }
        });
        let mut bad = bad.into_inner();
        bad.dedup();
        assert!(bad.is_empty(), "잘린 글자:\n{}", bad.join("\n"));
    }
}
