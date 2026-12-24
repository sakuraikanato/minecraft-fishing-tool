pub const DEFAULTS: [&str; 4] = [
    "浮きが投げられる",
    "浮きが沈む",
    "浮きが回収される",
    "アイテムが壊れる",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region(pub [u32; 4]);
impl Default for Region {
    fn default() -> Self {
        Self([6000, 6000, 10000, 10000])
    }
}
impl Region {
    pub fn valid(self) -> bool {
        let [x, y, r, b] = self.0;
        r <= 10000 && b <= 10000 && r.saturating_sub(x) >= 300 && b.saturating_sub(y) >= 150
    }
    pub fn pixels(self, w: u32, h: u32) -> [u32; 4] {
        let [x, y, r, b] = self.0;
        [x * w / 10000, y * h / 10000, r * w / 10000, b * h / 10000]
    }
}
#[derive(Debug, Clone)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>, // BGRA, top down
}
const MAX_LINES: usize = 64;

impl Image {
    pub fn lines(&self) -> Vec<Line> {
        // Subtitle text has a flat tint that fades over time. Separate light
        // gray scenery from fresh white text, and keep faded neutral text.
        const BRIGHT: u8 = 1;
        const GRAY: u8 = 2;
        const DIM: u8 = 4;
        let w = self.width;
        if w == 0 {
            return Vec::new();
        }
        let mut mask = Vec::with_capacity(w * self.height);
        let mut rows = vec![0u8; self.height];
        for (row, flags) in self.pixels.chunks_exact(w * 4).zip(&mut rows) {
            for &[b, g, r, _] in row.as_chunks::<4>().0 {
                let low = b.min(g).min(r);
                let chroma = b.max(g).max(r) - low;
                let tone = match low {
                    210.. if chroma <= 20 => BRIGHT,
                    146.. if chroma <= 20 => GRAY,
                    100.. if chroma <= 2 => DIM,
                    _ => 0,
                };
                mask.push(tone);
                *flags |= tone;
            }
        }
        let mut result = Vec::new();
        let mut columns = vec![0u8; w];
        'tones: for tone in [BRIGHT, GRAY, DIM] {
            for band in spans(rows.len(), 0, |y| rows[y] & tone != 0) {
                if band.len() < 6 {
                    continue;
                }
                let strip = &mask[band.start * w..band.end * w];
                columns.fill(0);
                for row in strip.chunks_exact(w) {
                    for (col, &pixel) in columns.iter_mut().zip(row) {
                        *col |= pixel;
                    }
                }
                // Distant UI elements may overlap in Y. Split at gutters wider
                // than the spacing between glyphs, then find local row bounds.
                let gap = (band.len() * 3 / 2).min(18);
                for group in spans(w, gap, |x| columns[x] & tone != 0) {
                    if group.len() < 2 {
                        continue;
                    }
                    let occupied =
                        |r: usize| strip[r * w + group.start..r * w + group.end].contains(&tone);
                    for local in spans(band.len(), 0, occupied) {
                        if !(6..=180).contains(&local.len()) {
                            continue;
                        }
                        let pixels = &strip[local.start * w..local.end * w];
                        if let Some(line) = Line::extract(pixels, w, group.start, group.end, tone) {
                            result.push((band.start + local.end, line));
                            if result.len() == MAX_LINES {
                                break 'tones;
                            }
                        }
                    }
                }
            }
        }
        result.sort_by_key(|(bottom, _)| std::cmp::Reverse(*bottom));
        result.into_iter().map(|(_, line)| line).collect()
    }
}

// Visit nonempty spans from the bottom or right. Short gaps inside a group
// belong to the group, but never include trailing whitespace in a span.
fn spans(
    mut end: usize,
    gap: usize,
    occupied: impl Fn(usize) -> bool,
) -> impl Iterator<Item = std::ops::Range<usize>> {
    std::iter::from_fn(move || {
        while end > 0 && !occupied(end - 1) {
            end -= 1;
        }
        if end == 0 {
            return None;
        }
        let right = end;
        end -= 1;
        let mut left = end;
        while end > 0 && left - end <= gap {
            end -= 1;
            if occupied(end) {
                left = end;
            }
        }
        Some(left..right)
    })
}

impl Line {
    fn extract(band: &[u8], stride: usize, start: usize, end: usize, tone: u8) -> Option<Self> {
        let height = band.len() / stride;
        let mut cols = vec![0usize; end - start];
        for row in band.chunks_exact(stride) {
            for (count, &px) in cols.iter_mut().zip(&row[start..end]) {
                *count += usize::from(px == tone);
            }
        }
        let mut left = cols.iter().position(|&n| n > 0)?;
        let mut right = cols.iter().rposition(|&n| n > 0)? + 1;
        let white = |row: usize, x: usize| band[row * stride + start + x] == tone;
        // A direction marker is significantly shorter than a Japanese glyph.
        for from_right in [true, false] {
            let mut gap = 0;
            for n in 0..height.min(right - left) {
                let x = if from_right { right - 1 - n } else { left + n };
                if cols[x] == 0 {
                    gap += 1
                } else {
                    gap = 0
                }
                if gap >= usize::max(2, height / 4) {
                    let (a, b) = if from_right {
                        (x + 1, right)
                    } else {
                        (left, x)
                    };
                    let occupied = (0..height).filter(|&r| (a..b).any(|c| white(r, c))).count();
                    if (b - a) * 2 <= height && occupied * 4 <= height * 3 {
                        if from_right {
                            right = x;
                            while right > left && cols[right - 1] == 0 {
                                right -= 1
                            }
                        } else {
                            left = x + 1;
                            while left < right && cols[left] == 0 {
                                left += 1
                            }
                        }
                    }
                    break;
                }
            }
        }
        let width = right - left;
        let n = cols[left..right].iter().sum::<usize>();
        if width * 3 < height
            || width > height * 50
            || n * 25 < width * height
            || n * 10 > width * height * 7
        {
            return None;
        }
        let mut data = Vec::with_capacity(width * height);
        for row in 0..height {
            for x in left..right {
                data.push(if white(row, x) { 0 } else { 255 })
            }
        }
        Some(Self {
            width,
            height,
            data,
        })
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn region_inside() {
        assert!(Region::default().valid());
        assert_eq!(
            Region::default().pixels(1920, 1080),
            [1152, 648, 1920, 1080]
        );
        assert!(!Region([8000, 8000, 20, 10000]).valid())
    }
}
