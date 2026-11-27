//! 二维码渲染：把扫码登录的配对内容画成可扫描的二维码。
//!
//! 两条输出路径，均不依赖系统库：
//! - [`rgba`]：生成 RGBA 像素缓冲，供 GTK4 `MemoryTexture` 直接显示
//! - [`ascii`]：生成终端字符画，供无头模式在控制台扫码

use qrencode::{Color, EcLevel, QrCode};

/// 生成 RGBA 缓冲（白底、深色模块、含静区），返回 (像素缓冲, 宽, 高)。
pub fn rgba(data: &str, scale: usize, margin: usize) -> (Vec<u8>, i32, i32) {
    let colors = colors_of(data);
    let n = matrix_side(&colors);
    let size = (n + margin * 2) * scale;

    let mut buf = vec![255u8; size * size * 4];
    for (i, c) in colors.iter().enumerate() {
        if *c != Color::Dark {
            continue;
        }
        let x = i % n;
        let y = i / n;
        for dy in 0..scale {
            for dx in 0..scale {
                let px = (((y + margin) * scale + dy) * size + (x + margin) * scale + dx) * 4;
                buf[px] = 17;
                buf[px + 1] = 17;
                buf[px + 2] = 17;
                buf[px + 3] = 255;
            }
        }
    }
    (buf, size as i32, size as i32)
}

/// 生成终端字符画（适配深色终端：深色模块用空格露出终端底色，浅色模块用实心块）。
pub fn ascii(data: &str) -> String {
    let colors = colors_of(data);
    let n = matrix_side(&colors);
    let mut out = String::new();
    for y in 0..n {
        for _pad in 0..2 {
            out.push(' ');
        }
        for x in 0..n {
            out.push_str(if colors[y * n + x] == Color::Dark {
                "  "
            } else {
                "██"
            });
        }
        out.push('\n');
    }
    out
}

fn colors_of(data: &str) -> Vec<Color> {
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M)
        .or_else(|_| QrCode::new(data.as_bytes()))
        .expect("生成二维码失败");
    code.to_colors()
}

fn matrix_side(colors: &[Color]) -> usize {
    let n = (colors.len() as f64).sqrt().round() as usize;
    assert!(n * n == colors.len(), "二维码矩阵不是正方形");
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_buffer_has_expected_size() {
        let (buf, w, h) = rgba("hermitix://pair/test", 8, 4);
        assert_eq!(w, h);
        assert_eq!(buf.len(), (w * h * 4) as usize);
        // 白底：左上角静区应为白色
        assert_eq!(&buf[0..4], &[255, 255, 255, 255]);
        // 必须存在深色模块
        assert!(buf.chunks_exact(4).any(|p| p[0] == 17));
    }

    #[test]
    fn ascii_is_square_and_has_dark_blocks() {
        let art = ascii("hermitix://pair/test");
        let lines: Vec<&str> = art.lines().collect();
        assert!(!lines.is_empty());
        assert!(art.contains("██"));
        // 首行 = 2 个缩进空格 + 每模块 2 字符；行数应等于模块边长
        assert_eq!(lines.len(), (lines[0].chars().count() - 2) / 2);
    }
}
