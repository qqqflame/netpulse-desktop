//! Иконка рисуется кодом: кольцо с точкой, цвет зависит от состояния сети.

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
pub enum Status {
    Unknown,
    Online,
    Offline,
}

impl Status {
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Status::Unknown => [150, 156, 168],
            Status::Online => [61, 220, 132],
            Status::Offline => [255, 92, 92],
        }
    }
}

/// Квадратная RGBA-картинка `size`×`size` со сглаженными краями.
pub fn rgba(size: u32, status: Status) -> Vec<u8> {
    let [r, g, b] = status.rgb();
    let c = (size as f32 - 1.0) / 2.0;
    let unit = size as f32 / 2.0;
    let (ring_r, ring_w, dot_r) = (unit * 0.80, unit * 0.16, unit * 0.36);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            let ring = 1.0 - ((d - ring_r).abs() - ring_w / 2.0).clamp(0.0, 1.0);
            let dot = 1.0 - (d - dot_r).clamp(0.0, 1.0);
            let alpha = ring.max(dot);
            out.extend_from_slice(&[r, g, b, (alpha * 255.0) as u8]);
        }
    }
    out
}
