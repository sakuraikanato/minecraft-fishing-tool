use crate::{
    capture::{Monitor, Reading, now},
    input::Target,
    matching::{NAMES, Rules},
    ocr::normalize,
    settings::Settings,
};
use minecraft_fishing_tool::fishing::{Action, BREAK, Fishing, State};
use std::collections::VecDeque;
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

#[derive(Default)]
pub struct Controller {
    pub target: Option<Target>,
    pub monitor: Option<Monitor>,
    pub picture: Option<Reading>,
    pub machine: Fishing,
    pub notice: String,
    pub validation: Option<String>,
    rules: Option<Rules>,
    pub adjusting: bool,
    pub history: VecDeque<String>,
    size: (u32, u32, u32),
    started_at: u64,
    settings: Settings,
    generation: u64,
    last_good: u64,
    last_words: Vec<String>,
}
fn timestamp() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}
#[cfg(feature = "test-build")]
fn log_ocr(raw: &[String], matches: &[(&str, [bool; 4])]) {
    let rows = raw
        .iter()
        .zip(matches)
        .map(|(text, (normalized, hit))| {
            let labels = NAMES
                .iter()
                .zip(hit)
                .filter_map(|(name, matched)| if *matched { Some(*name) } else { None })
                .collect::<Vec<_>>();
            let label = if labels.is_empty() {
                "一致なし".to_owned()
            } else {
                labels.join(",")
            };
            format!("{text:?} => {normalized:?} [{label}]")
        })
        .collect::<Vec<_>>();
    println!("[OCR] 原文={raw:?} | 判定=[{}]", rows.join("; "));
}
impl Controller {
    #[cfg(test)]
    pub fn fixture(target: Target) -> Self {
        let size = target.size().unwrap();
        Self {
            monitor: Some(Monitor::fixture()),
            target: Some(target),
            size,
            ..Self::default()
        }
    }
    pub fn active(&self) -> bool {
        self.machine.state != State::Idle
    }
    pub fn preview_status(&self) -> &'static str {
        if self.monitor.is_none() {
            return "";
        }
        let Some(reading) = &self.picture else {
            return "映像待ち";
        };
        if now().saturating_sub(reading.frame.at) > 500 {
            return "映像停止・再検索してください";
        }
        if reading.frame.full {
            return "範囲調整中";
        }
        if reading.words.is_empty() {
            return "映像受信中・文字未検出";
        }
        "文字を検出"
    }
    pub fn select(&mut self, target: Target, settings: Settings) {
        *self = Self::default();
        self.set_rules(&settings);
        if let Err(e) = target.check() {
            self.notice = e.into();
            return;
        }
        let Some(size) = target.size() else {
            self.notice = "ウィンドウを広げて再選択してください。".into();
            return;
        };
        self.size = size;
        self.monitor = Some(Monitor::open(
            target.clone(),
            settings.region,
            settings.ocr_interval_ms,
        ));
        self.target = Some(target);
        self.settings = settings;
        self.notice = "字幕を確認し、竿を持って「開始」を押してください。".into();
    }
    pub fn set_rules(&mut self, settings: &Settings) {
        (self.rules, self.validation) = match settings.compile() {
            Ok(rules) => (Some(rules), None),
            Err(reason) => (None, Some(reason)),
        };
        self.last_words.clear();
    }
    pub fn set_ocr_interval(&mut self, interval_ms: u64) -> Result<(), String> {
        if !(50..=300).contains(&interval_ms) {
            return Err("OCR間隔は50〜300ミリ秒で指定してください。".into());
        }
        self.settings.ocr_interval_ms = interval_ms;
        self.picture = None;
        self.renew();
        Ok(())
    }
    pub fn change(&mut self, settings: Settings, adjusting: bool) {
        self.set_rules(&settings);
        self.adjusting = adjusting;
        self.settings = settings;
        self.picture = None;
        self.renew();
    }
    fn renew(&mut self) {
        if let Some(m) = &self.monitor {
            self.generation = m.configure(
                self.settings.region,
                self.adjusting,
                self.settings.ocr_interval_ms,
            )
        }
    }
    pub fn stop(&mut self, why: &str) {
        self.machine.stop();
        self.renew();
        self.notice = why.into();
    }
    pub fn begin(&mut self, settings: Settings) -> Result<(), String> {
        if self.active() || self.adjusting {
            return Err("先に停止または範囲調整を完了してください。".into());
        }
        let rules = settings.compile()?;
        self.target
            .as_ref()
            .ok_or("対象を選択してください。")?
            .check()?;
        if self.monitor.is_none() {
            return Err("対象を再選択してください。".into());
        }
        self.settings = settings;
        self.rules = Some(rules);
        self.validation = None;
        self.renew();
        self.started_at = now();
        self.last_good = self.started_at;
        self.machine = Fishing::with_timeouts(
            self.started_at,
            self.settings.delay,
            self.settings.timeouts_ms,
        );
        self.last_words.clear();
        self.notice = "ゲーム内で手動で投げてください。最初の投げ字幕を待っています。".into();
        Ok(())
    }
    fn guard(&self) -> Result<(), &'static str> {
        let t = self.target.as_ref().ok_or("対象がありません。")?;
        t.check()?;
        if t.size() != Some(self.size) {
            return Err("サイズが変更されました。再検索してください。");
        }
        let at = self.monitor.as_ref().ok_or("映像なし")?.last_frame();
        // The user can start while capture is still opening. Only fresh
        // readings from the new generation can trigger an action.
        if at <= self.started_at {
            if now().saturating_sub(self.started_at) > 1500 {
                return Err("映像を取得できません。ウィンドウ表示にして再検索してください。");
            }
        } else if now().saturating_sub(at) > 500 {
            return Err("映像が500ミリ秒以上停止しました。");
        }
        Ok(())
    }
    pub fn tick(&mut self) -> Result<(), String> {
        let Some(m) = &self.monitor else {
            return Ok(());
        };
        let incoming = match m.take() {
            Ok(r) => r,
            Err(e) => {
                self.monitor = None;
                self.picture = None;
                self.adjusting = false;
                return Err(e);
            }
        };
        let time = now();
        if self.active() {
            self.guard()?;
            if time.saturating_sub(self.last_good) > 1500 {
                return Err("OCRが追いつきません。字幕の範囲を狭めてください。".into());
            }
        }
        let Some(reading) = incoming else {
            return Ok(());
        };
        if reading.frame.generation != self.generation {
            return Ok(());
        }
        let at = reading.frame.at;
        if reading.frame.full {
            self.picture = Some(reading);
            return Ok(());
        }
        let words = reading
            .words
            .iter()
            .map(|s| normalize(s))
            .collect::<Vec<_>>();
        let previous = self.machine.state;
        let mut rows = words
            .iter()
            .map(|s| {
                (
                    s.as_str(),
                    self.rules.as_ref().map_or([false; 4], |r| r.check(s)),
                )
            })
            .collect::<Vec<_>>();
        #[cfg(feature = "test-build")]
        log_ocr(&reading.words, &rows);
        if self.active() {
            // Show the raw transcript, but label only events used by this state.
            for (_, hit) in &mut rows {
                for (i, flag) in hit.iter_mut().enumerate() {
                    *flag &= i == BREAK || previous.expected() == Some(i);
                }
            }
        }
        let mut action = Action::None;
        let mut confirmed = None;
        if self.active() && at > self.started_at && time.saturating_sub(at) <= 350 {
            self.last_good = time;
            action = self.machine.observe(at, time, &rows);
            confirmed = self.machine.confirmed_row;
        }
        if self.last_words != words || confirmed.is_some() {
            for (index, ((word, raw), (_, hit))) in
                words.iter().zip(&reading.words).zip(&rows).enumerate()
            {
                let newly = if confirmed == Some(index) {
                    hit.iter().position(|&flag| flag)
                } else {
                    None
                };
                if self.last_words.contains(word) && newly.is_none() {
                    continue;
                }
                let mark = if let Some(i) = newly {
                    format!("◆ {}", NAMES[i])
                } else if let Some(i) = hit.iter().position(|&matched| matched) {
                    format!("◇ {}", NAMES[i])
                } else {
                    String::new()
                };
                self.history
                    .push_front(format!("{}   {mark} {raw}", timestamp()));
            }
            self.history.truncate(100);
            self.last_words = words;
        }
        self.picture = Some(reading);
        match action {
            Action::Use => {
                self.guard()?;
                if now().saturating_sub(at) > 350 {
                    return Err("認識結果が古いため停止しました。".into());
                }
                self.target
                    .as_ref()
                    .unwrap()
                    .send(self.settings.key, self.size)?;
                let next = if self.machine.state == State::Reel {
                    "回収操作を送信しました。設定時間後に1回投げ直します。"
                } else {
                    "投げ直しを送信しました。投げ字幕を確認します。"
                };
                self.notice = format!(
                    "{}   {} ・ {next}",
                    timestamp(),
                    key_label(self.settings.key)
                );
            }
            Action::Stop(s) => return Err(s.into()),
            Action::None if previous != self.machine.state => {
                self.notice = match self.machine.state {
                    State::Waiting if confirmed.is_none() => {
                        "投げ字幕が確認できないため、食いつき待ちに戻りました。"
                    }
                    State::Waiting => "メニュー操作や持ち替えの前に停止してください。",
                    State::Reel => "食いつきを確認できません。キーを送らず次の字幕を待ちます。",
                    State::Delay if confirmed.is_none() => {
                        "回収字幕の待ち時間を超えました。予定時刻に投げ直します。"
                    }
                    State::Delay => "回収を確認しました。投げ直しまで待ちます。",
                    State::Recast => "キーを送らず、投げ字幕を待っています。",
                    _ => unreachable!(),
                }
                .into()
            }
            _ => {}
        }
        Ok(())
    }
    pub fn poll(&mut self) {
        if let Err(e) = self.tick() {
            self.stop(&e);
            if self
                .target
                .as_ref()
                .is_some_and(|t| t.size() != Some(self.size) || t.check().is_err())
                || self.monitor.as_ref().is_some_and(|m| m.last_frame() == 0)
            {
                self.monitor = None;
                self.picture = None;
                self.adjusting = false;
            }
        }
    }
}
pub fn key_label(key: u8) -> String {
    match key {
        crate::input::RIGHT_CLICK => "右クリック".into(),
        crate::input::LEFT_CLICK => "左クリック".into(),
        _ => (key as char).to_string(),
    }
}
