//! Rune owns the four views. Only the interactive launch connects to Windows.
use crate::{
    config::ConfigFile,
    controller::{Controller, key_label},
    input::{self, Target},
    platform::{Event, Platform},
    settings::{Settings, WindowChoice, item_keys},
};
use minecraft_fishing_tool::subtitle::{Image, Region};
use rune::{
    App, AppSpec, Cx, El, Env, Key, Pixels, SharedWindowSpec, TextEdit, Titlebar, Tx, WindowHandle,
    WindowOptions,
};
use std::time::{Duration, Instant};
#[cfg(test)]
mod tests;
mod view;

const MAIN: (f32, f32) = (448., 284.);
const DEBUG: (f32, f32) = (606., 556.);
const SETTINGS: (f32, f32) = (620., 600.);
const RANGE: (f32, f32) = (716., 462.);
type View = fn(&Model, &mut Cx<Model>) -> El;

fn fixed(size: (f32, f32)) -> WindowOptions {
    WindowOptions {
        min_size: Some(size),
        max_size: Some(size),
        resizable: false,
        ..Default::default()
    }
}
fn app(interactive: bool) -> App<Model> {
    let mut size = MAIN;
    let mut view: View = view::main_view;
    // The tooling build can snapshot any secondary view without connecting to a game.
    if cfg!(feature = "ui-check") && !interactive {
        (size, view) = match std::env::var("FISHING_UI_VIEW").as_deref() {
            Ok("debug") => (DEBUG, view::debug_view as View),
            Ok("settings") => (SETTINGS, view::settings_view as View),
            Ok("range") => (RANGE, view::range_view as View),
            _ => (size, view),
        };
    }
    let spec = AppSpec {
        min_size: Some(size),
        families: (
            "Segoe UI, Yu Gothic UI, Meiryo, Segoe MDL2 Assets",
            "Consolas",
        ),
        poll: Some(|s: &mut Model, _, tx| s.poll(tx)),
        on_key: Some(|s, k, _| {
            if matches!(k.key, Key::Escape) && s.ctl.active() {
                s.ctl.stop("停止しました。");
                true
            } else {
                false
            }
        }),
        ..AppSpec::new("Minecraft Fishing Tool", size, Model::offline, view)
    };
    let app = App::new(spec)
        .window_options(fixed(size))
        .tab_visits_controls(true)
        .init(move || {
            if interactive {
                Model::load()
            } else {
                Model::offline()
            }
        })
        .on_quit(|s, _| {
            s.ctl.stop("終了しました。");
            s.flush(true);
        });
    if size == MAIN {
        app.titlebar(Titlebar::new(46.).controls(false))
    } else {
        app
    }
}
pub fn run() {
    app(!rune::is_headless()).run()
}
pub fn check_startup() -> bool {
    let mut runtime = app(false).headless_runtime(MAIN, Env::new(false, 1.));
    runtime.frame(0.);
    ["debug", "settings", "range", "key", "interval", "start"]
        .iter()
        .all(|key| runtime.find(key).is_some())
}

struct Model {
    ctl: Controller,
    options: Settings,
    config: Option<ConfigFile>,
    config_error: bool,
    platform: Option<Platform>,
    interactive: bool,
    hotkey: bool,
    locked: bool,
    targets: Vec<Target>,
    selected: Option<usize>,
    menu: Option<&'static str>,
    drafts: Vec<TextEdit>,
    pending: Option<(usize, Instant)>,
    error: Option<String>,
    debug: Option<WindowHandle>,
    detail: Option<WindowHandle>,
    range: Option<WindowHandle>,
    drag: Option<Region>,
    pixels: Pixels,
    image_size: Option<(f32, f32)>,
    preview_status: &'static str,
}

impl Model {
    fn offline() -> Self {
        let options = Settings::default();
        Self {
            drafts: Self::fields(&options)
                .into_iter()
                .map(TextEdit::new)
                .collect(),
            options,
            config: None,
            config_error: false,
            ctl: Controller::default(),
            platform: None,
            interactive: false,
            hotkey: false,
            locked: false,
            targets: vec![],
            selected: None,
            menu: None,
            pending: None,
            error: None,
            debug: None,
            detail: None,
            range: None,
            drag: None,
            pixels: Pixels::new(),
            image_size: None,
            preview_status: "",
        }
    }
    fn load() -> Self {
        let mut s = Self::offline();
        s.interactive = true;
        match ConfigFile::beside_exe().and_then(|mut f| f.load().map(|options| (f, options))) {
            Ok((file, options)) => {
                s.config = Some(file);
                s.options = options;
                s.populate();
                s.bind();
                s.refresh();
            }
            Err(e) => {
                s.config_error = true;
                s.error = Some(e);
            }
        }
        s
    }
    fn fields(s: &Settings) -> [String; 13] {
        let t = s.timeouts_ms;
        let [l, u, r, b] = s.region.0.map(|v| v.to_string());
        [
            s.ocr_interval_ms.to_string(),
            s.ocr_interval_ms.to_string(),
            s.bite.clone(),
            s.delay.to_string(),
            l,
            u,
            r,
            b,
            t.first_cast.to_string(),
            t.bite.to_string(),
            t.reel.to_string(),
            t.recast.to_string(),
            t.bite_absence.to_string(),
        ]
    }
    fn populate(&mut self) {
        for (edit, value) in self.drafts.iter_mut().zip(Self::fields(&self.options)) {
            if edit.text != value {
                edit.replace_text(value);
            }
        }
    }
    fn bind(&mut self) {
        if !self.interactive {
            return;
        }
        let result = match &mut self.platform {
            Some(p) => p.rebind(self.options.stop),
            None => Platform::start(self.options.stop).map(|p| self.platform = Some(p)),
        };
        self.hotkey = result.is_ok();
        if let Err(e) = result {
            self.error = Some(e);
        }
    }
    fn refresh(&mut self) {
        if self.interactive {
            self.targets = input::candidates();
        }
        self.selected = self
            .options
            .target_window
            .as_ref()
            .and_then(|w| w.find(&self.targets));
        self.ctl = Controller::default();
        self.image_size = None;
        self.ctl.set_rules(&self.options);
        if let Some(i) = self.selected
            && self.interactive
            && !self.config_error
        {
            self.ctl
                .select(self.targets[i].clone(), self.options.clone());
            if self.ctl.monitor.is_none() {
                self.error = Some(self.ctl.notice.clone());
            }
        }
    }
    fn writable(&self) -> bool {
        !self.ctl.active() && !self.ctl.adjusting && !self.locked && !self.config_error
    }
    fn ready(&self) -> bool {
        self.writable()
            && self.hotkey
            && self.ctl.monitor.is_some()
            && self.ctl.validation.is_none()
            && self.error.is_none()
    }
    fn save(&mut self, next: Settings) -> bool {
        if self.config_error || self.locked || self.ctl.active() {
            return false;
        }
        if let Err(e) = next.compile() {
            self.error = Some(e);
            return false;
        }
        if self.options == next {
            return true;
        }
        if let Some(file) = &mut self.config
            && let Err(e) = file.save(&next)
        {
            self.error = Some(e);
            self.config_error = true;
            return false;
        }
        let old = std::mem::replace(&mut self.options, next);
        if old.stop != self.options.stop {
            self.bind();
        }
        if old.region != self.options.region && !self.ctl.adjusting {
            self.image_size = None;
            self.ctl.change(self.options.clone(), false);
        }
        if old.ocr_interval_ms != self.options.ocr_interval_ms
            && let Err(e) = self.ctl.set_ocr_interval(self.options.ocr_interval_ms)
        {
            self.error = Some(e);
        }
        if old.bite != self.options.bite || old.use_regex != self.options.use_regex {
            self.ctl.set_rules(&self.options);
        }
        true
    }
    fn edited(&mut self, i: usize) {
        if self.writable() {
            self.pending = Some((i, Instant::now()));
        }
    }
    fn finish_edit(&mut self, i: usize) {
        if self.pending.is_some_and(|(j, _)| i == j) {
            self.flush(true);
        }
    }
    fn read_edit(&self, i: usize) -> Result<Settings, String> {
        let mut next = self.options.clone();
        let raw = &self.drafts[i].text;
        let number = || {
            raw.parse::<u64>()
                .map_err(|_| "時間はミリ秒単位の整数で指定してください。".to_owned())
        };
        match i {
            0 | 1 => next.ocr_interval_ms = number()?,
            2 => next.bite = raw.clone(),
            3 => next.delay = number()?,
            4..=7 => {
                for (coord, edit) in next.region.0.iter_mut().zip(&self.drafts[4..=7]) {
                    *coord = edit
                        .text
                        .parse()
                        .map_err(|_| "範囲の各座標は0〜10000で指定してください。")?;
                }
            }
            8 => next.timeouts_ms.first_cast = number()?,
            9 => next.timeouts_ms.bite = number()?,
            10 => next.timeouts_ms.reel = number()?,
            11 => next.timeouts_ms.recast = number()?,
            12 => next.timeouts_ms.bite_absence = number()?,
            _ => unreachable!(),
        }
        next.compile()?;
        Ok(next)
    }
    fn flush(&mut self, finish: bool) -> bool {
        let Some((i, _)) = self.pending else {
            return true;
        };
        if self.drafts[i].is_composing() {
            return false;
        }
        self.pending = None;
        match self.read_edit(i) {
            Ok(next) => {
                let saved = self.save(next);
                self.populate();
                saved
            }
            Err(e) => {
                if finish {
                    self.populate();
                    self.error = Some(e);
                } else {
                    self.edited(i);
                }
                false
            }
        }
    }
    fn choose(&mut self, name: &str, index: usize) {
        self.menu = None;
        if !self.writable() || !self.flush(true) {
            return;
        }
        let mut next = self.options.clone();
        match name {
            "target" if index <= self.targets.len() => {
                next.target_window = index.checked_sub(1).map(|i| {
                    let t = &self.targets[i];
                    let duplicate = self
                        .targets
                        .iter()
                        .filter(|other| other.title == t.title)
                        .count()
                        > 1;
                    WindowChoice {
                        title: t.title.clone(),
                        pid: duplicate.then_some(t.pid),
                    }
                });
            }
            "key" => {
                if let Some(v) = item_keys().nth(index) {
                    next.key = v;
                } else {
                    return;
                }
            }
            "hotkey" if index < 7 => next.stop = index as u32 + 5,
            _ => return,
        }
        if self.save(next) && name == "target" {
            self.refresh();
        }
    }

    fn action(&mut self, name: &str, tx: &mut Tx) {
        self.menu = None;
        match name {
            "minimize" => tx.minimize(),
            "close" => tx.quit(),
            "close-range" => tx.close_window(),
            "start" if self.ctl.active() => self.ctl.stop("停止しました。"),
            "debug" | "settings" | "range" if self.flush(true) => self.open(name, tx),
            "reset-range" if self.ctl.adjusting => {
                self.drag = None;
                self.set_region(Region::default());
            }
            _ if !self.writable() || !self.flush(true) => {}
            "refresh" => self.refresh(),
            "regex" => {
                self.save(Settings {
                    use_regex: !self.options.use_regex,
                    ..self.options.clone()
                });
            }
            "reset" => {
                if self.save(Settings::default()) {
                    self.populate();
                    self.refresh();
                }
            }
            "start" if self.ready() => {
                if let Err(e) = self.ctl.begin(self.options.clone()) {
                    self.error = Some(e);
                }
            }
            _ => {}
        }
    }
    fn open(&mut self, name: &str, tx: &mut Tx) {
        let (handle, spec) = match name {
            "debug" => (
                &mut self.debug,
                SharedWindowSpec::new("debug", "デバッグ", DEBUG, view::debug_view)
                    .options(fixed(DEBUG))
                    .on_close(|s, _| {
                        s.debug = None;
                        if !s.ctl.adjusting {
                            s.image_size = None;
                        }
                        if let Some(m) = &s.ctl.monitor {
                            m.debug_preview(false);
                        }
                    }),
            ),
            "settings" => (
                &mut self.detail,
                SharedWindowSpec::new(
                    "settings",
                    "詳細設定  ・  config.json",
                    SETTINGS,
                    view::settings_view,
                )
                .options(fixed(SETTINGS))
                .on_close(|s, _| {
                    s.flush(true);
                    s.detail = None;
                    s.menu = None;
                }),
            ),
            "range" if self.writable() && self.ctl.monitor.is_some() => {
                self.drag = None;
                self.image_size = None;
                self.ctl.change(self.options.clone(), true);
                (
                    &mut self.range,
                    SharedWindowSpec::new("range", "範囲選択", RANGE, view::range_view)
                        .options(fixed(RANGE))
                        .on_close(|s, _| {
                            s.range = None;
                            s.drag = None;
                            s.image_size = None;
                            if s.ctl.adjusting {
                                s.ctl.change(s.options.clone(), false);
                            }
                        }),
                )
            }
            _ => return,
        };
        if let Some(h) = handle {
            h.focus();
        } else {
            *handle = Some(tx.open_shared_window(spec));
        }
    }
    fn set_region(&mut self, region: Region) {
        if self.ctl.adjusting
            && region.valid()
            && self.save(Settings {
                region,
                ..self.options.clone()
            })
        {
            self.populate();
        }
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Emergency => self.ctl.stop("緊急停止しました。"),
            Event::Locked => {
                self.locked = true;
                self.menu = None;
                self.ctl.stop("画面ロックのため停止しました。");
            }
            Event::Unlocked => self.locked = false,
        }
    }
    fn poll(&mut self, tx: &mut Tx) -> bool {
        if self.interactive {
            let ms = if self.ctl.monitor.is_some() { 25 } else { 100 };
            tx.wake_after(Duration::from_millis(ms));
        }
        let mut changed = false;
        if let Some(p) = &self.platform {
            let events: Vec<_> = p.events().collect();
            for e in events {
                self.event(e);
                changed = true;
            }
        }
        if self
            .pending
            .is_some_and(|(_, t)| t.elapsed() >= Duration::from_millis(500))
        {
            self.flush(false);
            changed = true;
        }
        changed | self.update_capture()
    }
    fn update_capture(&mut self) -> bool {
        if self.ctl.monitor.is_none() {
            return false;
        }
        let stamp = self.ctl.picture.as_ref().map(|p| p.frame.at);
        let active = self.ctl.active();
        self.ctl.poll();
        let mut changed = false;
        if self.ctl.monitor.is_none() || active && !self.ctl.active() {
            self.error = Some(self.ctl.notice.clone());
            changed = true;
            if self.ctl.monitor.is_none() {
                self.image_size = None;
                if let Some(r) = &self.range {
                    r.close();
                }
            }
        }
        let debug = self.debug.is_some();
        let status = self.ctl.preview_status();
        if status != self.preview_status {
            self.preview_status = status;
            changed |= debug;
        }
        let preview = self
            .ctl
            .monitor
            .as_ref()
            .and_then(|m| m.debug_preview(debug && !self.ctl.adjusting));
        let frame = self.ctl.picture.as_ref().map(|p| &p.frame);
        if let Some(image) = preview.filter(|_| debug && !self.ctl.adjusting) {
            self.upload(image);
            changed = true;
        } else if let Some(frame) = frame
            && stamp != Some(frame.at)
            && frame.full
        {
            self.upload(frame.image.clone());
            changed = true;
        }
        changed || debug && stamp != self.ctl.picture.as_ref().map(|p| p.frame.at)
    }
    fn upload(&mut self, mut image: Image) {
        // D3D's BGRA capture is opaque. Rune expects tightly packed RGBA.
        for p in image.pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        self.image_size = Some((image.width as f32, image.height as f32));
        self.pixels
            .set(image.width as u32, image.height as u32, image.pixels);
    }
}
