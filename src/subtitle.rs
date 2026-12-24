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
    fn white(&self, x: usize, y: usize) -> bool {
        let i = (self.width * y + x) * 4;
        let [b, g, r] = [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]];
        let low = b.min(g).min(r);
        low >= 146 && b.max(g).max(r) - low <= 20
    }
    pub fn lines(&self) -> Vec<Line> {
        let (w, h) = (self.width, self.height);
        let mut result = Vec::new();
        // Subtitle boxes have a common right margin. Ignore isolated highlights.
        let mut counts = vec![0usize; h];
        for (y, n) in counts.iter_mut().enumerate() {
            *n = (0..w).filter(|&x| self.white(x, y)).count();
        }
        let mut y = h;
        while y > 0 && result.len() < MAX_LINES {
            if counts[y - 1] == 0 {
                y -= 1;
                continue;
            }
            let end = y;
            while y > 0 && counts[y - 1] != 0 {
                y -= 1
            }
            let top = y;
            let height = end - top;
            if !(6..=180).contains(&height) {
                continue;
            }
            let mut cols = vec![0usize; w];
            for (x, n) in cols.iter_mut().enumerate() {
                *n = (top..end).filter(|&row| self.white(x, row)).count()
            }
            let Some(mut right) = cols.iter().rposition(|c| *c > 0).map(|x| x + 1) else {
                continue;
            };
            let mut left = right - 1;
            let mut blank = 0;
            for x in (0..right).rev() {
                if cols[x] > 0 {
                    left = x;
                    blank = 0
                } else {
                    blank += 1;
                    if blank > height * 3 / 2 {
                        break;
                    }
                }
            }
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
                        let occupied = (top..end)
                            .filter(|&r| (a..b).any(|c| self.white(c, r)))
                            .count();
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
                continue;
            }
            let mut data = Vec::with_capacity(width * height);
            for row in top..end {
                for x in left..right {
                    data.push(if self.white(x, row) { 0 } else { 255 })
                }
            }
            result.push(Line {
                width,
                height,
                data,
            });
        }
        result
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
