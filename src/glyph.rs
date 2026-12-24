//! Template OCR for the pixel font. No model, game data or font files are
//! loaded at runtime. scripts/glyphs.py defines the packed dictionary format.
use minecraft_fishing_tool::subtitle::Line;

const TABLE: &[u8] = include_bytes!("../assets/glyphs.bin");
const RECORD: usize = 10;
pub fn dictionary_valid() -> bool {
    !TABLE.is_empty() && TABLE.len().is_multiple_of(RECORD)
}

fn lookup(signature: u64) -> Option<char> {
    let mut low = 0;
    let mut high = TABLE.len() / RECORD;
    while low < high {
        let mid = (low + high) / 2;
        let entry = &TABLE[mid * RECORD..][..RECORD];
        let key = u64::from_le_bytes(entry[..8].try_into().unwrap());
        match key.cmp(&signature) {
            std::cmp::Ordering::Equal => {
                return char::from_u32(u16::from_le_bytes([entry[8], entry[9]]) as u32);
            }
            std::cmp::Ordering::Less => low = mid + 1,
            std::cmp::Ordering::Greater => high = mid,
        }
    }
    None
}

// Trim vertical margins and collapse duplicated columns and rows. This
// removes both integer and alternating 1/2 pixel runs at odd GUI scales.
fn identify(cols: &[u128]) -> Option<char> {
    let mut distinct = [0u128; 16];
    let mut width = 0;
    let mut mask = 0u128;
    for &col in cols {
        if width > 0 && distinct[width - 1] == col {
            continue;
        }
        if width == 16 {
            return None;
        }
        distinct[width] = col;
        mask |= col;
        width += 1;
    }
    let mut key = width as u64;
    let mut previous = None;
    for y in mask.trailing_zeros()..128 - mask.leading_zeros() {
        let mut row = 0u64;
        for (x, col) in distinct[..width].iter().enumerate() {
            row |= (((col >> y) & 1) as u64) << x;
        }
        if previous != Some(row) {
            key = key.wrapping_mul(0x100000001b3) ^ (row + 1);
            previous = Some(row);
        }
    }
    lookup(key)
}

#[derive(Default, Clone, Copy)]
struct Path {
    matched: usize,
    count: usize,
    end: usize,
    character: Option<char>,
}

pub fn recognize(line: &Line) -> Option<String> {
    let (w, h) = (line.width, line.height);
    if h > 128 || w == 0 {
        return None;
    }
    let mut cols = vec![0u128; w];
    for (y, row) in line.data.chunks_exact(w).enumerate() {
        for (col, &pixel) in cols.iter_mut().zip(row) {
            if pixel == 0 {
                *col |= 1u128 << y
            }
        }
    }
    let mut runs = Vec::new();
    let mut x = 0;
    while x < w {
        if cols[x] == 0 {
            x += 1;
            continue;
        }
        let left = x;
        while x < w && cols[x] != 0 {
            x += 1
        }
        runs.push((left, x));
    }

    // A kana or kanji can contain empty columns. Consider joining adjacent
    // runs, preferring maximum coverage then the fewest characters.
    let mut paths = vec![Path::default(); runs.len() + 1];
    for i in (0..runs.len()).rev() {
        paths[i] = Path {
            end: i + 1,
            character: None,
            ..paths[i + 1]
        };
        let left = runs[i].0;
        let mut ink = 0;
        for (j, &(start, right)) in runs.iter().enumerate().skip(i).take(8) {
            if right - left > h * 2 {
                break;
            }
            ink += right - start;
            if let Some(c) = identify(&cols[left..right]) {
                let next = paths[j + 1];
                let matched = ink + next.matched;
                if matched > paths[i].matched
                    || (matched == paths[i].matched && next.count + 1 < paths[i].count)
                {
                    paths[i] = Path {
                        matched,
                        count: next.count + 1,
                        end: j + 1,
                        character: Some(c),
                    };
                }
            }
        }
    }
    if paths[0].count == 0 {
        return None;
    }
    let mut text = String::new();
    let mut i = 0;
    while i < runs.len() {
        let path = paths[i];
        if let Some(c) = path.character {
            text.push(c);
        } else if !text.ends_with(char::REPLACEMENT_CHARACTER) {
            // Never join two decoded fragments across an unreadable glyph.
            text.push(char::REPLACEMENT_CHARACTER);
        }
        i = path.end;
    }
    Some(text)
}
