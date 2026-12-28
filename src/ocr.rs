use minecraft_fishing_tool::subtitle::{DEFAULTS, Image, Line};
use std::collections::BTreeMap;
use windows_sys::Win32::Globalization::{NormalizationKC, NormalizeString};

struct Profile {
    text: &'static str,
    projection: Vec<u8>,
}

type Profiles = BTreeMap<(usize, usize), Vec<Profile>>;

// GUI scaling can round the gap between glyphs differently. Compare only
// ink-bearing columns, retaining their order, all three bands and row totals.
fn compact<T: Copy + Default + PartialEq>(projection: &[T], width: usize) -> Vec<T> {
    let (columns, rows) = projection.split_at(width * 3);
    let mut bins = Vec::with_capacity(projection.len());
    for column in columns.as_chunks::<3>().0 {
        if *column != [T::default(); 3] {
            bins.extend_from_slice(column);
        }
    }
    bins.extend_from_slice(rows);
    bins
}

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
        let projection = compact(projection, width);
        let ink_width = (projection.len() - height) / 3;
        let text = *DEFAULTS.get(id)?;
        let group = profiles.entry((ink_width, height)).or_default();
        if !group
            .iter()
            .any(|p| p.text == text && p.projection == projection)
        {
            group.push(Profile { text, projection });
        }
        present[id] = true;
        data = next;
    }
    present.into_iter().all(|found| found).then_some(profiles)
}

fn known_caption(profiles: &Profiles, line: &Line) -> Option<&'static str> {
    let (w, h) = (line.width, line.height);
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
    let features = compact(&features, w);
    let width = (features.len() - h) / 3;
    let ink: usize = features.iter().sum();
    let mut best = None;
    let mut difference = ink / 12;
    for profile in profiles.get(&(width, h)).into_iter().flatten() {
        let delta = features
            .iter()
            .zip(&profile.projection)
            .map(|(a, b)| a.abs_diff(*b as usize))
            .sum::<usize>();
        if delta < difference {
            best = Some(profile.text);
            difference = delta
        }
    }
    best.or_else(|| clipped_caption(profiles, &features, width, h, ink / 2))
}

// Recover only the four standard captions. A small crop can split several
// glyphs at once. Match the surviving structure, never a loose text prefix.
fn clipped_caption(
    profiles: &Profiles,
    features: &[usize],
    width: usize,
    height: usize,
    ink: usize,
) -> Option<&'static str> {
    if width < 18 || !(5..=80).contains(&height) || ink == 0 {
        return None;
    }
    let (cols, rows) = features.split_at(width * 3);
    let mut matched = None;
    for (&(w, h), group) in profiles.range((width, height)..=(width + width / 4, height + 2)) {
        if h < height || h > height + 2 {
            continue;
        }
        let lost = h - height;
        let gap = w - width;
        for profile in group {
            let (ref_cols, ref_rows) = profile.projection.split_at(w * 3);
            let fits = if lost == 0 {
                // Cropping either horizontal edge preserves the three bands.
                gap > 0
                    && gap <= 8
                    && [0, 3 * gap].iter().any(|&offset| {
                        cols.iter()
                            .zip(&ref_cols[offset..])
                            .map(|(&a, &b)| a.abs_diff(b as usize))
                            .sum::<usize>()
                            <= ink / 28
                    })
            } else {
                // Vertical clipping shifts the bands. Check intact row totals
                // first, then align column totals allowing only the missing ink.
                ref_rows.windows(height).any(|window| {
                    rows.iter()
                        .zip(window)
                        .map(|(&a, &b)| a.abs_diff(b as usize))
                        .sum::<usize>()
                        <= ink / 24
                }) && columns_fit(cols, ref_cols, lost, gap, ink / 32)
            };
            if fits {
                if matched.is_some_and(|text| text != profile.text) {
                    return None;
                }
                matched = Some(profile.text);
            }
        }
    }
    matched
}

// A column with its last pixel clipped disappears from the compact projection.
// Track the minimum discrepancy for each possible number of skipped columns.
fn columns_fit(actual: &[usize], reference: &[u8], lost: usize, gap: usize, budget: usize) -> bool {
    let mut costs = vec![budget + 1; gap + 1];
    costs[0] = 0;
    let actual = actual.as_chunks::<3>().0;
    for (i, col) in reference.as_chunks::<3>().0.iter().enumerate() {
        let expected = col.iter().map(|&p| p as usize).sum::<usize>();
        let min = expected.saturating_sub(lost);
        for skip in (0..=gap.min(i + 1)).rev() {
            let removed = if skip > 0 {
                costs[skip - 1] + min
            } else {
                budget + 1
            };
            let aligned = i
                .checked_sub(skip)
                .and_then(|x| actual.get(x))
                .map_or(budget + 1, |a| {
                    let observed = a.iter().sum::<usize>();
                    costs[skip] + observed.abs_diff(observed.clamp(min, expected))
                });
            costs[skip] = removed.min(aligned);
        }
    }
    costs[gap] <= budget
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

    fn check_variants(source: &Image, role: usize) {
        let mut engine = Ocr::new().unwrap();
        let rules = crate::matching::Rules::compile(DEFAULTS[1], false).unwrap();
        let w = source.width;
        let ink: Vec<_> = source
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter_map(|(i, px)| (px[0] >= 140).then_some(i))
            .collect();
        let top = ink[0] / w;
        let bottom = ink.last().unwrap() / w;
        let left = ink.iter().map(|p| p % w).min().unwrap();
        for (cut_top, cut_bottom, cut_left, fg, bg) in [
            (1, 0, 0, 255, 0),
            (2, 0, 0, 255, 0),
            (0, 1, 0, 255, 0),
            (0, 2, 0, 255, 0),
            (0, 0, 5, 255, 0),
            (0, 0, 0, 250, 216),
            (0, 0, 0, 149, 147),
            (1, 0, 0, 250, 216),
        ] {
            let mut img = source.clone();
            for (i, pixel) in img.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let visible = pixel[0] >= 140
                    && i / w >= top + cut_top
                    && i / w <= bottom - cut_bottom
                    && i % w >= left + cut_left;
                pixel[..3].fill(if visible { fg } else { bg });
            }
            let result = engine.read(&img, 1, 1).unwrap();
            let hits = result
                .iter()
                .map(|s| rules.check(&normalize(s)))
                .collect::<Vec<_>>();
            let seen: [bool; 4] = std::array::from_fn(|i| hits.iter().any(|h| h[i]));
            assert_eq!(
                seen,
                std::array::from_fn(|i| i == role),
                "role={role} crop=({cut_top},{cut_bottom},{cut_left}) colors={fg}/{bg} {result:?}"
            );
        }
    }

    #[test]
    fn clipped_and_low_contrast_captions() {
        for (i, label) in DEFAULTS.iter().enumerate() {
            check_variants(&sample(label), i);
        }
    }

    #[test]
    fn textured_background_and_unrelated_lines() {
        let mut engine = Ocr::new().unwrap();
        let rules = crate::matching::Rules::compile(DEFAULTS[1], false).unwrap();
        for label in DEFAULTS.into_iter().chain(EXTRA).chain([""]) {
            let mut img = sample(label);
            for (i, pixel) in img.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if pixel[0] == 0 {
                    pixel[..3].fill(214 + (i % 22) as u8);
                }
            }
            let result = engine.read(&img, 1, 1).unwrap();
            if label.is_empty() {
                assert!(result.is_empty());
                continue;
            }
            assert_eq!(result, [label]);
            if EXTRA.contains(&label) && !label.contains(DEFAULTS[1]) {
                assert_eq!(rules.check(&normalize(&result[0])), [false; 4]);
            }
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
            fishing.observe(t, t, &[]);
        }
        let hits = rules.check(&normalize(&words[0]));
        assert_eq!(
            fishing.observe(450, 450, &[(&words[0], hits)]),
            Action::None
        );
        assert_eq!(fishing.state, State::Waiting, "{words:?}");
    }

    #[test]
    fn standard_captions_survive_spacing_changes_and_damaged_strokes() {
        let mut engine = Ocr::new().unwrap();
        for label in DEFAULTS {
            let mut image = sample(label);
            // Fixture advances are not rounded to the game's GUI grid.
            // Knock out a pixel in each of several different glyphs so
            // character-by-character lookup alone cannot recognize the line.
            let width = image.width;
            for start in [10, 28, 42, 56] {
                let pos = (17..31)
                    .flat_map(|y| (start..start + 7).map(move |x| (y * width + x) * 4))
                    .find(|&p| image.pixels[p] == 255 && image.pixels[p + width * 4] == 255)
                    .unwrap();
                image.pixels[pos..pos + 4].fill(0);
            }
            assert_eq!(engine.read(&image, 0, 1).unwrap(), [label]);
        }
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
            check_variants(&img, idx);
            println!("{name} => {result:?}");
            assert!(
                result
                    .iter()
                    .any(|s| normalize(s) == minecraft_fishing_tool::subtitle::DEFAULTS[idx])
            );
        }
    }
}
