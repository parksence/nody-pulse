//! 트레이와 실행 파일 아이콘을 코드로 그린다. 이미지 파일 없이 상태 색만 바꿔 쓴다.

use crate::model::LlmState;

/// 앱 아이콘과 강조 색
pub const BRAND: [u8; 3] = [0x1F, 0x6F, 0xF2];

pub fn status_rgb(state: LlmState) -> [u8; 3] {
    match state {
        LlmState::Loaded => [18, 161, 80],
        LlmState::Loading => BRAND,
        LlmState::Idle => [217, 131, 0],
        LlmState::Offline => [120, 129, 143],
    }
}

/// 위에서 아래로, 미리 곱한 알파의 BGRA 픽셀 (Windows 아이콘 형식).
pub fn render_bgra(size: u32, fill: [u8; 3]) -> Vec<u8> {
    // 32x32 기준 좌표의 맥박 모양 선
    const LINE: [(f32, f32); 6] = [(4.0, 17.0), (10.0, 17.0), (13.5, 8.0), (18.5, 25.0), (22.0, 17.0), (28.0, 17.0)];
    let scale = size as f32 / 32.0;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (x, y) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
            let cover = |dist: f32| (0.5 - dist * scale).clamp(0.0, 1.0);

            // 모서리가 둥근 단색 배경
            let (qx, qy) = ((x - 16.0).abs() - 9.0, (y - 16.0).abs() - 9.0);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0);
            let bg = cover(outside - 7.0);

            let line = LINE
                .windows(2)
                .map(|s| segment_distance((x, y), s[0], s[1]))
                .fold(f32::MAX, f32::min);
            let fg = cover(line - 1.7);

            let mix = |base: u8| ((base as f32 * (1.0 - fg) + 255.0 * fg) * bg).round() as u8;
            out.extend([mix(fill[2]), mix(fill[1]), mix(fill[0]), (bg * 255.0).round() as u8]);
        }
    }
    out
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// 여러 크기를 담은 .ico 파일 내용.
pub fn ico_file(sizes: &[u32], fill: [u8; 3]) -> Vec<u8> {
    let mut head = Vec::new();
    let mut body = Vec::new();
    for v in [0u16, 1, sizes.len() as u16] {
        head.extend(v.to_le_bytes());
    }
    let first = 6 + 16 * sizes.len();
    for &s in sizes {
        let mask_len = (s.div_ceil(32) * 4 * s) as usize;
        let mut img = Vec::new();
        for v in [40u32, s, s * 2, 1 | (32 << 16), 0, 0, 0, 0, 0, 0] {
            img.extend(v.to_le_bytes());
        }
        // ICO는 아래 줄부터, 알파를 곱하지 않은 색으로 저장한다.
        for row in render_bgra(s, fill).chunks((s * 4) as usize).rev() {
            for px in row.chunks(4) {
                let un = |c: u8| (c as u32 * 255).checked_div(px[3] as u32).unwrap_or(0).min(255) as u8;
                img.extend([un(px[0]), un(px[1]), un(px[2]), px[3]]);
            }
        }
        img.resize(img.len() + mask_len, 0);
        let dim = if s >= 256 { 0 } else { s as u8 };
        head.extend([dim, dim, 0, 0, 1, 0, 32, 0]);
        head.extend((img.len() as u32).to_le_bytes());
        head.extend(((first + body.len()) as u32).to_le_bytes());
        body.extend(img);
    }
    head.extend(body);
    head
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_transparent_corner_and_white_line() {
        let px = render_bgra(32, [34, 197, 94]);
        assert_eq!(&px[..4], &[0, 0, 0, 0]);
        let at = |x: usize, y: usize| &px[(y * 32 + x) * 4..][..4];
        assert_eq!(at(6, 17), &[255, 255, 255, 255]);
        assert_eq!(at(16, 2), &[94, 197, 34, 255]);
    }
}
