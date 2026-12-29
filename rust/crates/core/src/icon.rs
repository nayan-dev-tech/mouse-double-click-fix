//! Pure-Rust anti-aliased RGBA mouse icon renderer & ICO/HICON encoder.

/// Renders a crisp circular badge with a minimalist mouse silhouette in BGRA
/// (top-down row order) at `size x size` with 4x4 supersampling.
pub fn render_badge_bgra(size: u32, fill_rgb: (u8, u8, u8)) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let samples = 4u32;
    let inv_s = 1.0f32 / (samples as f32);
    let inv_n = 1.0f32 / ((samples * samples) as f32);

    for y in 0..size {
        for x in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..samples {
                let ny = ((y as f32) + ((sy as f32) + 0.5) * inv_s) / (size as f32);
                for sx in 0..samples {
                    let nx = ((x as f32) + ((sx as f32) + 0.5) * inv_s) / (size as f32);

                    let cx = nx - 0.5;
                    let cy = ny - 0.5;
                    let dist = (cx * cx + cy * cy).sqrt();

                    if dist <= 0.47 {
                        // Subtle top-to-bottom shading for depth
                        let shade = 1.0 - (ny - 0.15) * 0.18;
                        let mut r = (fill_rgb.0 as f32 * shade).clamp(0.0, 255.0);
                        let mut g = (fill_rgb.1 as f32 * shade).clamp(0.0, 255.0);
                        let mut b = (fill_rgb.2 as f32 * shade).clamp(0.0, 255.0);

                        // Subtle rim ring
                        if dist >= 0.435 {
                            r *= 0.86;
                            g *= 0.86;
                            b *= 0.86;
                        }

                        // Mouse body outline (ellipse) + left/right divider
                        let ex = (nx - 0.5) / 0.21;
                        let ey = (ny - 0.51) / 0.29;
                        let ed = (ex * ex + ey * ey).sqrt();

                        let on_outline = (0.76..=1.0).contains(&ed);
                        let inside = ed < 0.78;
                        let on_v_divider = inside && ny <= 0.47 && (nx - 0.5).abs() <= 0.032;
                        let on_h_divider = inside && (ny - 0.47).abs() <= 0.032;
                        let on_wheel = inside
                            && (nx - 0.5).abs() <= 0.038
                            && (0.31..=0.41).contains(&ny);
                        // Highlight left button subtly to signify left-click protection
                        let on_left_btn = inside && nx < 0.468 && ny < 0.438;

                        if on_outline || on_v_divider || on_h_divider || on_wheel {
                            r = 255.0;
                            g = 255.0;
                            b = 255.0;
                        } else if on_left_btn {
                            r = r * 0.45 + 255.0 * 0.55;
                            g = g * 0.45 + 255.0 * 0.55;
                            b = b * 0.45 + 255.0 * 0.55;
                        }

                        acc_r += r;
                        acc_g += g;
                        acc_b += b;
                        acc_a += 255.0;
                    }
                }
            }

            let idx = ((y * size + x) * 4) as usize;
            let a = acc_a * inv_n;
            if a > 0.5 {
                let hit_count = acc_a / 255.0;
                out[idx] = (acc_b / hit_count).clamp(0.0, 255.0) as u8;
                out[idx + 1] = (acc_g / hit_count).clamp(0.0, 255.0) as u8;
                out[idx + 2] = (acc_r / hit_count).clamp(0.0, 255.0) as u8;
                out[idx + 3] = a.clamp(0.0, 255.0) as u8;
            }
        }
    }

    out
}

/// Builds a multi-resolution Windows `.ico` file using 32-bit DIB BMP frames
/// (supported on every Windows version from XP through Windows 11).
pub fn build_ico(sizes: &[u32], fill_rgb: (u8, u8, u8)) -> Vec<u8> {
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let bgra_top_down = render_badge_bgra(sz, fill_rgb);
        let and_row_bytes = ((sz + 31) / 32) * 4;
        let and_bytes = and_row_bytes * sz;
        let xor_bytes = sz * sz * 4;

        let mut frame = Vec::with_capacity((40 + xor_bytes + and_bytes) as usize);
        // BITMAPINFOHEADER (40 bytes)
        frame.extend_from_slice(&40u32.to_le_bytes()); // biSize
        frame.extend_from_slice(&(sz as i32).to_le_bytes()); // biWidth
        frame.extend_from_slice(&((sz * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
        frame.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        frame.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
        frame.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
        frame.extend_from_slice(&(xor_bytes + and_bytes).to_le_bytes()); // biSizeImage
        frame.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
        frame.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
        frame.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
        frame.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

        // XOR pixel mask (bottom-up BGRA)
        for y in (0..sz).rev() {
            let row_start = (y * sz * 4) as usize;
            let row_end = row_start + (sz * 4) as usize;
            frame.extend_from_slice(&bgra_top_down[row_start..row_end]);
        }

        // AND mask (zeros = use alpha channel)
        frame.resize(frame.len() + and_bytes as usize, 0);
        frames.push((sz, frame));
    }

    let count = frames.len() as u16;
    let mut ico = Vec::new();
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (frames.len() as u32) * 16u32;
    for (sz, data) in &frames {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.push(dim); // bWidth
        ico.push(dim); // bHeight
        ico.push(0); // bColorCount
        ico.push(0); // bReserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        ico.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }

    for (_, data) in frames {
        ico.extend_from_slice(&data);
    }

    ico
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ico_header_and_sizes_valid() {
        let ico = build_ico(&[16, 32, 48], (34, 197, 94));
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 3);
        assert!(ico.len() > 1000);
    }

    #[test]
    fn badge_green_channel_is_bright() {
        let bgra = render_badge_bgra(32, (34, 197, 94));
        // Sample solid green interior area right of center (avoiding white outline)
        let idx = ((16 * 32 + 27) * 4) as usize;
        assert!(bgra[idx + 3] > 250, "expected opaque pixel");
        assert!(bgra[idx + 1] > 140, "expected bright green, got {}", bgra[idx + 1]);
    }
}
