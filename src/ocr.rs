use minecraft_fishing_tool::subtitle::{DEFAULTS, Image, Line};
use std::collections::BTreeMap;
use windows_sys::Win32::Globalization::{NormalizationKC, NormalizeString};

struct Profile {
    text: &'static str,
    projection: &'static [u8],
}

type Profiles = BTreeMap<(usize, usize), Vec<Profile>>;

// scripts/font_profiles.py stores three vertical bands per column and one
// total per row. Only equal-sized templates can match a given subtitle.
fn index_profiles(mut data: &'static [u8]) -> Option<Profiles> {
    let mut profiles = Profiles::new();
    let mut present = [false; DEFAULTS.len()];
    while !data.is_empty() {
        let (&[id, height, lo, hi], rest) = data.split_first_chunk::<4>()?;
        let id = usize::from(id);
        let width = usize::from(u16::from_le_bytes([lo, hi]));
        let height = usize::from(height);
        if width == 0 || height == 0 {
            return None;
        }
        let (projection, next) = rest.split_at_checked(3 * width + height)?;
        profiles.entry((width, height)).or_default().push(Profile {
            text: DEFAULTS.get(id)?,
            projection,
        });
        present[id] = true;
        data = next;
    }
    present.into_iter().all(|found| found).then_some(profiles)
}

fn known_caption(profiles: &Profiles, line: &Line) -> Option<&'static str> {
    let (w, h) = (line.width, line.height);
    let candidates = profiles.get(&(w, h))?;
    let mut features = vec![0usize; 3 * w + h];
    for y in 0..h {
        let band = ((y + 1) * 3 - 1) / h;
        for x in 0..w {
            if line.data[y * w + x] == 0 {
                features[3 * x + band] += 1;
                features[3 * w + y] += 1;
            }
        }
    }
    let ink: usize = features.iter().sum();
    let mut best = None;
    let mut difference = ink / 12;
    for profile in candidates {
        let delta = features
            .iter()
            .zip(profile.projection)
            .map(|(a, b)| a.abs_diff(*b as usize))
            .sum::<usize>();
        if delta < difference {
            best = Some(profile.text);
            difference = delta
        }
    }
    best
}
pub fn normalize(s: &str) -> String {
    let src: Vec<u16> = s.encode_utf16().collect();
    if src.is_empty() {
        return String::new();
    }
    let mut dest = vec![0; src.len() * 20];
    let size = unsafe {
        NormalizeString(
            NormalizationKC,
            src.as_ptr(),
            src.len() as i32,
            dest.as_mut_ptr(),
            dest.len() as i32,
        )
    };
    let clean = if size > 0 {
        String::from_utf16_lossy(&dest[..size as usize])
    } else {
        s.to_string()
    };
    clean
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .trim_matches(['<', '>', '←', '→', '〈', '〉', '«', '»', '‹', '›'])
        .to_owned()
}

struct Cached {
    line: Line,
    text: String,
    reads: u8,
    at: u64,
}
pub struct Ocr {
    profiles: Profiles,
    cache: Vec<Cached>,
    generation: u64,
}
impl Ocr {
    pub fn new() -> Result<Self, String> {
        if !crate::glyph::dictionary_valid() {
            return Err("文字照合データが不正です。".into());
        }
        Ok(Self {
            profiles: index_profiles(include_bytes!("../assets/captions.bin"))
                .ok_or("標準字幕の照合データが不正です。")?,
            cache: Vec::new(),
            generation: 0,
        })
    }
    fn recognize(&self, line: &Line) -> String {
        known_caption(&self.profiles, line)
            .map(str::to_owned)
            .or_else(|| crate::glyph::recognize(line))
            .unwrap_or_default()
    }
    pub fn read(
        &mut self,
        image: &Image,
        generation: u64,
        now: u64,
    ) -> Result<Vec<String>, String> {
        if self.generation != generation {
            self.cache.clear();
            self.generation = generation;
        }
        let mut next = vec![];
        for line in image.lines() {
            let old = self.cache.iter().find(|item| item.line == line);
            let (text, reads, at) = match old {
                Some(c) if c.reads >= 2 && now.saturating_sub(c.at) < 450 => {
                    (c.text.clone(), c.reads, c.at)
                }
                _ => {
                    let text = self.recognize(&line);
                    let reads = if old.is_some_and(|c| c.text == text) {
                        2
                    } else {
                        1
                    };
                    (text, reads, now)
                }
            };
            next.push(Cached {
                line,
                text,
                reads,
                at,
            })
        }
        self.cache = next;
        Ok(self
            .cache
            .iter()
            .filter(|c| !c.text.is_empty())
            .map(|c| c.text.clone())
            .collect())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    const EXTRA: [&str; 6] = [
        "浮きが沈まない",
        "足音",
        "遠くで浮きが沈む音",
        "水が流れる",
        "魚が跳ねる",
        "猫が鳴く",
    ];
    // Synthetic Unifont text samples. These test data are excluded from the EXE.
    pub fn sample(text: &str) -> Image {
        let mut img = Image {
            width: 512,
            height: 80,
            pixels: vec![0; 512 * 80 * 4],
        };
        if text.is_empty() {
            return img;
        }
        let mut data = &include_bytes!("../tests/caption_lines.bin")[..];
        for label in DEFAULTS.into_iter().chain(EXTRA) {
            let width = u16::from_le_bytes([data[0], data[1]]) as usize;
            let pitch = width.div_ceil(8);
            let (bits, rest) = data[2..].split_at(pitch * 16);
            data = rest;
            if label != text {
                continue;
            }
            for y in 0..16 {
                for x in 0..width {
                    if bits[y * pitch + x / 8] & (1 << (x % 8)) != 0 {
                        let pos = ((16 + y) * img.width + x + 8) * 4;
                        img.pixels[pos..pos + 4].fill(255);
                    }
                }
            }
            return img;
        }
        panic!("Missing test caption {text}");
    }
    #[test]
    fn incomplete_caption_data_is_rejected_at_startup() {
        assert!(index_profiles(&[]).is_none());
        assert!(index_profiles(&[0, 8, 1]).is_none());
        assert!(index_profiles(&[0, 8, 1, 0, 2]).is_none());
        assert!(index_profiles(&[4, 1, 1, 0, 1, 0, 0, 1]).is_none());
        assert!(index_profiles(&[0, 1, 1, 0, 1, 0, 0, 1]).is_none());
    }
    #[test]
    fn cast_next_to_unrelated_white_hud() {
        let mut engine = Ocr::new().unwrap();
        let mut image = sample(DEFAULTS[0]);
        // A small HUD block shares some rows with the caption, and a vertical
        // highlight spans the entire height of the capture.
        for y in 18..29 {
            let p = (y * image.width + 410) * 4;
            image.pixels[p..p + 32].fill(255);
        }
        assert!(
            engine
                .read(&image, 0, 0)
                .unwrap()
                .iter()
                .any(|s| s == DEFAULTS[0])
        );
        for y in 0..image.height {
            let p = (y * image.width + 260) * 4;
            image.pixels[p..p + 12].fill(255);
        }
        assert!(
            engine
                .read(&image, 0, 50)
                .unwrap()
                .iter()
                .any(|s| s == DEFAULTS[0])
        );
    }

    #[test]
    fn dim_caption_and_light_gray_scenery() {
        let mut engine = Ocr::new().unwrap();
        for (ink, background) in [(125, 30), (246, 164)] {
            let mut image = sample(DEFAULTS[0]);
            for pixel in image.pixels.as_chunks_mut::<4>().0 {
                let tone = if pixel[0] > 0 { ink } else { background };
                pixel[..3].fill(tone);
            }
            assert_eq!(engine.read(&image, 0, 0).unwrap(), [DEFAULTS[0]]);
        }
    }

    #[test]
    fn clipped_cast_reaches_the_fishing_state_machine() {
        use minecraft_fishing_tool::fishing::{Action, CAST, Fishing, State};
        let mut image = sample(DEFAULTS[CAST]);
        // Clip the left part of the first character as with a tight capture box.
        for row in image.pixels.chunks_exact_mut(image.width * 4) {
            row[..16 * 4].fill(0);
        }
        let mut engine = Ocr::new().unwrap();
        let words = engine.read(&image, 1, 450).unwrap();
        let rules = crate::matching::Rules::compile("浮きが沈む", false).unwrap();
        let mut fishing = Fishing::begin(0, 800);
        for t in [10, 310] {
            fishing.observe(t, t, [false; 4]);
        }
        let hits = rules.check(&normalize(&words[0]));
        assert_eq!(fishing.observe(450, 450, hits), Action::None);
        assert_eq!(fishing.state, State::Waiting, "{words:?}");
    }

    #[test]
    fn independent_glyphs() {
        let mut engine = Ocr::new().unwrap();
        for label in EXTRA {
            assert_eq!(engine.read(&sample(label), 0, 0).unwrap(), [label]);
        }
    }
    #[test]
    fn japanese() {
        let mut engine = Ocr::new().unwrap();
        for line in minecraft_fishing_tool::subtitle::DEFAULTS {
            let texts = engine.read(&sample(line), 1, 1).unwrap();
            println!("{line} => {texts:?}");
            assert!(texts.iter().any(|s| normalize(s) == line))
        }
    }
    #[test]
    fn nfkc() {
        assert_eq!(normalize(" ＜浮き が 沈む > "), "浮きが沈む");
        assert_eq!(normalize("Ａ B"), "AB")
    }
    #[test]
    fn two_lines_and_similar_text() {
        let mut image = sample("浮きが沈む");
        let lower = sample("浮きが投げられる");
        image.pixels.extend(lower.pixels);
        image.height += lower.height;
        let mut engine = Ocr::new().unwrap();
        assert_eq!(
            engine.read(&sample("浮きが沈む"), 0, 5).unwrap(),
            ["浮きが沈む"]
        );
        let result = engine
            .read(&image, 0, 10)
            .unwrap()
            .iter()
            .map(|s| normalize(s))
            .collect::<Vec<_>>();
        assert_eq!(result, ["浮きが投げられる", "浮きが沈む"]);
        let rules = crate::matching::Rules::compile("浮きが沈む", false).unwrap();
        assert!(
            result
                .iter()
                .any(|s| rules.check(s)[minecraft_fishing_tool::fishing::BITE])
        );
        let unrelated = engine.read(&sample("浮きが沈まない"), 0, 20).unwrap();
        assert!(!unrelated.iter().any(|s| normalize(s) == "浮きが沈む"));
    }
    #[test]
    fn many_simultaneous_lines_are_not_truncated() {
        let line = sample("浮きが沈む");
        let mut image = Image {
            width: line.width,
            height: 0,
            pixels: Vec::new(),
        };
        for _ in 0..24 {
            image.pixels.extend_from_slice(&line.pixels);
            image.height += line.height;
        }
        let mut engine = Ocr::new().unwrap();
        assert_eq!(engine.read(&image, 0, 10).unwrap().len(), 24);
    }
    #[test]
    fn local_samples() {
        let Ok(dir) = std::env::var("FISHING_OCR_SAMPLES") else {
            return;
        };
        let mut engine = Ocr::new().unwrap();
        for file in std::fs::read_dir(dir).unwrap() {
            let file = file.unwrap();
            let bytes = std::fs::read(file.path()).unwrap();
            let img = Image {
                width: 800,
                height: 128,
                pixels: bytes,
            };
            assert_eq!(img.pixels.len(), 800 * 128 * 4);
            let result = engine.read(&img, 0, 1000).unwrap();
            let name = file.file_name().to_string_lossy().to_string();
            let idx = ["throw", "splash", "retrieve", "break"]
                .iter()
                .position(|s| name.starts_with(s))
                .unwrap();
            println!("{name} => {result:?}");
            assert!(
                result
                    .iter()
                    .any(|s| normalize(s) == minecraft_fishing_tool::subtitle::DEFAULTS[idx])
            );
        }
    }
}
