//! 위젯과 설정 창이 함께 쓰는 색, 글꼴, 아이콘과 그리기 도구.

use nody_pulse_core::i18n::Lang;
use std::borrow::Cow;
use windows::core::HSTRING;
use windows::Win32::Foundation::BOOL;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1RenderTarget, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_LINE_SPACING_METHOD_UNIFORM,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};

pub const LEFT: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_LEADING;
pub const CENTER: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_CENTER;
pub const RIGHT: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_TRAILING;

/// 화면 모드별 색 (0xRRGGBB). 글자로 쓰는 색은 놓이는 바탕마다 명도 대비 4.5:1을 넘긴다.
/// macOS의 `Palette`(Views.swift)와 같은 값을 쓴다.
pub struct Palette {
    pub bg: u32,
    pub card: u32,
    /// 상자를 두르는 1px 테두리
    pub card_edge: u32,
    pub track: u32,
    /// 줄과 줄 사이
    pub divider: u32,
    pub text: u32,
    pub sub: u32,
    pub dim: u32,
    pub fill: u32,
    pub fill_hover: u32,
    pub thumb: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_soft: u32,
    pub accent_text: u32,
    pub good: u32,
    pub wait: u32,
    pub danger: u32,
    /// 창 바깥 테두리
    pub edge: u32,
    pub switch_off: u32,
    pub cpu: u32,
    pub ram: u32,
    pub gpu: u32,
    /// 그래프 아래를 채우는 농도
    pub area: f32,
}

pub const LIGHT: Palette = Palette {
    bg: 0xF4F5F7,
    card: 0xFFFFFF,
    card_edge: 0xE5E8EC,
    track: 0xEBEEF2,
    divider: 0xE6E9EE,
    text: 0x191F28,
    sub: 0x4E5968,
    dim: 0x5E6876,
    fill: 0xF0F2F5,
    fill_hover: 0xE3E7ED,
    thumb: 0xFFFFFF,
    accent: 0x0064FF,
    accent_hover: 0x0052CC,
    accent_soft: 0xEBF3FF,
    accent_text: 0x0052CC,
    good: 0x22B55A,
    wait: 0xF59E0B,
    danger: 0xD32929,
    edge: 0xD5DAE1,
    switch_off: 0xD1D6DD,
    cpu: 0x007AFF,
    ram: 0x22B55A,
    gpu: 0x8B5CF6,
    area: 0.18,
};

pub const DARK: Palette = Palette {
    bg: 0x131417,
    card: 0x1E2025,
    card_edge: 0x2C2F37,
    track: 0x181A1F,
    divider: 0x292C34,
    text: 0xF4F5F7,
    sub: 0xB0B8C4,
    dim: 0x939CA9,
    fill: 0x2A2D35,
    fill_hover: 0x363A45,
    thumb: 0x3A3E4A,
    accent: 0x0066F5,
    accent_hover: 0x1A6CF0,
    accent_soft: 0x172B4D,
    accent_text: 0x7AB8FF,
    good: 0x30D158,
    wait: 0xFF9F0A,
    danger: 0xFF6B6B,
    edge: 0x343842,
    switch_off: 0x4A4F5C,
    cpu: 0x3B9AFF,
    ram: 0x30D158,
    gpu: 0xB57BFF,
    area: 0.22,
};

/// Segoe MDL2 Assets(Windows 10)와 Segoe Fluent Icons(11)에서 번호가 같은 글리프
pub mod glyph {
    pub const SETTINGS: &str = "\u{E713}";
    pub const SHRINK: &str = "\u{E73F}";
    pub const EXPAND: &str = "\u{E740}";
    pub const PIN: &str = "\u{E718}";
    pub const PINNED: &str = "\u{E840}";
    pub const HIDE: &str = "\u{E921}";
    pub const CLOSE: &str = "\u{E711}";
    pub const RIGHT: &str = "\u{E76C}";
    pub const BACK: &str = "\u{E72B}";
    pub const CHIP: &str = "\u{E950}";
    pub const BELL: &str = "\u{EA8F}";
    pub const DEVICES: &str = "\u{E772}";
    pub const CHECK: &str = "\u{E73E}";
    pub const DOWN: &str = "\u{E70D}";
}

/// 언어마다 또렷한 순서로 적은 화면 글꼴. 앞에서부터 설치된 것을 쓴다.
/// 한 글꼴로 한글과 영문을 함께 그려야 두 글자의 기준선이 어긋나지 않는다.
fn ui_fonts(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Ko => &["Pretendard", "SUIT", "Malgun Gothic"],
        Lang::Ja => &["Yu Gothic UI", "Meiryo UI"],
        Lang::ZhCn => &["Microsoft YaHei UI"],
        Lang::ZhTw => &["Microsoft JhengHei UI"],
        Lang::En | Lang::Es | Lang::De | Lang::Fr => &["Segoe UI Variable Text", "Segoe UI"],
    }
}

/// 줄이 넘칠 때 띄어쓰기 자리에서만 줄을 바꾼다. 한 낱말이 칸보다 길면 그대로 두어 그릴 때 나뉘게 한다.
fn keep_words(s: &str, fits: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(s.len());
    for (n, paragraph) in s.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let mut line = out.len();
        for word in paragraph.split(' ') {
            let end = out.len();
            if end > line {
                out.push(' ');
            }
            out.push_str(word);
            if end > line && !fits(&out[line..]) {
                out.replace_range(end..end + 1, "\n");
                line = end + 1;
            }
        }
    }
    out
}

pub struct Fonts {
    dw: IDWriteFactory,
    /// 고른 화면 글꼴 이름. GDI로 그리는 입력칸도 같은 글꼴을 쓴다.
    pub ui: &'static str,
    /// 설정 화면 제목
    pub heading: IDWriteTextFormat,
    /// 측정값
    pub value: IDWriteTextFormat,
    pub compact_value: IDWriteTextFormat,
    pub title: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub strong: IDWriteTextFormat,
    pub small: IDWriteTextFormat,
    pub tiny: IDWriteTextFormat,
    /// 여러 줄로 이어지는 안내 문구
    pub notice: IDWriteTextFormat,
    pub icon: IDWriteTextFormat,
    /// DirectWrite는 한글을 음절마다 끊으므로 한국어는 줄 바꿀 자리를 직접 정한다.
    by_word: bool,
}

const NOTICE_SIZE: f32 = 12.0;
pub const NOTICE_LINE: f32 = 16.5;

impl Fonts {
    pub fn new(lang: Lang) -> windows::core::Result<Self> {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let mut installed = None;
        unsafe { dw.GetSystemFontCollection(&mut installed, false)? };
        let pick = |names: &'static [&'static str]| {
            let found = names.iter().find(|n| installed.as_ref().is_some_and(|c| has_family(c, n)));
            // 모두 없으면 DirectWrite가 비슷한 글꼴로 대신 그린다.
            found.or(names.last()).copied().unwrap_or("Segoe UI")
        };
        let ui = pick(ui_fonts(lang));
        let number = pick(&["Segoe UI Variable Display", "Segoe UI"]);
        let icons = pick(&["Segoe Fluent Icons", "Segoe MDL2 Assets"]);
        let locale = HSTRING::from(lang.locale_tag());
        let make = |font: &str, size, weight| make_format(&dw, font, &locale, size, weight);
        let (normal, semi, bold) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_WEIGHT_BOLD);
        Ok(Self {
            ui,
            heading: make(ui, 20.0, bold)?,
            value: make(number, 27.0, bold)?,
            compact_value: make(number, 16.0, bold)?,
            title: make(ui, 14.0, semi)?,
            body: make(ui, 13.0, normal)?,
            strong: make(ui, 13.0, semi)?,
            small: make(ui, 11.5, normal)?,
            tiny: make(ui, 10.5, semi)?,
            notice: {
                let fmt = make(ui, NOTICE_SIZE, normal)?;
                unsafe {
                    fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                    fmt.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, NOTICE_LINE, NOTICE_LINE * 0.78)?;
                }
                fmt
            },
            icon: make(icons, 12.0, normal)?,
            by_word: lang == Lang::Ko,
            dw,
        })
    }

    /// `width` 안에 그렸을 때 차지하는 (너비, 높이)
    pub fn measure(&self, font: &IDWriteTextFormat, s: &str, width: f32) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        with_utf16(s, |wide| unsafe {
            if let Ok(layout) = self.dw.CreateTextLayout(wide, font, width, 1000.0) {
                let _ = layout.GetMetrics(&mut m);
            }
        });
        (m.widthIncludingTrailingWhitespace, m.height)
    }

    /// 여러 줄 안내를 `width`에 맞춰 줄을 나눈 글자
    pub fn wrap_note<'a>(&self, s: &'a str, width: f32) -> Cow<'a, str> {
        let fits = |line: &str| self.width(&self.notice, line) <= width;
        if !self.by_word || fits(s) {
            return Cow::Borrowed(s);
        }
        Cow::Owned(keep_words(s, fits))
    }

    /// 여러 줄 안내를 `width`에 맞춰 줄을 나눈 글자와 그 높이
    pub fn note(&self, s: &str, width: f32) -> (String, f32) {
        let s = self.wrap_note(s, width).into_owned();
        let height = self.measure(&self.notice, &s, width).1;
        (s, height)
    }

    /// `width` 안에 그렸을 때 줄마다 담기는 글자
    #[cfg(test)]
    pub fn lines(&self, font: &IDWriteTextFormat, s: &str, width: f32) -> Vec<String> {
        use windows::Win32::Graphics::DirectWrite::DWRITE_LINE_METRICS;
        let wide: Vec<u16> = s.encode_utf16().collect();
        let (mut lines, mut count) = ([DWRITE_LINE_METRICS::default(); 32], 0);
        unsafe {
            let layout = self.dw.CreateTextLayout(&wide, font, width, 1000.0).unwrap();
            layout.GetLineMetrics(Some(&mut lines), &mut count).unwrap();
        }
        let mut at = 0;
        lines[..count as usize]
            .iter()
            .map(|l| {
                let from = at;
                at += l.length as usize;
                String::from_utf16_lossy(&wide[from..at])
            })
            .collect()
    }

    /// 한 줄로 그렸을 때의 너비
    pub fn width(&self, font: &IDWriteTextFormat, s: &str) -> f32 {
        self.measure(font, s, 4000.0).0
    }
}

fn has_family(fonts: &IDWriteFontCollection, name: &str) -> bool {
    let (mut index, mut exists) = (0, BOOL(0));
    unsafe { fonts.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists).is_ok() && exists.as_bool() }
}

/// 화면에 그리는 글자는 대부분 짧아서 힙에 담지 않고 바로 넘긴다.
fn with_utf16<R>(s: &str, f: impl FnOnce(&[u16]) -> R) -> R {
    let mut buf = [0u16; 128];
    let mut len = 0;
    for unit in s.encode_utf16() {
        if len == buf.len() {
            return f(&s.encode_utf16().collect::<Vec<_>>());
        }
        buf[len] = unit;
        len += 1;
    }
    f(&buf[..len])
}

fn make_format(
    dw: &IDWriteFactory,
    font: &str,
    locale: &HSTRING,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fmt = dw.CreateTextFormat(&HSTRING::from(font), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, locale)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        // 칸보다 긴 글자는 잘라 내지 않고 말줄임표로 끝낸다.
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        fmt.SetTrimming(&trim, &dw.CreateEllipsisTrimmingSign(&fmt)?)?;
        Ok(fmt)
    }
}

pub fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a }
}

pub fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right, bottom }
}

pub fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

/// 한 번 그리는 동안 쓰는 도구. 위젯과 설정 창이 함께 쓴다.
pub struct Canvas<'a> {
    pub rt: &'a ID2D1RenderTarget,
    pub brush: &'a ID2D1SolidColorBrush,
    pub fonts: &'a Fonts,
    pub p: &'static Palette,
}

impl Canvas<'_> {
    pub unsafe fn paint_with(&self, rgb: u32, a: f32) -> &ID2D1SolidColorBrush {
        self.brush.SetColor(&color(rgb, a));
        self.brush
    }

    pub unsafe fn round(&self, r: D2D_RECT_F, radius: f32, rgb: u32) {
        let shape = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        self.rt.FillRoundedRectangle(&shape, self.paint_with(rgb, 1.0));
    }

    pub unsafe fn outline(&self, r: D2D_RECT_F, radius: f32, rgb: u32, width: f32) {
        let shape = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        self.rt.DrawRoundedRectangle(&shape, self.paint_with(rgb, 1.0), width, None);
    }

    pub unsafe fn text(&self, font: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, rgb: u32, align: DWRITE_TEXT_ALIGNMENT) {
        let _ = font.SetTextAlignment(align);
        let brush = self.paint_with(rgb, 1.0);
        with_utf16(s, |wide| self.rt.DrawText(wide, font, &r, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL));
    }

    /// 1px 테두리를 두른 상자
    pub unsafe fn card(&self, r: D2D_RECT_F, radius: f32, rgb: u32) {
        self.round(r, radius, rgb);
        self.outline(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), radius - 0.5, self.p.card_edge, 1.0);
    }

    /// 가로로 긋는 1px 구분선
    pub unsafe fn line(&self, left: f32, right: f32, y: f32) {
        self.rt.FillRectangle(&rect(left, y, right, y + 1.0), self.paint_with(self.p.divider, 1.0));
    }

    pub unsafe fn dot(&self, x: f32, y: f32, radius: f32, rgb: u32) {
        self.glow(x, y, radius, rgb, 1.0);
    }

    pub unsafe fn glow(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: radius, radiusY: radius };
        self.rt.FillEllipse(&e, self.paint_with(rgb, alpha));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 글자색과 바탕의 명도 대비가 WCAG AA(4.5:1)를 넘는지 확인한다.
    #[test]
    fn text_colors_meet_contrast() {
        let lum = |c: u32| {
            let f = |s: u32| {
                let v = ((c >> s) & 0xFF) as f64 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
        };
        let ratio = |a: u32, b: u32| {
            let (a, b) = (lum(a), lum(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for (name, p) in [("light", &LIGHT), ("dark", &DARK)] {
            for (what, fg, bg) in [
                ("text on bg", p.text, p.bg), ("text on card", p.text, p.card), ("text on track", p.text, p.track),
                ("text on fill", p.text, p.fill), ("text on fill_hover", p.text, p.fill_hover),
                ("selected tab", p.text, p.thumb), ("text on callout", p.text, p.accent_soft),
                ("sub on bg", p.sub, p.bg), ("sub on card", p.sub, p.card), ("tab", p.sub, p.track),
                ("sub on fill", p.sub, p.fill), ("sub on fill_hover", p.sub, p.fill_hover), ("sub on callout", p.sub, p.accent_soft),
                ("dim on bg", p.dim, p.bg), ("dim on card", p.dim, p.card), ("dim on fill", p.dim, p.fill),
                ("selected nav", p.accent_text, p.accent_soft), ("clean pill", p.accent_text, p.fill),
                ("hovered clean pill", p.accent_text, p.fill_hover), ("back", p.accent_text, p.bg),
                ("danger on card", p.danger, p.card), ("danger on bg", p.danger, p.bg),
                ("button", 0xFFFFFF, p.accent), ("hovered button", 0xFFFFFF, p.accent_hover),
                ("tooltip", p.card, p.text),
            ] {
                let r = ratio(fg, bg);
                assert!(r >= 4.5, "{name} {what}: {r:.2}");
            }
        }
    }

    /// 짧은 글자와 긴 글자, 두 칸을 차지하는 글자가 모두 그대로 넘어가야 한다.
    #[test]
    fn utf16_buffer_keeps_every_character() {
        for s in ["", "GPU 91°C", &"가".repeat(128), &"가".repeat(129), &"a😀".repeat(50)] {
            assert_eq!(with_utf16(s, String::from_utf16_lossy), s);
        }
    }

    #[test]
    fn lines_break_only_at_spaces() {
        let wrap = |s: &str| keep_words(s, |line| line.chars().count() <= 6);
        assert_eq!(wrap("붙여 넣으세요."), "붙여\n넣으세요.");
        assert_eq!(wrap("가 나 다 라 마"), "가 나 다\n라 마");
        assert_eq!(wrap("가 나\n\n다"), "가 나\n\n다");
        assert_eq!(wrap("아주아주긴낱말입니다 끝"), "아주아주긴낱말입니다\n끝");
        assert_eq!(wrap(""), "");
    }

    #[test]
    fn picks_an_installed_font_for_every_language() {
        for lang in Lang::ALL {
            let fonts = Fonts::new(lang).unwrap();
            println!("{lang:?}: {}", fonts.ui);
            assert!(ui_fonts(lang).contains(&fonts.ui));
            assert!(fonts.width(&fonts.value, "100%") > fonts.width(&fonts.compact_value, "100%"));
        }
    }
}
