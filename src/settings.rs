use crate::{
    input::{LEFT_CLICK, RIGHT_CLICK, Target},
    matching::Rules,
};
use minecraft_fishing_tool::{
    fishing::{BITE, Timeouts},
    subtitle::{DEFAULTS, Region},
};
use serde::{Deserialize, Serialize};
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

/// Store the selected value, never the position in a picker.
pub fn item_keys() -> impl Iterator<Item = u8> {
    [LEFT_CLICK, RIGHT_CLICK]
        .into_iter()
        .chain(b'A'..=b'Z')
        .chain(b'0'..=b'9')
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowChoice {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

impl WindowChoice {
    pub fn find(&self, targets: &[Target]) -> Option<usize> {
        let mut matches = targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.title == self.title && self.pid.is_none_or(|pid| pid == t.pid));
        let (index, _) = matches.next()?;
        matches.next().is_none().then_some(index)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub target_window: Option<WindowChoice>,
    #[serde(rename = "bite_text")]
    pub bite: String,
    pub use_regex: bool,
    #[serde(
        rename = "use_key",
        serialize_with = "write_key",
        deserialize_with = "read_key"
    )]
    pub key: u8,
    #[serde(rename = "recast_delay_ms")]
    pub delay: u64,
    pub ocr_interval_ms: u64,
    #[serde(
        rename = "stop_hotkey",
        serialize_with = "write_stop",
        deserialize_with = "read_stop"
    )]
    pub stop: u32,
    #[serde(rename = "subtitle_region")]
    pub region: Region,
    pub timeouts_ms: Timeouts,
}
fn write_key<S: serde::Serializer>(value: &u8, s: S) -> Result<S::Ok, S::Error> {
    match *value {
        RIGHT_CLICK => s.serialize_str("right_click"),
        LEFT_CLICK => s.serialize_str("left_click"),
        _ => s.serialize_char(*value as char),
    }
}
fn read_key<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let value = String::deserialize(d)?;
    match value.as_bytes() {
        [key] if key.is_ascii_alphanumeric() => Ok(key.to_ascii_uppercase()),
        _ if value.eq_ignore_ascii_case("right_click") => Ok(RIGHT_CLICK),
        _ if value.eq_ignore_ascii_case("left_click") => Ok(LEFT_CLICK),
        _ => Err(serde::de::Error::custom(
            "use_key は A〜Z、0〜9、left_click、right_click のいずれかです。",
        )),
    }
}
fn write_stop<S: serde::Serializer>(value: &u32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("Ctrl+Alt+F{value}"))
}
fn read_stop<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let value = String::deserialize(d)?
        .replace(' ', "")
        .to_ascii_lowercase();
    value
        .strip_prefix("ctrl+alt+f")
        .and_then(|n| n.parse().ok())
        .filter(|n| (5..=11).contains(n))
        .ok_or_else(|| serde::de::Error::custom("stop_hotkey は Ctrl+Alt+F5〜Ctrl+Alt+F11 です。"))
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target_window: None,
            timeouts_ms: Timeouts::default(),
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
        if self.target_window.as_ref().is_some_and(|w| {
            w.title.trim().is_empty() || w.title.contains(['\n', '\r', '\0']) || w.pid == Some(0)
        }) {
            return Err("target_window のタイトルとPIDを確認してください。".into());
        }
        let t = self.timeouts_ms;
        for (name, ms) in [
            ("bite", t.bite),
            ("reel", t.reel),
            ("recast", t.recast),
            ("bite_absence", t.bite_absence),
        ] {
            if ms == 0 {
                return Err(format!(
                    "timeouts_ms.{name} は1ミリ秒以上で指定してください。"
                ));
            }
        }
        if !(50..=300).contains(&self.ocr_interval_ms) {
            return Err("OCR間隔は50〜300ミリ秒で指定してください。".into());
        }
        if !(300..=2000).contains(&self.delay) || !self.delay.is_multiple_of(100) {
            return Err("recast_delay_ms は300〜2000の範囲で100刻みにしてください。".into());
        }
        if !self.region.valid() {
            return Err("subtitle_region は左・上・右・下を0〜10000で指定してください。最小幅300、高さ150です。".into());
        }
        if !((matches!(self.key, LEFT_CLICK | RIGHT_CLICK)
            || self.key.is_ascii_uppercase()
            || self.key.is_ascii_digit())
            && (5..=11).contains(&self.stop))
        {
            return Err("キー・時間・字幕範囲を確認してください。".into());
        }
        Rules::compile(&self.bite, self.use_regex)
    }
    pub fn valid(&self) -> bool {
        self.compile().is_ok()
    }
    pub fn from_json(text: &str) -> Result<Self, String> {
        let settings: Self = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{}行{}列　{e}", e.line(), e.column()))?;
        settings.compile()?;
        Ok(settings)
    }
    pub fn to_json(&self) -> Result<String, String> {
        self.compile()?;
        serde_json::to_string_pretty(self)
            .map(|s| s + "\n")
            .map_err(|e| e.to_string())
    }
    // Registry options from v0.4 and earlier are only used on first launch.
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
            ..Self::default()
        };
        s.valid().then_some(s)
    }
    pub fn legacy_or_default() -> Self {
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
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn example_matches_defaults_and_partial_json_inherits_them() {
        let example = include_str!("../config.json");
        assert_eq!(Settings::from_json(example).unwrap(), Settings::default());
        assert_eq!(
            Settings::default().to_json().unwrap(),
            example.replace("\r\n", "\n")
        );
        let partial = Settings::from_json("\u{feff}{\"timeouts_ms\":{\"reel\":650}}").unwrap();
        let mut expected = Settings::default();
        expected.timeouts_ms.reel = 650;
        assert_eq!(partial, expected);
        let legacy = "沈む\n0\n600\n150\n10\n100,200,9500,9900\ntrue";
        let migrated = Settings::parse(legacy, Version::V4).unwrap();
        assert_eq!(migrated.ocr_interval_ms, 150);
        assert_eq!(migrated.key, 0);
        assert_eq!(migrated.timeouts_ms, Timeouts::default());
        assert_eq!(
            Settings::from_json(&migrated.to_json().unwrap()).unwrap(),
            migrated
        );
    }
    #[test]
    fn both_mouse_buttons_roundtrip() {
        for (key, name) in [(LEFT_CLICK, "left_click"), (RIGHT_CLICK, "right_click")] {
            let s = Settings {
                key,
                ..Settings::default()
            };
            let data = s.to_json().unwrap();
            assert!(data.contains(name));
            assert_eq!(Settings::from_json(&data).unwrap(), s);
        }
    }
    #[test]
    fn invalid_config_is_rejected_before_applying() {
        for invalid in [
            r#"{"use_key":"Enter"}"#,
            r#"{"stop_hotkey":"Ctrl+Alt+F12"}"#,
            r#"{"target_window":{"title":""}}"#,
            r#"{"ocr_interval_ms":20}"#,
            r#"{"use_regex":true,"bite_text":"("}"#,
            r#"{"recast_delay_ms":850}"#,
            r#"{"subtitle_region":[5,2,1,1]}"#,
            r#"{"timeouts_ms":{"reel":-2}}"#,
            r#"{"timeouts_ms":{"bite":0}}"#,
            r#"{"timeouts_ms":{"recast":0}}"#,
            r#"{"timeouts_ms":{"recats":500}}"#,
            r#"{"use_keey":"V"}"#,
        ] {
            assert!(Settings::from_json(invalid).is_err(), "{invalid}");
        }
    }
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
            ..Settings::default()
        };
        assert_eq!(Settings::parse(legacy, Version::V1), Some(s.clone()));
        assert!(Settings::parse(legacy, Version::V2).is_none());
        assert!(Settings::parse(&format!("{legacy}\n16"), Version::V2).is_none());
        for mask in 0..16 {
            s.use_regex = mask & 2 != 0;
            let migrated = Settings::parse(&format!("{legacy}\n{mask}"), Version::V2).unwrap();
            assert_eq!(migrated, s);
            let encoded = migrated.to_json().unwrap();
            assert!(!encoded.contains('用'));
            assert_eq!(Settings::from_json(&encoded), Ok(s.clone()));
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
            Settings::from_json(&settings.to_json().unwrap()),
            Ok(settings)
        );
    }
    #[test]
    fn roundtrip() {
        let mut s = Settings::default();
        assert_eq!(Settings::from_json(&s.to_json().unwrap()), Ok(s.clone()));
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
