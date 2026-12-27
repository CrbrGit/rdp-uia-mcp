//! A copy of the remote screen, kept only when images are enabled, and its PNG encoding.

/// left, top, width, height
pub type Rect = [i32; 4];

#[derive(Default)]
pub struct Screen {
    width: usize,
    height: usize,
    pixels: Vec<u32>, // 0x00RRGGBB
}

impl Screen {
    /// Applies a changed area whose edges are inclusive, as RDP sends them.
    pub fn apply(&mut self, size: (u16, u16), (left, top, right, bottom): (u16, u16, u16, u16), data: &[u32]) {
        let (w, h) = (usize::from(size.0), usize::from(size.1));
        if (self.width, self.height) != (w, h) {
            *self = Self { width: w, height: h, pixels: vec![0; w * h] };
        }
        let (left, right) = (usize::from(left), usize::from(right));
        if right < left || right >= w {
            return;
        }
        for (row, y) in data.chunks_exact(right - left + 1).zip(usize::from(top)..=usize::from(bottom)) {
            if let Some(dst) = self.pixels.get_mut(y * w + left..=y * w + right) {
                dst.copy_from_slice(row);
            }
        }
    }

    /// The part of the area that is on screen, as PNG. None if there is no such part.
    pub fn png(&self, area: Option<Rect>) -> Option<(Rect, Vec<u8>)> {
        let (sw, sh) = (self.width as i64, self.height as i64);
        let [x, y, w, h] = area.unwrap_or([0, 0, sw as i32, sh as i32]).map(i64::from);
        let (l, t, r, b) = (x.max(0), y.max(0), (x + w).min(sw), (y + h).min(sh));
        if l >= r || t >= b {
            return None;
        }
        let mut rgb = Vec::with_capacity(((r - l) * (b - t) * 3) as usize);
        for row in t..b {
            for p in &self.pixels[(row * sw + l) as usize..(row * sw + r) as usize] {
                rgb.extend_from_slice(&p.to_be_bytes()[1..]);
            }
        }
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, (r - l) as u32, (b - t) as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().ok()?.write_image_data(&rgb).ok()?;
        Some(([l as i32, t as i32, (r - l) as i32, (b - t) as i32], out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let i = r.next_frame(&mut buf).unwrap();
        (i.width, i.height, buf)
    }

    #[test]
    fn updates_land_in_place_and_crop() {
        let mut s = Screen::default();
        s.apply((4, 3), (0, 0, 3, 2), &[0x111111; 12]);
        s.apply((4, 3), (1, 1, 2, 2), &[0xff0000, 0x00ff00, 0x0000ff, 0xffffff]);
        let (area, png) = s.png(Some([1, 1, 2, 2])).unwrap();
        assert_eq!(area, [1, 1, 2, 2]);
        assert_eq!(decode(&png), (2, 2, vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]));
        assert_eq!(decode(&s.png(None).unwrap().1).2[..3], [0x11; 3]);
    }

    #[test]
    fn areas_are_clamped_or_refused() {
        let mut s = Screen::default();
        assert!(s.png(None).is_none());
        s.apply((4, 3), (0, 0, 3, 2), &[0; 12]);
        assert_eq!(s.png(Some([-2, -2, 100, 100])).unwrap().0, [0, 0, 4, 3]);
        assert!(s.png(Some([4, 0, 5, 5])).is_none());
        assert!(s.png(Some([0, 0, -1, 5])).is_none());
        assert!(s.png(Some([i32::MAX, 0, i32::MAX, 5])).is_none());
        s.apply((4, 3), (2, 2, 9, 9), &[1; 64]); // outside the screen: ignored
    }
}
