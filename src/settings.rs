use crate::{input::wide, matching::Rules};
use minecraft_fishing_tool::{
    fishing::BITE,
    subtitle::{DEFAULTS, Region},
};
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub bite: String,
    pub use_regex: bool,
    pub key: u8,
    pub delay: u64,
    pub ocr_interval_ms: u64,
    pub stop: u32,
    pub region: Region,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            bite: DEFAULTS[BITE].into(),
            use_regex: false,
            key: b'K',
            delay: 800,
            ocr_interval_ms: 50,
            stop: 8,
            region: Region::default(),
        }
    }
}
const PATH: *const u16 = windows_sys::w!("Software\\MinecraftFishingTool");
const VALUE: *const u16 = windows_sys::w!("OptionsV4");
const DEFAULT_OCR_INTERVAL_MS: u64 = 50;
#[derive(Clone, Copy)]
enum Version {
    V1,
    V2,
    V3,
    V4,
}
impl Settings {
    pub fn compile(&self) -> Result<Rules, String> {
        if !(50..=300).contains(&self.ocr_interval_ms) {
            return Err("OCR間隔は50〜300ミリ秒で指定してください。".into());
        }
        if !((self.key == 0 || self.key.is_ascii_uppercase() || self.key.is_ascii_digit())
            && (300..=2000).contains(&self.delay)
            && self.delay.is_multiple_of(100)
            && (5..=11).contains(&self.stop)
            && self.region.valid())
        {
            return Err("キー・時間・字幕範囲を確認してください。".into());
        }
        Rules::compile(&self.bite, self.use_regex)
    }
    pub fn valid(&self) -> bool {
        self.compile().is_ok()
    }
    fn serialize(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}",
            self.bite,
            self.key,
            self.delay,
            self.ocr_interval_ms,
            self.stop,
            self.region.0.map(|i| i.to_string()).join(","),
            self.use_regex
        )
    }
    fn parse(text: &str, version: Version) -> Option<Self> {
        let fields: Vec<_> = text.lines().collect();
        // Discard the old cast, retrieval and break rules, including their mode bits.
        let (bite, key, delay, ocr_interval_ms, stop, region, use_regex) =
            match (version, fields.as_slice()) {
                (Version::V4, [bite, key, delay, interval, stop, region, flag]) => (
                    *bite,
                    key.parse().ok()?,
                    delay.parse().ok()?,
                    interval.parse().ok()?,
                    stop.parse().ok()?,
                    *region,
                    flag.parse().ok()?,
                ),
                (Version::V3, [bite, key, delay, stop, region, flag]) => (
                    *bite,
                    key.parse().ok()?,
                    delay.parse().ok()?,
                    DEFAULT_OCR_INTERVAL_MS,
                    stop.parse().ok()?,
                    *region,
                    flag.parse().ok()?,
                ),
                (Version::V2, [_, bite, _, _, key, delay, stop, region, mask]) => {
                    let mask: u8 = mask.parse().ok()?;
                    if mask > 15 {
                        return None;
                    }
                    (
                        *bite,
                        key.parse().ok()?,
                        delay.parse().ok()?,
                        DEFAULT_OCR_INTERVAL_MS,
                        stop.parse().ok()?,
                        *region,
                        mask & (1 << BITE) != 0,
                    )
                }
                (Version::V1, [_, bite, _, _, key, delay, stop, region]) => (
                    *bite,
                    key.parse().ok()?,
                    delay.parse().ok()?,
                    DEFAULT_OCR_INTERVAL_MS,
                    stop.parse().ok()?,
                    *region,
                    false,
                ),
                _ => return None,
            };
        let coords = region
            .split(',')
            .map(str::parse)
            .collect::<Result<Vec<_>, _>>()
            .ok()?
            .try_into()
            .ok()?;
        let s = Self {
            bite: bite.into(),
            use_regex,
            key,
            delay,
            ocr_interval_ms,
            stop,
            region: Region(coords),
        };
        s.valid().then_some(s)
    }
    pub fn load() -> Self {
        Self::load_value(VALUE, Version::V4)
            .or_else(|| Self::load_value(windows_sys::w!("OptionsV3"), Version::V3))
            .or_else(|| Self::load_value(windows_sys::w!("OptionsV2"), Version::V2))
            .or_else(|| Self::load_value(windows_sys::w!("OptionsV1"), Version::V1))
            .unwrap_or_default()
    }
    fn load_value(value: *const u16, version: Version) -> Option<Self> {
        let mut data = [0u16; 2048];
        let mut bytes = std::mem::size_of_val(&data) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PATH,
                value,
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != 0 {
            return None;
        }
        Self::parse(
            String::from_utf16_lossy(&data[..bytes as usize / 2]).trim_end_matches('\0'),
            version,
        )
    }
    pub fn save(&self) -> bool {
        if !self.valid() {
            return false;
        }
        let data = wide(&self.serialize());
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PATH,
                VALUE,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            ) == 0
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_only_bite_and_its_mode() {
        let legacy = "投げ用\n沈(む|んだ)\\d?\n回収用\n破損用\n86\n1300\n6\n5000,6000,9800,9500";
        let mut s = Settings {
            bite: r"沈(む|んだ)\d?".into(),
            use_regex: false,
            key: b'V',
            delay: 1300,
            ocr_interval_ms: 50,
            stop: 6,
            region: Region([5000, 6000, 9800, 9500]),
        };
        assert_eq!(Settings::parse(legacy, Version::V1), Some(s.clone()));
        assert!(Settings::parse(legacy, Version::V2).is_none());
        assert!(Settings::parse(&format!("{legacy}\n16"), Version::V2).is_none());
        for mask in 0..16 {
            s.use_regex = mask & 2 != 0;
            let migrated = Settings::parse(&format!("{legacy}\n{mask}"), Version::V2).unwrap();
            assert_eq!(migrated, s);
            let encoded = migrated.serialize();
            assert!(!encoded.contains('用'));
            assert_eq!(Settings::parse(&encoded, Version::V4), Some(s.clone()));
        }
        s.bite = "(".into();
        assert!(!s.valid());
    }
    #[test]
    fn older_settings_use_default_ocr_interval() {
        let v3 = "沈む\n75\n800\n8\n6000,6000,10000,10000\nfalse";
        let mut settings = Settings::parse(v3, Version::V3).unwrap();
        assert_eq!(settings.ocr_interval_ms, DEFAULT_OCR_INTERVAL_MS);
        settings.ocr_interval_ms = 300;
        assert_eq!(
            Settings::parse(&settings.serialize(), Version::V4),
            Some(settings)
        );
    }
    #[test]
    fn roundtrip() {
        let mut s = Settings::default();
        assert_eq!(
            Settings::parse(&s.serialize(), Version::V4),
            Some(s.clone())
        );
        s.key = b' ';
        assert!(!s.valid());
        s.key = 0;
        assert!(s.valid());
        s.ocr_interval_ms = 49;
        assert!(!s.valid());
        s.ocr_interval_ms = 300;
        assert!(s.valid());
        s.ocr_interval_ms = 301;
        assert!(!s.valid());
        s.ocr_interval_ms = 50;
        s.bite.clear();
        assert!(!s.valid());
        assert!(Settings::parse("bad", Version::V4).is_none());
    }
}
