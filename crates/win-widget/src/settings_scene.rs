//! 설정 창의 화면 구성. 창이나 Win32 호출 없이 "무엇을 어디에 둘지"만 정한다.

use crate::draw::{glyph, rect};
use nody_pulse_core::config::AppConfig;
use nody_pulse_core::device::Device;
use nody_pulse_core::i18n::{Lang, Text};
use nody_pulse_core::model::{LlmSnapshot, LlmState, Provider};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub const W: f32 = 680.0;
pub const H: f32 = 496.0;
pub const SIDE: f32 = 176.0;
pub const L: f32 = SIDE + 24.0;
pub const R: f32 = W - 24.0;
/// 상자 안 여백. 줄 오른쪽의 컨트롤은 모두 `R - IN`에서 끝난다.
pub const IN: f32 = 16.0;
/// 상자와 상자 사이
const GAP: f32 = 12.0;
const ROW: f32 = 50.0;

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

/// 한 번에 보이는 장비 수. 복사 안내가 떠 있는 동안에는 자리가 줄어든다.
pub fn devices_per_page(noted: bool) -> usize {
    if noted { 1 } else { 3 }
}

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
    Accent,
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
    /// 안내 문구를 담는 옅은 색 상자
    Callout(D2D_RECT_F),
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
    /// 연결 코드를 복사한 결과. 제목과 설명이다.
    pub message: Option<(String, String)>,
    /// 여러 줄 설명을 주어진 너비에 맞춰 줄을 나눈 글자와 그 높이
    pub wrap_note: &'a dyn Fn(&str, f32) -> (String, f32),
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
        let y = 16.0 + n as f32 * 40.0;
        s.child(id::NAV + n, name, Look::Nav { icon, on }, rect(8.0, y, SIDE - 8.0, y + 36.0));
    }
    let mut title_left = L;
    if i.page == Page::Addresses {
        s.child(id::BACK, t.nav_models, Look::Back, rect(L - 6.0, 19.0, L + 22.0, 47.0));
        title_left = L + 30.0;
    }
    s.text(Face::Heading, page_name(i.page, t).0, rect(title_left, 18.0, R, 48.0), Tone::Text, Align::Left);
    s.y = 60.0;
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

    /// `body`가 채운 만큼의 둥근 상자를 깐다.
    fn card(&mut self, body: impl FnOnce(&mut Self)) {
        let (at, top) = (self.art.len(), self.y);
        self.art.push(Art::Card(rect(L, top, R, top)));
        body(self);
        self.art[at] = Art::Card(rect(L, top, R, self.y));
        self.y += GAP;
    }

    fn line(&mut self) {
        self.art.push(Art::Line(self.y));
    }

    /// 여러 줄 설명을 적고 그 아래로 내려간다.
    fn note(&mut self, i: &Input, text: &str, left: f32, right: f32, tone: Tone) {
        let (text, h) = (i.wrap_note)(text, right - left);
        let h = h.ceil();
        self.text(Face::Note, text, rect(left, self.y, right, self.y + h), tone, Align::Left);
        self.y += h;
    }

    /// 상자 안 한 줄의 제목과 설명. 오른쪽 `control`만큼은 비워 두고, 줄의 세로 가운데를 돌려준다.
    fn row(&mut self, i: &Input, title: &str, desc: &str, control: f32) -> f32 {
        let (top, right) = (self.y, R - IN - if control > 0.0 { control + 12.0 } else { 0.0 });
        if desc.is_empty() {
            self.y += ROW;
            self.text(Face::Body, title, rect(L + IN, top, right, self.y), Tone::Text, Align::Left);
        } else {
            self.text(Face::Body, title, rect(L + IN, top + 11.0, right, top + 31.0), Tone::Text, Align::Left);
            self.y += 32.0;
            self.note(i, desc, L + IN, right, Tone::Dim);
            self.y += 12.0;
        }
        (top + self.y) / 2.0
    }

    fn toggle(&mut self, i: &Input, id: usize, title: &str, desc: &str, on: bool) {
        let y = self.row(i, title, desc, 46.0);
        self.child(id, title, Look::Toggle(on), rect(R - IN - 46.0, y - 14.0, R - IN, y + 14.0));
    }

    fn segments(&mut self, i: &Input, id: usize, title: &str, width: f32, names: &[String], on: Option<usize>) {
        let all = width * names.len() as f32 + 4.0;
        let y = self.row(i, title, "", all);
        let left = R - IN - all;
        self.art.push(Art::Track(rect(left, y - 16.0, R - IN, y + 16.0)));
        for (n, name) in names.iter().enumerate() {
            let x = left + 2.0 + width * n as f32;
            self.child(id + n, name, Look::Segment(on == Some(n)), rect(x, y - 14.0, x + width, y + 14.0));
        }
    }

    fn stepper(&mut self, i: &Input, id: usize, title: &str, value: String) {
        let y = self.row(i, title, "", 124.0);
        let (top, bottom, left) = (y - 15.0, y + 15.0, R - IN - 124.0);
        self.child(id, format!("{title} −"), Look::Step, rect(left, top, left + 32.0, bottom));
        self.text(Face::Strong, value, rect(left + 34.0, top, left + 90.0, bottom), Tone::Text, Align::Center);
        self.child(id + 1, format!("{title} +"), Look::Step, rect(left + 92.0, top, R - IN, bottom));
    }

    /// 줄 오른쪽 끝에 놓는 버튼
    fn button(&mut self, id: usize, text: impl Into<String>, look: Look, width: f32, middle: f32) {
        self.child(id, text, look, rect(R - IN - width, middle - 15.0, R - IN, middle + 15.0));
    }
}

fn models(s: &mut Scene, i: &Input, t: &Text) {
    let servers: Vec<&str> = i.llm.servers().split(" · ").collect();
    let online = |p: Provider| servers.contains(&p.label());
    let ready = Provider::ALL.into_iter().any(online);

    // 처음 보는 사람이 지금 할 일이 있는지 바로 알 수 있게 맨 위에 적는다.
    s.card(|s| {
        let top = s.y;
        let left = L + 64.0;
        let (title, body) = if ready { (t.ready_title, t.ready_body) } else { (t.none_title, t.none_body) };
        let icon = if ready { glyph::CHECK } else { glyph::CHIP };
        s.text(Face::Title, title, rect(left, top + 13.0, R - IN, top + 35.0), Tone::Text, Align::Left);
        s.y += 37.0;
        s.note(i, body, left, R - IN, Tone::Sub);
        let middle = (top + s.y + 14.0) / 2.0;
        s.art.push(Art::Dot(L + 34.0, middle, 16.0, if ready { Tone::Good } else { Tone::Dim }));
        s.text(Face::Icon, icon, rect(L + 18.0, middle - 16.0, L + 50.0, middle + 16.0), Tone::White, Align::Center);
        if !ready {
            s.y += 10.0;
            s.child(id::START, t.start_ollama, Look::Primary, rect(left, s.y, left + 140.0, s.y + 30.0));
            s.child(id::GET, t.get_ollama, Look::Plain, rect(left + 148.0, s.y, left + 288.0, s.y + 30.0));
            s.y += 30.0;
        }
        s.y += 14.0;
    });

    // 널리 쓰는 두 서버는 늘 보여 주고, 나머지는 켜져 있을 때만 보여 준다.
    s.card(|s| {
        let shown = Provider::ALL.into_iter().filter(|p| matches!(p, Provider::Ollama | Provider::LmStudio) || online(*p));
        for (n, p) in shown.enumerate() {
            if n > 0 {
                s.line();
            }
            let (y, on) = (s.y, online(p));
            s.y += 42.0;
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
    });

    s.card(|s| {
        s.toggle(i, id::SWAP, t.chk_swap, t.swap_desc, i.cfg.auto_swap_unload);
        s.line();
        s.child(id::ADDRESSES, t.addresses, Look::Link, rect(L + 4.0, s.y + 3.0, R - 4.0, s.y + 43.0));
        s.y += 46.0;
    });
}

fn addresses(s: &mut Scene, i: &Input, t: &Text) {
    s.note(i, t.addresses_desc, L, R, Tone::Dim);
    s.y += GAP;
    s.card(|s| {
        for n in 0..FIELDS {
            if n > 0 {
                s.line();
            }
            let name = ["Ollama", "LM Studio", "llama.cpp", "vLLM", t.lm_token][n];
            let y = s.row(i, name, "", 260.0);
            s.child(id::FIELD + n, field(i.cfg, n), Look::Edit { secret: n == TOKEN_FIELD }, rect(R - IN - 260.0, y - 15.0, R - IN, y + 15.0));
        }
        error(s, i, id::FIELD..id::FIELD + FIELDS);
    });
}

/// 입력칸 아래에 잘못된 까닭을 적는다.
fn error(s: &mut Scene, i: &Input, ids: std::ops::Range<usize>) {
    if let Some((_, why)) = i.error.as_ref().filter(|(at, _)| ids.contains(at)) {
        s.note(i, why, L + IN, R - IN, Tone::Danger);
        s.y += 12.0;
    }
}

fn general(s: &mut Scene, i: &Input, t: &Text) {
    s.card(|s| {
        let names = [t.auto, t.theme_light, t.theme_dark].map(String::from);
        s.segments(i, id::THEME, t.theme_label, 80.0, &names, THEMES.iter().position(|k| *k == i.cfg.theme));
        s.line();
        let y = s.row(i, t.language_label, "", 200.0);
        let chosen = Lang::ALL.into_iter().find(|l| l.code().eq_ignore_ascii_case(&i.cfg.language));
        s.button(id::LANGUAGE, chosen.map_or(t.lang_auto, Lang::native_name), Look::Menu, 200.0, y);
        s.line();
        let names = SIZES.map(|v| if v == 0.0 { t.auto.to_string() } else { format!("{:.0}%", v * 100.0) });
        s.segments(i, id::SIZE, t.size_label, 56.0, &names, SIZES.iter().position(|v| *v == i.cfg.ui_scale));
    });
    s.card(|s| {
        s.toggle(i, id::AUTOSTART, t.autostart_win, "", i.autostart);
        s.line();
        s.toggle(i, id::UPDATES, t.chk_updates, t.updates_desc, i.cfg.check_updates);
    });
    s.card(|s| {
        let y = s.row(i, &format!("{}  {}", t.version, env!("CARGO_PKG_VERSION")), "", 180.0);
        s.button(id::CHECK_UPDATE, t.check_updates, Look::Plain, 180.0, y);
    });
}

fn alerts(s: &mut Scene, i: &Input, t: &Text) {
    s.card(|s| s.toggle(i, id::ALERTS, t.alerts_title, t.alerts_desc, i.cfg.alerts));
    if i.cfg.alerts {
        s.card(|s| {
            s.stepper(i, id::TEMP_DOWN, t.gpu_temp, format!("{}°C", i.cfg.gpu_temp_alert_c));
            s.line();
            s.stepper(i, id::VRAM_DOWN, t.vram_usage, format!("{}%", i.cfg.vram_alert_pct));
        });
    }
}

fn devices(s: &mut Scene, i: &Input, t: &Text) {
    let list: Vec<Device> = i.cfg.device_list();
    // 이미 쓰고 있는 사람에게는 선택 사항이라는 안내가 필요 없다.
    if list.is_empty() && !i.cfg.share {
        s.note(i, t.devices_optional, L, R, Tone::Dim);
        s.y += GAP;
    }

    let message = i.message.as_ref().filter(|_| i.cfg.share);
    s.card(|s| {
        s.toggle(i, id::SHARE, t.share_title, t.share_desc, i.cfg.share);
        if i.sharing {
            s.child(id::COPY, t.copy_code_btn, Look::Plain, rect(L + IN, s.y, L + IN + 190.0, s.y + 30.0));
            s.y += 42.0;
        }
        if let Some((title, body)) = message {
            let (at, top) = (s.art.len(), s.y);
            let (left, right) = (L + IN + 12.0, R - IN - 12.0);
            s.art.push(Art::Callout(rect(L + IN, top, R - IN, top)));
            s.text(Face::Strong, title, rect(left, top + 9.0, right, top + 29.0), Tone::Accent, Align::Left);
            s.y += 31.0;
            s.note(i, body, left, right, Tone::Text);
            s.y += 11.0;
            s.art[at] = Art::Callout(rect(L + IN, top, R - IN, s.y));
            s.y += 14.0;
        }
    });

    let per_page = devices_per_page(message.is_some());
    let pages = list.len().div_ceil(per_page).max(1);
    let page = i.device_page.min(pages - 1);
    s.card(|s| {
        let y = s.row(i, t.add_title, t.add_desc, if pages > 1 { 64.0 } else { 0.0 });
        if pages > 1 {
            s.button(id::MORE, format!("{} / {pages}", page + 1), Look::Plain, 64.0, y);
        }
        s.child(id::CODE, "", Look::Edit { secret: false }, rect(L + IN, s.y - 2.0, R - IN - 104.0, s.y + 28.0));
        s.button(id::ADD, t.add, Look::Primary, 96.0, s.y + 13.0);
        s.y += 40.0;
        error(s, i, id::CODE..id::CODE + 1);
        for (n, d) in list.iter().enumerate().skip(page * per_page).take(per_page) {
            let y = s.y;
            s.line();
            s.y += 42.0;
            s.text(Face::Body, &d.name, rect(L + IN, y, L + 170.0, s.y), Tone::Text, Align::Left);
            s.text(Face::Body, &d.addr, rect(L + 178.0, y, R - IN - 104.0, s.y), Tone::Dim, Align::Left);
            s.button(id::REMOVE + n, t.remove, Look::Plain, 96.0, y + 21.0);
        }
    });
}

/// 지금 상태에서 서버가 하나라도 답하는지
pub fn is_offline(llm: &LlmSnapshot) -> bool {
    llm.state == LlmState::Offline
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Fonts;

    /// 화면에서 만날 수 있는 상태들
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum State {
        Empty,
        /// 서버 네 개, 장비 일곱 대, 입력 오류
        FullWithError,
        /// 연결 코드를 막 복사했을 때
        FullWithMessage,
    }

    const PAGES: [Page; 5] = [Page::Models, Page::General, Page::Alerts, Page::Devices, Page::Addresses];

    fn every_scene(mut check: impl FnMut(&str, Page, State, &Fonts, &Scene)) {
        let code = |n: usize| Device { name: format!("PC {n}"), addr: format!("10.0.0.{n}:19434"), token: "t".into() }.code();
        for lang in Lang::ALL {
            let fonts = Fonts::new(lang).unwrap();
            let t = lang.text();
            for page in PAGES {
                for (state, message) in [
                    (State::Empty, None),
                    (State::FullWithError, None),
                    (State::FullWithMessage, Some(t.copied_lan)),
                    (State::FullWithMessage, Some(t.copied_tailscale)),
                ] {
                    let full = state != State::Empty;
                    let mut cfg = AppConfig { share: full, ..Default::default() };
                    let mut llm = LlmSnapshot::default();
                    if full {
                        cfg.devices = (1..=7).map(code).collect();
                        llm.endpoint_label = "Ollama · LM Studio · llama.cpp · vLLM".into();
                    }
                    let wrong = if page == Page::Devices { (id::CODE, t.err_bad_code) } else { (id::FIELD, t.err_bad_url) };
                    let scene = build(&Input {
                        page,
                        lang,
                        cfg: &cfg,
                        llm: &llm,
                        autostart: full,
                        sharing: full,
                        device_page: 0,
                        error: (state == State::FullWithError).then(|| (wrong.0, wrong.1.into())),
                        message: message.map(|m| (t.code_copied_title.into(), m.replace("\n\n", "\n"))),
                        wrap_note: &|s, w| fonts.note(s, w),
                    });
                    check(&format!("{lang:?} {page:?} {state:?}"), page, state, &fonts, &scene);
                }
            }
        }
    }

    fn art_rect(a: &Art) -> D2D_RECT_F {
        match a {
            Art::Card(r) | Art::Track(r) | Art::Callout(r) | Art::Text(_, _, r, ..) => *r,
            Art::Line(y) => rect(L, *y, R, *y),
            Art::Dot(x, y, d, _) => rect(x - d, y - d, x + d, y + d),
        }
    }

    fn apart(a: &D2D_RECT_F, b: &D2D_RECT_F) -> bool {
        a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top
    }

    /// REG-005: 컨트롤과 글자가 서로 겹치거나 창을 벗어나지 않아야 한다.
    #[test]
    fn everything_fits_in_the_window_without_overlap() {
        every_scene(|name, _, _, _, s| {
            for r in s.art.iter().map(art_rect).chain(s.children.iter().map(|c| c.r)) {
                assert!(r.left >= 0.0 && r.top >= 0.0 && r.right <= W && r.bottom <= H && r.left < r.right, "{name}: {r:?}");
            }
            let texts: Vec<_> = s.art.iter().filter(|a| matches!(a, Art::Text(..))).collect();
            for (n, a) in s.children.iter().enumerate() {
                for b in &s.children[n + 1..] {
                    assert!(apart(&a.r, &b.r) && a.id != b.id, "{name}: {a:?} / {b:?}");
                }
                for b in &texts {
                    assert!(apart(&a.r, &art_rect(b)), "{name}: {a:?} / {b:?}");
                }
            }
            for (n, a) in texts.iter().enumerate() {
                for b in &texts[n + 1..] {
                    assert!(apart(&art_rect(a), &art_rect(b)), "{name}: {a:?} / {b:?}");
                }
            }
        });
    }

    /// REG-006: 줄 오른쪽 컨트롤은 모두 같은 선에서 끝나야 한다.
    #[test]
    fn right_controls_share_one_edge() {
        every_scene(|name, _, _, _, s| {
            // 오른쪽 절반에서 시작하거나 그 줄의 마지막인 컨트롤만 본다.
            for c in s.children.iter().filter(|c| c.r.left >= SIDE) {
                let last = !s.children.iter().any(|o| o.r.left > c.r.left && o.r.top < c.r.bottom && c.r.top < o.r.bottom);
                let free = matches!(c.look, Look::Link | Look::Back) || [id::GET, id::COPY].contains(&c.id);
                if !last || free {
                    continue;
                }
                let edge = match c.look {
                    Look::Segment(_) => c.r.right + 2.0, // 바탕이 2px 더 넓다
                    _ => c.r.right,
                };
                assert_eq!(edge, R - IN, "{name}: {c:?}");
            }
            for a in &s.art {
                if let Art::Track(r) | Art::Callout(r) = a {
                    assert_eq!(r.right, R - IN, "{name}: {a:?}");
                }
            }
        });
    }

    /// REG-006: 창이 다시 커져 아래가 텅 비지 않게 한다.
    #[test]
    fn window_has_no_dead_space_at_the_bottom() {
        const { assert!(H <= 504.0) };
        let mut lowest = std::collections::HashMap::new();
        every_scene(|name, page, state, _, s| {
            let bottom = s.art.iter().filter(|a| matches!(a, Art::Card(_))).map(|a| art_rect(a).bottom).fold(0.0, f32::max);
            assert!(H - bottom >= 12.0, "{name}: 아래 여백이 {}뿐", H - bottom);
            let share = bottom / H;
            // 알림은 항목이 셋뿐이고, 함께 볼 장비는 쓰기 전에 채울 내용이 없다.
            let least = match (page, state) {
                (Page::Alerts, _) => 0.45,
                (Page::Devices, State::Empty) => 0.5,
                _ => 0.66,
            };
            assert!(share >= least, "{name}: 창의 {:.0}%만 채움", share * 100.0);
            let e = lowest.entry(format!("{page:?} {state:?}")).or_insert((1.0f32, 0.0f32));
            *e = (e.0.min(share), e.1.max(share));
        });
        println!("{lowest:#?}");
    }

    /// REG-005: 어느 언어에서도 글자가 잘리지 않는지 실제 글꼴로 잰다.
    #[test]
    fn labels_are_not_cut_off_in_any_language() {
        let mut bad = Vec::new();
        every_scene(|name, _, _, f, s| {
            for a in &s.art {
                let Art::Text(face, text, r, ..) = a else { continue };
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let fits = match face {
                    Face::Note => f.measure(&f.notice, text, w).1 <= h + 1.0,
                    Face::Heading => f.width(&f.heading, text) <= w,
                    Face::Title => f.width(&f.title, text) <= w,
                    Face::Body => f.width(&f.body, text) <= w,
                    Face::Strong => f.width(&f.strong, text) <= w,
                    Face::Icon => true,
                };
                if !fits {
                    bad.push(format!("{name}: {text}"));
                }
            }
            for c in &s.children {
                let spare = match c.look {
                    Look::Nav { .. } => 36.0,
                    Look::Link | Look::Menu => 38.0,
                    Look::Segment(_) => 6.0,
                    Look::Primary | Look::Plain => 12.0,
                    _ => continue,
                };
                if f.width(&f.strong, &c.text) > c.r.right - c.r.left - spare {
                    bad.push(format!("{name}: [{}]", c.text));
                }
            }
        });
        bad.dedup();
        assert!(bad.is_empty(), "잘린 글자:\n{}", bad.join("\n"));
    }

    /// REG-011: 띄어 쓰는 언어에서 낱말 중간을 끊어 "요."만 다음 줄에 남기지 않아야 한다.
    #[test]
    fn notes_wrap_between_words() {
        let mut bad = Vec::new();
        every_scene(|name, _, _, f, s| {
            if ["Ja", "ZhCn", "ZhTw"].iter().any(|l| name.starts_with(l)) {
                return;
            }
            for a in &s.art {
                let Art::Text(Face::Note, text, r, ..) = a else { continue };
                let lines = f.lines(&f.notice, text, r.right - r.left);
                let split = |w: &[String]| {
                    let (end, start) = (w[0].chars().next_back(), w[1].chars().next());
                    end.is_some_and(char::is_alphanumeric) && start.is_some_and(char::is_alphanumeric)
                };
                if lines.windows(2).any(split) {
                    bad.push(format!("{name}: {lines:?}"));
                }
            }
        });
        bad.dedup();
        assert!(bad.is_empty(), "낱말 중간에서 바뀐 줄:\n{}", bad.join("\n"));
    }
}
