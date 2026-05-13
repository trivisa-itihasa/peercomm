use bytes::Bytes;

pub struct Vp8Encoder {
    width: u32,
    height: u32,
}

impl Vp8Encoder {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        Ok(Self { width, height })
    }

    pub fn encode(&mut self, _i420_frame: &[u8]) -> Result<Bytes, String> {
        Ok(Bytes::new())
    }
}

pub fn rgb_to_i420(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut yuv = vec![0u8; w * h * 3 / 2];

    let (y_plane, rest) = yuv.split_at_mut(w * h);
    let (u_plane, v_plane) = rest.split_at_mut(w * h / 4);

    for row in 0..h {
        for col in 0..w {
            let r = rgb[(row * w + col) * 3] as f32;
            let g = rgb[(row * w + col) * 3 + 1] as f32;
            let b = rgb[(row * w + col) * 3 + 2] as f32;

            let y = 0.299 * r + 0.587 * g + 0.114 * b;
            let u = -0.169 * r - 0.331 * g + 0.499 * b + 128.0;
            let v = 0.499 * r - 0.418 * g - 0.0813 * b + 128.0;

            y_plane[row * w + col] = y.clamp(0.0, 255.0) as u8;

            if row % 2 == 0 && col % 2 == 0 {
                let uv_idx = (row / 2) * (w / 2) + (col / 2);
                u_plane[uv_idx] = u.clamp(0.0, 255.0) as u8;
                v_plane[uv_idx] = v.clamp(0.0, 255.0) as u8;
            }
        }
    }

    yuv
}
