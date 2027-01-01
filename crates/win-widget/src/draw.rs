//! 위젯과 설정 창이 함께 쓰는 색, 글꼴, 아이콘과 그리기 도구.

use nody_pulse_core::i18n::Lang;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1RenderTarget, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};

pub const LEFT: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_LEADING;
pub const CENTER: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_CENTER;
pub const RIGHT: DWRITE_TEXT_ALIGNMENT = DWRITE_TEXT_ALIGNMENT_TRAILING;

/// 화면 모드별 색 (0xRRGGBB). 애플 시스템 색을 바탕으로 글자 대비만 맞췄다.
pub struct Palette {
    pub bg: u32,
    pub card: u32,
    pub text: u32,
    pub sub: u32,
    pub dim: u32,
    pub track: u32,
    pub thumb: u32,
    pub fill: u32,
    pub fill_hover: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_soft: u32,
    pub accent_text: u32,
    pub danger: u32,
    pub good: u32,
    pub wait: u32,
    pub edge: u32,
    pub switch_off: u32,
    pub cpu: u32,
    pub ram: u32,
    pub gpu: u32,
}

pub const LIGHT: Palette = Palette {
    bg: 0xF2F2F7,
    card: 0xFFFFFF,
    text: 0x1D1D1F,
    sub: 0x515154,
    dim: 0x6A6A6F,
    track: 0xE4E4E9,
    thumb: 0xFFFFFF,
    fill: 0xEDEDF1,
    fill_hover: 0xE0E0E5,
    accent: 0x0071E3,
    accent_hover: 0x0062C4,
    accent_soft: 0xE8F2FF,
    accent_text: 0x0060C0,
    danger: 0xD70015,
    good: 0x34C759,
    wait: 0xFF9500,
    edge: 0xD9D9DE,
    switch_off: 0xD5D5DA,
    cpu: 0x0A7AFF,
    ram: 0x34C759,
    gpu: 0xAF52DE,
};

pub const DARK: Palette = Palette {
    bg: 0x1C1C1E,
    card: 0x2C2C2E,
    text: 0xF5F5F7,
    sub: 0xB4B4B9,
    dim: 0xA0A0A6,
    track: 0x2C2C2E,
    thumb: 0x55555A,
    fill: 0x3A3A3C,
    fill_hover: 0x48484A,
    accent: 0x0071E3,
    accent_hover: 0x0A7AEA,
    accent_soft: 0x1B3350,
    accent_text: 0x7CBCFF,
    danger: 0xFF7A73,
    good: 0x30D158,
    wait: 0xFF9F0A,
    edge: 0x3A3A3C,
    switch_off: 0x55555A,
    cpu: 0x0A84FF,
    ram: 0x30D158,
    gpu: 0xBF5AF2,
};

/// Windows 10과 11에 모두 있는 Segoe MDL2 Assets 글리프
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

pub struct Fonts {
    pub title: IDWriteTextFormat,
    pub value: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub strong: IDWriteTextFormat,
    pub small: IDWriteTextFormat,
    pub tiny: IDWriteTextFormat,
    /// 두 줄까지 이어지는 안내 문구
    pub notice: IDWriteTextFormat,
    pub icon: IDWriteTextFormat,
}

impl Fonts {
    pub fn new(lang: Lang) -> windows::core::Result<Self> {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        // DirectWrite가 로케일에 맞는 한글·일본어·중국어 글꼴로 자동 이어 그린다.
        let ui = w!("Segoe UI");
        let locale = HSTRING::from(lang.locale_tag());
        let (normal, semi) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        Ok(Self {
            title: make_format(&dw, ui, &locale, 14.0, semi)?,
            value: make_format(&dw, ui, &locale, 24.0, semi)?,
            body: make_format(&dw, ui, &locale, 12.5, normal)?,
            strong: make_format(&dw, ui, &locale, 12.5, semi)?,
            small: make_format(&dw, ui, &locale, 11.5, normal)?,
            tiny: make_format(&dw, ui, &locale, 10.5, semi)?,
            notice: {
                let fmt = make_format(&dw, ui, &locale, 11.5, normal)?;
                unsafe { fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)? };
                fmt
            },
            icon: make_format(&dw, w!("Segoe MDL2 Assets"), &locale, 12.0, normal)?,
        })
    }
}

pub fn make_format(
    dw: &IDWriteFactory,
    font: PCWSTR,
    locale: &HSTRING,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fmt = dw.CreateTextFormat(font, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, locale)?;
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
        let wide: Vec<u16> = s.encode_utf16().collect();
        let brush = self.paint_with(rgb, 1.0);
        self.rt.DrawText(&wide, font, &r, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }

    pub unsafe fn dot(&self, x: f32, y: f32, radius: f32, rgb: u32) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: radius, radiusY: radius };
        self.rt.FillEllipse(&e, self.paint_with(rgb, 1.0));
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
                ("text", p.text, p.card), ("sub", p.sub, p.card), ("dim", p.dim, p.card), ("dim on bg", p.dim, p.bg),
                ("tab", p.sub, p.track), ("selected tab", p.text, p.thumb), ("danger", p.danger, p.card), ("accent", p.accent_text, p.accent_soft),
                ("button", 0xFFFFFF, p.accent), ("wait", p.text, p.fill),
            ] {
                let r = ratio(fg, bg);
                assert!(r >= 4.5, "{name} {what}: {r:.2}");
            }
        }
    }
}
