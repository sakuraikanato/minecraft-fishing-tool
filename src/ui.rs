use crate::{
    config::ConfigFile,
    controller::{Controller, key_label},
    input::{self, Target, text, wide},
    matching,
    settings::{Settings, WindowChoice},
};
use minecraft_fishing_tool::subtitle::Region;
use std::{
    cell::RefCell,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
        UI::{
            Controls::{Dialogs::*, EM_SETLIMITTEXT},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    w,
};

const SELECT: u32 = 100;
const REFRESH: u32 = 101;
const ADJUST: u32 = 102;
const RESET_BOX: u32 = 103;
const HISTORY: u32 = 104;
const KEY: u32 = 105;
const DELAY: u32 = 106;
const STOPKEY: u32 = 107;
const OCR_INTERVAL: u32 = 108;
const START: u32 = 109;
const STOP: u32 = 110;
const SAVE: u32 = 111;
const RESET: u32 = 112;
const LICENSE: u32 = 113;
const BACK: u32 = 114;
const EXPORT: u32 = 115;
const DOC: u32 = 116;
const RELOAD: u32 = 117;
const WORD: u32 = 120;
const REGEX: u32 = 130;
const KEYS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789\x01\0";
const WIDTH: i32 = 740;
const HEIGHT: i32 = 596;
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const CLASS: *const u16 = w!("MinecraftFishingTool.App");
const NOTICE: &str = include_str!("../assets/NOTICES.txt");
const PREVIEW: [i32; 4] = [20, 145, 340, 128];
const BIG: [i32; 4] = [20, 145, 700, 298];
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}
fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let b = CreateSolidBrush(color);
        FillRect(dc, &r, b);
        DeleteObject(b);
    }
}
fn fatal(msg: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(msg).as_ptr(),
            w!("Minecraft Fishing Tool"),
            MB_ICONERROR,
        );
    }
}
fn control(h: HWND, id: u32) -> HWND {
    unsafe { GetDlgItem(h, id as i32) }
}
fn write(h: HWND, id: u32, s: &str) {
    unsafe {
        SetWindowTextW(control(h, id), wide(s).as_ptr());
    }
}
fn choose(h: HWND, id: u32, i: usize) {
    unsafe {
        SendMessageW(control(h, id), CB_SETCURSEL, i, 0);
    }
}
fn selection(h: HWND, id: u32) -> usize {
    unsafe { SendMessageW(control(h, id), CB_GETCURSEL, 0, 0) as usize }
}
fn add(h: HWND, id: u32, s: &str) {
    unsafe {
        SendMessageW(control(h, id), CB_ADDSTRING, 0, wide(s).as_ptr() as isize);
    }
}
fn show(h: HWND, id: u32, yes: bool) {
    unsafe {
        ShowWindow(control(h, id), if yes { SW_SHOWNA } else { SW_HIDE });
    }
}
fn scale(v: i32, dpi: u32) -> i32 {
    (v * dpi as i32 + 48) / 96
}
fn outer_size(dpi: u32) -> (i32, i32) {
    let mut r = rect(0, 0, scale(WIDTH, dpi), scale(HEIGHT, dpi));
    unsafe {
        AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi);
    }
    (r.right - r.left, r.bottom - r.top)
}
struct Widget {
    id: u32,
    bounds: [i32; 4],
}
struct App {
    h: HWND,
    dpi: u32,
    fonts: [HFONT; 3],
    widgets: Vec<Widget>,
    ctl: Controller,
    options: Settings,
    config: Option<ConfigFile>,
    config_error: Option<String>,
    targets: Vec<Target>,
    hotkey: bool,
    session: bool,
    locked: bool,
    license: bool,
    testing: bool,
    drag: Option<([i32; 2], [i32; 2])>,
    history: String,
    last_status: String,
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.h, 1);
            }
            if self.session {
                WTSUnRegisterSessionNotification(self.h);
            }
            for font in self.fonts {
                DeleteObject(font);
            }
        }
    }
}
impl App {
    fn new(h: HWND, testing: bool) -> Self {
        let dpi = unsafe { GetDpiForWindow(h) };
        let mut app = Self {
            h,
            dpi,
            fonts: [null_mut(); 3],
            widgets: vec![],
            ctl: Controller::default(),
            options: Settings::default(),
            config: None,
            config_error: None,
            targets: vec![],
            hotkey: false,
            session: !testing
                && unsafe { WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) != 0 },
            locked: false,
            license: false,
            testing,
            drag: None,
            history: String::new(),
            last_status: String::new(),
        };
        let combo = CBS_DROPDOWNLIST as u32 | WS_VSCROLL;
        let edit = WS_BORDER | ES_AUTOHSCROLL as u32;
        let readonly =
            WS_BORDER | WS_VSCROLL | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32;
        for (id, b) in [
            (SELECT, [20, 78, 586, 260]),
            (KEY, [20, 311, 136, 340]),
            (DELAY, [166, 311, 130, 310]),
            (STOPKEY, [306, 311, 155, 260]),
        ] {
            app.widget(id, "COMBOBOX", "", combo, b);
        }
        app.widget(
            OCR_INTERVAL,
            "EDIT",
            "",
            edit | ES_NUMBER as u32,
            [471, 311, 100, 29],
        );
        for (id, title, b) in [
            (REFRESH, "再検索", [616, 77, 104, 30]),
            (ADJUST, "範囲調整", [578, 110, 76, 28]),
            (RESET_BOX, "初期範囲", [657, 110, 63, 28]),
            (RELOAD, "設定を再読込", [280, 535, 150, 40]),
            (START, "開始", [448, 535, 144, 40]),
            (STOP, "停止", [600, 535, 120, 40]),
            (SAVE, "保存", [584, 309, 64, 30]),
            (RESET, "初期化", [654, 309, 66, 30]),
            (LICENSE, "ライセンス", [604, 14, 116, 29]),
            (BACK, "戻る", [600, 535, 120, 40]),
            (EXPORT, "テキストを保存", [410, 535, 180, 40]),
        ] {
            app.widget(id, "BUTTON", title, BS_PUSHBUTTON as u32, b)
        }
        app.widget(WORD, "EDIT", "", edit, [20, 379, 348, 29]);
        app.widget(
            REGEX,
            "BUTTON",
            "正規表現",
            BS_AUTOCHECKBOX as u32,
            [274, 349, 94, 26],
        );
        app.widget(HISTORY, "EDIT", "", readonly, [374, 145, 346, 128]);
        app.widget(DOC, "EDIT", "", readonly, [20, 68, 700, 447]);
        for key in KEYS {
            add(h, KEY, &key_label(*key));
        }
        for d in 3..=20 {
            add(h, DELAY, &format!("{:.1} 秒", d as f32 / 10.0))
        }
        for n in 5..=11 {
            add(h, STOPKEY, &format!("Ctrl + Alt + F{n}"))
        }
        unsafe {
            SendMessageW(control(h, WORD), EM_SETLIMITTEXT, matching::LIMIT, 0);
            SendMessageW(control(h, OCR_INTERVAL), EM_SETLIMITTEXT, 3, 0);
        }
        app.layout();
        if testing {
            app.populate();
        } else if let Err(error) = app.reload_config() {
            app.config_error = Some(error);
            app.populate();
            app.refresh();
        }
        app.visible();
        app.sync();
        app
    }
    fn widget(&mut self, id: u32, class: &str, title: &str, style: u32, bounds: [i32; 4]) {
        unsafe {
            let child = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(title).as_ptr(),
                style | WS_CHILD | WS_TABSTOP,
                0,
                0,
                0,
                0,
                self.h,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!child.is_null(), "control {id}");
        }
        self.widgets.push(Widget { id, bounds });
    }
    fn s(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
    fn area(&self, b: [i32; 4]) -> RECT {
        let [x, y, w, h] = b.map(|v| self.s(v));
        rect(x, y, w, h)
    }
    fn layout(&mut self) {
        unsafe {
            let old = self.fonts;
            self.fonts = [(15, 400), (16, 600), (21, 600)].map(|(n, b)| {
                CreateFontW(
                    -self.s(n),
                    0,
                    0,
                    0,
                    b,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    w!("Yu Gothic UI"),
                )
            });
            for item in &self.widgets {
                let h = control(self.h, item.id);
                let [x, y, w, hgt] = item.bounds.map(|v| self.s(v));
                SendMessageW(h, WM_SETFONT, self.fonts[0] as usize, 1);
                MoveWindow(h, x, y, w, hgt, 1);
            }
            for f in old {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
    fn reload_config(&mut self) -> Result<(), String> {
        if self.config.is_none() {
            self.config = Some(ConfigFile::beside_exe()?);
        }
        let options = self.config.as_mut().unwrap().load()?;
        self.options = options;
        self.config_error = None;
        self.populate();
        if self.testing {
            self.ctl.change(self.options.clone(), false);
        } else {
            self.refresh();
        }
        Ok(())
    }
    fn populate(&mut self) {
        write(self.h, WORD, &self.options.bite);
        unsafe {
            SendMessageW(
                control(self.h, REGEX),
                BM_SETCHECK,
                usize::from(self.options.use_regex),
                0,
            );
        }
        self.ctl.set_rules(&self.options);
        choose(
            self.h,
            KEY,
            KEYS.iter()
                .position(|k| *k == self.options.key)
                .unwrap_or(10),
        );
        choose(self.h, DELAY, (self.options.delay / 100 - 3) as usize);
        choose(self.h, STOPKEY, (self.options.stop - 5) as usize);
        write(
            self.h,
            OCR_INTERVAL,
            &self.options.ocr_interval_ms.to_string(),
        );
        self.bind();
    }
    fn bind(&mut self) {
        if self.testing {
            return;
        }
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.h, 1);
            }
            self.hotkey = RegisterHotKey(
                self.h,
                1,
                MOD_ALT | MOD_CONTROL | MOD_NOREPEAT,
                VK_F1 as u32 + self.options.stop - 1,
            ) != 0;
        }
    }
    fn read(&self) -> Settings {
        Settings {
            key: *KEYS.get(selection(self.h, KEY)).unwrap_or(&b'K'),
            delay: (selection(self.h, DELAY).min(17) as u64 + 3) * 100,
            ocr_interval_ms: text(control(self.h, OCR_INTERVAL)).parse().unwrap_or(0),
            stop: selection(self.h, STOPKEY).min(6) as u32 + 5,
            region: self.options.region,
            target_window: self.options.target_window.clone(),
            timeouts_ms: self.options.timeouts_ms,
            bite: text(control(self.h, WORD)),
            use_regex: unsafe { SendMessageW(control(self.h, REGEX), BM_GETCHECK, 0, 0) != 0 },
        }
    }
    fn visible(&self) {
        for item in &self.widgets {
            let visible = match item.id {
                DOC | BACK | EXPORT => self.license,
                SELECT | REFRESH | ADJUST | RESET_BOX => !self.license,
                _ => !self.license && !self.ctl.adjusting,
            };
            show(self.h, item.id, visible);
        }
        write(
            self.h,
            ADJUST,
            if self.ctl.adjusting {
                "取消"
            } else {
                "範囲調整"
            },
        );
        unsafe {
            InvalidateRect(self.h, null(), 0);
        }
    }
    fn sync(&mut self) {
        let active = self.ctl.active();
        let source = self.ctl.monitor.is_some();
        let ready = source
            && self.config_error.is_none()
            && self.ctl.validation.is_none()
            && self.hotkey
            && self.session
            && !self.locked
            && !self.ctl.adjusting;
        for item in &self.widgets {
            let enabled = match item.id {
                START => ready && !active,
                SAVE => !active && self.config_error.is_none() && self.ctl.validation.is_none(),
                STOP => active,
                ADJUST => source && !active,
                _ => !active,
            };
            unsafe {
                let h = control(self.h, item.id);
                if (IsWindowEnabled(h) != 0) != enabled {
                    EnableWindow(h, enabled as i32);
                }
            }
        }
        let log = self
            .ctl
            .history
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\r\n");
        if log != self.history {
            write(self.h, HISTORY, &log);
            self.history = log;
        }
        let caption = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.ctl.notice,
            self.ctl.machine.state.label(),
            self.ctl.machine.cycles,
            self.config_error
                .as_deref()
                .or(self.ctl.validation.as_deref())
                .unwrap_or(""),
            self.location(),
            self.ctl.preview_status(),
            self.hotkey,
            self.options.stop,
            self.options.use_regex
        );
        if caption != self.last_status {
            self.last_status = caption;
            unsafe {
                InvalidateRect(self.h, null(), 0);
            }
        }
    }
    fn location(&self) -> &'static str {
        match &self.ctl.target {
            None => "未選択",
            Some(t) if unsafe { IsWindow(t.handle()) == 0 } => "終了",
            Some(t) if unsafe { IsIconic(t.handle()) != 0 } => "最小化",
            Some(t) if t.foreground() => "前面",
            _ => "背面",
        }
    }
    fn refresh(&mut self) {
        self.ctl = Controller::default();
        self.ctl.set_rules(&self.options);
        self.targets = input::candidates();
        unsafe {
            SendMessageW(control(self.h, SELECT), CB_RESETCONTENT, 0, 0);
        }
        add(
            self.h,
            SELECT,
            if self.targets.is_empty() {
                "Minecraft Java版を起動して「再検索」"
            } else {
                "対象ウィンドウを選択してください"
            },
        );
        for t in &self.targets {
            add(self.h, SELECT, &format!("{}    (PID {})", t.title, t.pid));
        }
        if let Some(index) = self
            .options
            .target_window
            .as_ref()
            .and_then(|w| w.find(&self.targets))
        {
            choose(self.h, SELECT, index + 1);
            self.ctl
                .select(self.targets[index].clone(), self.options.clone());
        } else {
            choose(self.h, SELECT, 0);
            self.ctl.notice = if self.options.target_window.is_some() {
                "設定した対象を特定できません。ウィンドウを選択してください。"
            } else {
                "対象を選択すると、入力を送らずに字幕をプレビューします。"
            }
            .into();
        }
        self.visible();
    }
    fn set_region(&mut self, region: Region, adjusting: bool) {
        self.options.region = region;
        self.drag = None;
        self.ctl.change(self.options.clone(), adjusting);
        self.ctl.notice = "字幕が枠に収まったら「開始」を押してください。".into();
        self.visible();
    }
    fn command(&mut self, id: u32, event: u32) {
        if self.ctl.active() && id != STOP {
            return;
        }
        match id {
            SELECT if event == CBN_SELCHANGE => {
                self.ctl = Controller::default();
                self.ctl.set_rules(&self.options);
                if let Some(t) = self.targets.get(selection(self.h, SELECT).wrapping_sub(1)) {
                    let duplicate = self
                        .targets
                        .iter()
                        .filter(|other| other.title == t.title)
                        .count()
                        > 1;
                    self.options.target_window = Some(WindowChoice {
                        title: t.title.clone(),
                        pid: duplicate.then_some(t.pid),
                    });
                    self.ctl.select(t.clone(), self.options.clone());
                } else {
                    self.options.target_window = None;
                }
                self.visible();
            }
            REFRESH => self.refresh(),
            KEY | DELAY | STOPKEY if event == CBN_SELCHANGE => self.changed(),
            OCR_INTERVAL if event == EN_CHANGE => {
                self.changed();
                if self.ctl.validation.is_none()
                    && let Err(error) = self.ctl.set_ocr_interval(self.options.ocr_interval_ms)
                {
                    self.ctl.notice = error;
                }
            }
            WORD if event == EN_CHANGE => self.changed(),
            REGEX if event == BN_CLICKED => self.changed(),
            ADJUST => self.set_region(self.options.region, !self.ctl.adjusting),
            RESET_BOX => self.set_region(Region::default(), false),
            RELOAD if event == BN_CLICKED => {
                if let Err(error) = self.reload_config() {
                    self.config_error = Some(error);
                } else if self.options.target_window.is_none() || self.ctl.monitor.is_some() {
                    self.ctl.notice = "config.json を読み込みました。".into();
                }
            }
            SAVE if event == BN_CLICKED && self.config_error.is_none() => {
                let settings = self.read();
                if let Some(file) = self.config.as_mut() {
                    self.ctl.notice = match file.save(&settings) {
                        Ok(()) => "config.json に保存しました。".into(),
                        Err(e) => e,
                    };
                }
            }
            RESET => {
                self.options = Settings::default();
                self.ctl = Controller::default();
                choose(self.h, SELECT, 0);
                self.populate();
                self.set_region(Region::default(), false);
                self.ctl.notice = "初期値に戻しました。保存すると次回起動にも反映されます。".into()
            }
            START
                if event == BN_CLICKED
                    && self.config_error.is_none()
                    && self.hotkey
                    && self.session
                    && !self.locked =>
            {
                if let Err(why) = self.ctl.begin(self.read()) {
                    self.ctl.notice = why;
                }
            }
            STOP => self
                .ctl
                .stop("停止しました。未送信の操作を取り消しました。"),
            LICENSE | BACK => {
                self.license = id == LICENSE;
                if self.license {
                    write(
                        self.h,
                        DOC,
                        &NOTICE.replace("\r\n", "\n").replace('\n', "\r\n"),
                    );
                }
                self.visible();
            }
            EXPORT => self.export(),
            _ => {}
        }
        self.sync();
    }
    fn changed(&mut self) {
        let next = self.read();
        let binding = next.stop != self.options.stop;
        self.options = next;
        if binding {
            self.bind()
        }
        self.ctl.set_rules(&self.options);
        self.ctl.notice = "設定を変更しました。次回も使うには「保存」を押してください。".into();
    }
    fn export(&self) {
        let mut buf = [0u16; 1024];
        let initial = wide("FishingTool-Licenses.txt");
        buf[..initial.len()].copy_from_slice(&initial);
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.h,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            lpstrDefExt: w!("txt"),
            ..Default::default()
        };
        if unsafe { GetSaveFileNameW(&mut ofn) } != 0 {
            let path =
                String::from_utf16_lossy(&buf[..buf.iter().position(|u| *u == 0).unwrap_or(0)]);
            if let Err(e) = std::fs::write(path, NOTICE) {
                fatal(&e.to_string())
            }
        }
    }
    fn timer(&mut self) {
        let was = self.ctl.adjusting;
        let prev = self.ctl.picture.as_ref().map(|r| r.frame.at);
        self.ctl.poll();
        if was != self.ctl.adjusting {
            self.visible()
        }
        if prev != self.ctl.picture.as_ref().map(|r| r.frame.at) && !self.license {
            unsafe {
                InvalidateRect(self.h, &self.area(if was { BIG } else { PREVIEW }), 0);
            }
        }
        self.sync();
    }
    fn image_rect(&self) -> Option<RECT> {
        let img = &self.ctl.picture.as_ref()?.frame.image;
        let r = self.area(if self.ctl.adjusting { BIG } else { PREVIEW });
        let k = ((r.right - r.left) as f64 / img.width as f64)
            .min((r.bottom - r.top) as f64 / img.height as f64);
        let w = (img.width as f64 * k) as i32;
        let h = (img.height as f64 * k) as i32;
        Some(rect(
            (r.left + r.right - w) / 2,
            (r.top + r.bottom - h) / 2,
            w,
            h,
        ))
    }
    fn mouse(&mut self, msg: u32, l: LPARAM) {
        if !self.ctl.adjusting {
            return;
        }
        let Some(r) = self.image_rect() else { return };
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        let p = [x.clamp(r.left, r.right), y.clamp(r.top, r.bottom)];
        if msg == WM_LBUTTONDOWN && p == [x, y] {
            unsafe {
                SetCapture(self.h);
            }
            self.drag = Some((p, p));
        }
        if let Some((a, b)) = self.drag.as_mut() {
            *b = p;
            if msg == WM_LBUTTONUP {
                let norm = |v: [i32; 2]| {
                    [
                        ((v[0] - r.left) * 10000 / (r.right - r.left)) as u32,
                        ((v[1] - r.top) * 10000 / (r.bottom - r.top)) as u32,
                    ]
                };
                let [x, y] = norm(*a);
                let [u, v] = norm(*b);
                let region = Region([x.min(u), y.min(v), x.max(u), y.max(v)]);
                self.drag = None;
                unsafe {
                    ReleaseCapture();
                }
                if region.valid() {
                    self.set_region(region, false);
                }
            }
            unsafe {
                InvalidateRect(self.h, &self.area(BIG), 0);
            }
        }
    }
    fn paint(&self, dc: HDC) {
        let ink = rgb(22, 44, 57);
        let muted = rgb(69, 90, 102);
        let accent = rgb(0, 103, 97);
        let panel = rgb(242, 246, 248);
        let label = |x, y, w, h, font: usize, color, s: &str| {
            let mut r = self.area([x, y, w, h]);
            let t = wide(s);
            unsafe {
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, color);
                let old = SelectObject(dc, self.fonts[font]);
                DrawTextW(
                    dc,
                    t.as_ptr(),
                    -1,
                    &mut r,
                    DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
                SelectObject(dc, old);
            }
        };
        fill(dc, self.area([0, 0, WIDTH, HEIGHT]), panel);
        fill(dc, self.area([0, 0, WIDTH, 54]), rgb(255, 255, 255));
        fill(dc, self.area([20, 15, 4, 25]), accent);
        label(
            34,
            8,
            340,
            38,
            2,
            ink,
            if self.license {
                "ライセンス"
            } else {
                "Fishing Tool"
            },
        );
        if self.license {
            return;
        }
        label(
            195,
            10,
            395,
            34,
            0,
            muted,
            "Java Edition    /    日本語字幕 ・ 非AI OCR",
        );
        label(20, 54, 700, 24, 0, muted, "対象ウィンドウ");
        label(
            20,
            109,
            330,
            30,
            1,
            ink,
            if self.ctl.adjusting {
                "字幕が収まる範囲をドラッグしてください"
            } else {
                "字幕プレビュー"
            },
        );
        if !self.ctl.adjusting {
            label(150, 109, 220, 30, 0, muted, self.ctl.preview_status());
            label(374, 109, 80, 30, 1, ink, "認識履歴");
            label(454, 109, 122, 30, 0, muted, "◇ 候補   ◆ 確定");
        }
        let preview = self.area(if self.ctl.adjusting { BIG } else { PREVIEW });
        fill(dc, preview, rgb(26, 51, 64));
        if let (Some(reading), Some(r)) = (&self.ctl.picture, self.image_rect()) {
            let img = &reading.frame.image;
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biWidth = img.width as i32;
            bmi.bmiHeader.biHeight = -(img.height as i32);
            unsafe {
                // Preserve thin strokes in the scaled preview. OCR always uses
                // the original, unscaled BGRA pixels.
                SetStretchBltMode(dc, HALFTONE);
                SetBrushOrgEx(dc, 0, 0, null_mut());
                StretchDIBits(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    0,
                    0,
                    img.width as i32,
                    img.height as i32,
                    img.pixels.as_ptr().cast(),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                if self.ctl.adjusting {
                    let (p, q) = self.drag.unwrap_or_else(|| {
                        let [x, y, u, v] = self
                            .options
                            .region
                            .pixels((r.right - r.left) as u32, (r.bottom - r.top) as u32);
                        (
                            [r.left + x as i32, r.top + y as i32],
                            [r.left + u as i32, r.top + v as i32],
                        )
                    });
                    let brush = CreateSolidBrush(rgb(80, 255, 206));
                    FrameRect(
                        dc,
                        &RECT {
                            left: p[0].min(q[0]),
                            top: p[1].min(q[1]),
                            right: p[0].max(q[0]),
                            bottom: p[1].max(q[1]),
                        },
                        brush,
                    );
                    DeleteObject(brush);
                }
            }
        } else {
            label(
                37,
                190,
                305,
                34,
                0,
                rgb(218, 236, 241),
                if self.ctl.monitor.is_some() {
                    "映像を待っています…"
                } else {
                    "Minecraft を選択してください"
                },
            );
        }
        if self.ctl.adjusting {
            label(
                20,
                458,
                695,
                32,
                0,
                ink,
                "手動で投げて字幕の位置を確認し、複数行が入るように囲んでください。離すと適用します。",
            );
            return;
        }
        for (x, s) in [
            (20, "アイテムの使用"),
            (166, "投げ直しまで"),
            (306, "緊急停止キー"),
            (471, "OCR間隔 (ms)"),
        ] {
            label(x, 282, 190, 26, 0, muted, s)
        }
        label(20, 349, 244, 26, 0, muted, "食いつきの字幕");
        label(
            382,
            349,
            338,
            26,
            0,
            muted,
            "投げ・回収・破損は自動で判定します。",
        );
        label(
            382,
            379,
            338,
            29,
            0,
            muted,
            if self.options.use_regex {
                "正規表現の例　沈(む|んだ) で「沈む」「沈んだ」"
            } else {
                "部分一致の例　「沈む」で「浮きが沈む」に一致"
            },
        );
        let issue = if let Some(reason) = self
            .config_error
            .as_deref()
            .or(self.ctl.validation.as_deref())
        {
            reason
        } else if !self.hotkey {
            "停止キーを登録できません。別のキーを選択してください。"
        } else if !self.session {
            "セッション監視を開始できません。"
        } else {
            &self.ctl.notice
        };
        fill(dc, self.area([20, 423, 700, 96]), rgb(221, 241, 237));
        label(34, 429, 404, 28, 1, accent, self.ctl.machine.state.label());
        let location = self.location();
        label(
            444,
            429,
            270,
            28,
            0,
            muted,
            &format!(
                "Minecraft  {}    /    完了 {} 回",
                location, self.ctl.machine.cycles
            ),
        );
        label(34, 457, 672, 27, 0, ink, issue);
        label(
            34,
            484,
            672,
            27,
            0,
            muted,
            &format!(
                "ゲームの「アイテムの使用」を {} に設定    ・    停止   Ctrl + Alt + F{}",
                key_label(self.options.key),
                self.options.stop
            ),
        );
        label(20, 539, 254, 32, 0, muted, "竿を持ち、最初の1投は手動で。");
    }
}

unsafe extern "system" fn window_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut paint);
                APP.with(|cell| {
                    if let Ok(a) = cell.try_borrow()
                        && let Some(app) = a.as_ref()
                    {
                        app.paint(dc)
                    }
                });
                EndPaint(h, &paint);
                return 0;
            }
            WM_CLOSE => {
                DestroyWindow(h);
                return 0;
            }
            WM_DESTROY => {
                KillTimer(h, 1);
                APP.with(|c| {
                    if let Ok(mut a) = c.try_borrow_mut() {
                        a.take();
                    }
                });
                PostQuitMessage(0);
                return 0;
            }
            WM_COMMAND | WM_HOTKEY | WM_TIMER | WM_WTSSESSION_CHANGE | WM_DPICHANGED
            | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE => {
                APP.with(|cell| {
                    let Ok(mut app) = cell.try_borrow_mut() else {
                        return;
                    };
                    let Some(a) = app.as_mut() else { return };
                    match msg {
                        WM_COMMAND => a.command((w & 65535) as u32, (w >> 16) as u32),
                        WM_TIMER => a.timer(),
                        WM_HOTKEY => {
                            a.ctl.stop("緊急停止しました。");
                            a.sync()
                        }
                        WM_WTSSESSION_CHANGE => {
                            if w as u32 == WTS_SESSION_LOCK {
                                a.locked = true;
                                a.ctl.stop("画面ロックのため停止しました。");
                                a.ctl.monitor = None;
                                a.ctl.picture = None;
                                a.ctl.adjusting = false;
                                a.visible();
                            } else if w as u32 == WTS_SESSION_UNLOCK {
                                a.locked = false;
                            }
                            a.sync();
                        }
                        WM_DPICHANGED => {
                            a.dpi = (w & 65535) as u32;
                            let r = &*(l as *const RECT);
                            let (width, height) = outer_size(a.dpi);
                            SetWindowPos(
                                h,
                                null_mut(),
                                r.left,
                                r.top,
                                width,
                                height,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                            a.layout();
                            InvalidateRect(h, null(), 0);
                        }
                        _ => a.mouse(msg, l),
                    }
                });
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(h, msg, w, l)
    }
}
fn create() -> HWND {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&class);
        let (w, h) = outer_size(GetDpiForSystem());
        CreateWindowExW(
            0,
            CLASS,
            wide(concat!(
                "Minecraft Fishing Tool v",
                env!("CARGO_PKG_VERSION"),
                "  ・  Java Edition"
            ))
            .as_ptr(),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w,
            h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    }
}
pub fn check_startup() -> bool {
    let h = create();
    if h.is_null() {
        return false;
    }
    let app = App::new(h, true);
    let ok = text(h).contains(env!("CARGO_PKG_VERSION"))
        && app.read() == Settings::default()
        && !app.ctl.active()
        && unsafe { IsWindowVisible(h) == 0 && IsWindowEnabled(control(h, START)) == 0 };
    drop(app);
    unsafe {
        DestroyWindow(h);
    }
    ok
}
pub fn run() {
    unsafe {
        let h = create();
        if h.is_null() {
            fatal("ウィンドウを作成できませんでした。");
            return;
        }
        let app = App::new(h, false);
        APP.with(|c| *c.borrow_mut() = Some(app));
        if SetTimer(h, 1, 25, None) == 0 {
            fatal("監視タイマーを作成できません。");
            DestroyWindow(h);
            return;
        }
        ShowWindow(h, SW_SHOWNORMAL);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        capture::TEST_TIME,
        ocr::{Ocr, tests::sample},
    };
    use minecraft_fishing_tool::{fishing::State, subtitle::DEFAULTS};
    #[test]
    fn range_preview_updates_without_ocr_or_keys_and_reports_stale_video() {
        let h = create();
        assert!(!h.is_null());
        let mut app = App::new(h, true);
        app.ctl = Controller::fixture(Target::fixture(h));
        let mut engine = Ocr::new().unwrap();
        let mut feed = |app: &mut App, t, caption| {
            TEST_TIME.set(Some(t));
            app.ctl
                .monitor
                .as_ref()
                .unwrap()
                .inject(&mut engine, sample(caption), 0);
            app.timer();
        };
        app.command(ADJUST, BN_CLICKED);
        assert!(app.ctl.adjusting);
        feed(&mut app, 2000, "");
        feed(&mut app, 2125, DEFAULTS[0]);
        let frame = &app.ctl.picture.as_ref().unwrap().frame;
        assert!(frame.full);
        assert_eq!(frame.at, 2125);
        assert!(!frame.image.lines().is_empty());
        assert!(app.history.is_empty());
        assert!(!app.ctl.active());
        app.command(ADJUST, BN_CLICKED);
        feed(&mut app, 2250, "");
        assert!(app.ctl.preview_status().contains("文字未検出"));
        feed(&mut app, 2300, DEFAULTS[0]);
        assert!(app.ctl.preview_status().contains("文字を検出"));
        assert!(app.history.contains("◇ 投げ"));
        TEST_TIME.set(Some(2801));
        assert!(app.ctl.preview_status().contains("映像停止"));
        TEST_TIME.set(None);
        drop(app);
        unsafe {
            DestroyWindow(h);
        }
    }

    #[test]
    fn direct_start_with_regex_ocr_recast_and_stop() {
        let h = create();
        assert!(!h.is_null());
        let mut app = App::new(h, true);
        assert_eq!(app.read().ocr_interval_ms, 50);
        write(h, OCR_INTERVAL, "100");
        app.command(OCR_INTERVAL, EN_CHANGE);
        assert_eq!(app.read().ocr_interval_ms, 100);
        write(h, OCR_INTERVAL, "301");
        app.command(OCR_INTERVAL, EN_CHANGE);
        assert!(app.ctl.validation.as_deref().unwrap().contains("OCR間隔"));
        write(h, OCR_INTERVAL, "50");
        app.command(OCR_INTERVAL, EN_CHANGE);
        assert!(app.ctl.validation.is_none());
        let receiver = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                800,
                600,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        assert!(!receiver.is_null());
        app.ctl = Controller::fixture(Target::fixture(receiver));
        app.hotkey = true;
        app.session = true;
        choose(h, KEY, 21); // V
        app.command(KEY, CBN_SELCHANGE);
        write(h, WORD, "(");
        unsafe {
            SendMessageW(control(h, REGEX), BM_SETCHECK, 1, 0);
        }
        app.command(REGEX, BN_CLICKED);
        assert!(app.ctl.validation.as_deref().unwrap().contains("食いつき"));
        assert_eq!(unsafe { IsWindowEnabled(control(h, START)) }, 0);
        assert_eq!(unsafe { IsWindowEnabled(control(h, SAVE)) }, 0);
        app.command(START, 0);
        assert!(!app.ctl.active());
        write(h, WORD, "沈(む|んだ)");
        app.command(WORD, EN_CHANGE);
        assert!(app.read().use_regex);
        assert!(app.ctl.validation.is_none());
        assert_ne!(unsafe { IsWindowEnabled(control(h, START)) }, 0);
        assert_ne!(unsafe { IsWindowEnabled(control(h, SAVE)) }, 0);
        let mut engine = Ocr::new().unwrap();
        let mut feed = |a: &mut App, t: u64, word: Option<usize>, age: u64| {
            TEST_TIME.set(Some(t));
            let image = sample(word.map_or("", |i| {
                if i == 1 {
                    "遠くで浮きが沈む音"
                } else {
                    DEFAULTS[i]
                }
            }));
            a.ctl
                .monitor
                .as_ref()
                .unwrap()
                .inject(&mut engine, image, age);
            a.ctl.poll();
            a.sync();
        };
        let receive = || unsafe {
            let mut msg = MSG::default();
            let mut events = vec![];
            while PeekMessageW(&mut msg, receiver, WM_KEYDOWN, WM_KEYUP, PM_REMOVE) != 0 {
                assert_eq!(msg.wParam, b'V' as usize);
                events.push(msg.message);
            }
            events
        };
        // Start before a preview exists. No preflight key pair is sent.
        TEST_TIME.set(Some(11500));
        app.command(START, 0);
        assert_eq!(
            app.ctl.machine.state,
            State::FirstCast,
            "{}",
            app.ctl.notice
        );
        assert!(receive().is_empty());
        assert_eq!(unsafe { IsWindowEnabled(control(h, REGEX)) }, 0);
        assert_eq!(unsafe { IsWindowEnabled(control(h, WORD)) }, 0);
        for (t, i) in [
            (11510, None),
            (11830, None),
            (11900, Some(0)),
            (12000, Some(0)),
            (12100, None),
            (12500, None),
            (12600, Some(1)),
            (12700, Some(1)),
        ] {
            feed(&mut app, t, i, 0);
        }
        assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
        assert!(
            app.history.contains("◆ 食いつき 遠くで浮きが沈む音"),
            "{}",
            app.history
        );
        feed(&mut app, 12800, Some(2), 0);
        feed(&mut app, 12900, Some(2), 0);
        feed(&mut app, 13399, None, 0);
        assert!(receive().is_empty());
        feed(&mut app, 13400, None, 0);
        assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
        feed(&mut app, 13500, Some(0), 0);
        feed(&mut app, 13600, Some(0), 0);
        assert_eq!(app.ctl.machine.cycles, 1);
        assert!(app.history.contains("◆ 投げ 浮きが投げられる"));
        assert!(app.history.contains("◆ 回収 浮きが回収される"));
        app.command(STOP, 0);
        assert!(!app.ctl.active());
        app.command(START, 0);
        assert!(app.ctl.active());
        feed(&mut app, 13750, None, 0);
        feed(&mut app, 14300, None, 501);
        assert!(!app.ctl.active());
        assert!(app.ctl.notice.contains("映像"));
        assert!(receive().is_empty());
        // Even when neither caption arrives, recast once and resume without another input.
        TEST_TIME.set(Some(15000));
        app.command(START, 0);
        for (t, i) in [
            (15010, None),
            (15320, None),
            (15400, Some(0)),
            (15500, Some(0)),
            (15600, None),
            (16000, None),
            (16100, Some(1)),
            (16200, Some(1)),
        ] {
            feed(&mut app, t, i, 0);
        }
        assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
        for t in [16600, 16899] {
            feed(&mut app, t, None, 0);
        }
        assert!(receive().is_empty());
        feed(&mut app, 16900, None, 0);
        assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
        for t in [17400, 17701, 18401] {
            feed(&mut app, t, None, 0);
        }
        assert_eq!(app.ctl.machine.state, State::Waiting);
        assert!(app.ctl.notice.contains("投げ字幕"), "{}", app.ctl.notice);
        assert_eq!(app.ctl.machine.cycles, 0);
        app.command(STOP, 0);
        assert!(receive().is_empty());
        // Changed options take effect on the next start without another step.
        write(h, WORD, "沈む");
        unsafe {
            SendMessageW(control(h, REGEX), BM_SETCHECK, 0, 0);
        }
        app.command(REGEX, BN_CLICKED);
        feed(&mut app, 18500, Some(1), 0);
        assert!(
            app.history
                .lines()
                .next()
                .unwrap()
                .ends_with("◇ 食いつき 遠くで浮きが沈む音")
        );
        app.command(START, 0);
        assert!(app.ctl.active());
        // A break during the delay cancels the upcoming recast without a user rule.
        for (t, i) in [
            (18510, Some(0)),
            (18580, Some(0)),
            (18600, None),
            (19000, None),
            (19100, Some(1)),
            (19200, Some(1)),
            (19300, Some(2)),
            (19400, Some(2)),
        ] {
            feed(&mut app, t, i, 0);
        }
        assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
        assert_eq!(app.ctl.machine.state, State::Delay);
        feed(&mut app, 19950, Some(3), 0);
        feed(&mut app, 20000, Some(3), 0);
        assert!(!app.ctl.active());
        assert!(app.ctl.notice.contains("破損"));
        assert!(app.history.contains("◆ 破損 アイテムが壊れる"));
        assert!(receive().is_empty());

        // A real OCR frame may contain all three captions across many ticks.
        // Each state takes only its own row. The used bite stays suppressed.
        app.command(START, 0);
        let mut multi = |a: &mut App, t: u64, labels: &[&str]| {
            TEST_TIME.set(Some(t));
            let mut image = sample("");
            for &label in labels {
                let row = sample(label);
                image.pixels.extend(row.pixels);
                image.height += row.height;
            }
            a.ctl
                .monitor
                .as_ref()
                .unwrap()
                .inject(&mut engine, image, 0);
            a.ctl.poll();
            a.sync();
        };
        let all = &DEFAULTS[..3];
        for t in [
            20010, 20060, 20110, 20500, 20860, 20910, 21000, 21400, 21800,
        ] {
            multi(&mut app, t, all);
        }
        assert_eq!(app.ctl.machine.state, State::Waiting);
        assert_eq!(app.ctl.machine.cycles, 1);
        assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP, WM_KEYDOWN, WM_KEYUP]);
        multi(&mut app, 21900, &[DEFAULTS[0], DEFAULTS[2]]);
        multi(&mut app, 22000, all);
        assert!(receive().is_empty());
        multi(&mut app, 22100, &[DEFAULTS[2]]);
        multi(&mut app, 22450, all);
        assert_eq!(receive(), [WM_KEYDOWN, WM_KEYUP]);
        app.command(STOP, 0);
        assert!(receive().is_empty());
        app.command(RESET, BN_CLICKED);
        assert_eq!(app.read(), Settings::default());
        TEST_TIME.set(None);
        app.hotkey = false;
        app.session = false;
        drop(app);
        unsafe {
            DestroyWindow(receiver);
            DestroyWindow(h);
        }
    }
    #[test]
    fn reload_and_save_preserve_json_only_options() {
        let h = create();
        assert!(!h.is_null());
        let mut app = App::new(h, true);
        let dir = std::env::temp_dir().join(format!(
            "mft-ui-{}-{}",
            std::process::id(),
            crate::capture::now()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        let data = r#"{
            "target_window":{"title":"Minecraft 日","pid":321},
            "bite_text":"沈(む|んだ)\\d?", "use_regex":true,
            "use_key":"right_click","stop_hotkey":"Ctrl+Alt+F11",
            "recast_delay_ms":1200,"ocr_interval_ms":175,
            "subtitle_region":[600,3500,7800,9000],
            "timeouts_ms":{"first_cast":12000,"bite":42000,"reel":500,"recast":2100,"bite_absence":450}
        }"#;
        std::fs::write(&path, data).unwrap();
        app.config = Some(ConfigFile::new(path.clone()));
        app.command(RELOAD, BN_CLICKED);
        let mut expected = Settings::from_json(data).unwrap();
        assert_eq!(app.read(), expected);
        assert_eq!(app.read().key, 0);
        assert_eq!(app.read().stop, 11);
        assert_eq!(app.read().timeouts_ms.bite, 42000);
        assert!(!app.ctl.active());
        choose(h, KEY, 21);
        app.command(KEY, CBN_SELCHANGE);
        app.command(SAVE, BN_CLICKED);
        expected.key = b'V';
        assert_eq!(
            Settings::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap(),
            expected
        );
        std::fs::write(&path, "{").unwrap();
        app.command(RELOAD, BN_CLICKED);
        assert!(app.config_error.is_some());
        assert_eq!(app.read(), expected);
        assert_eq!(unsafe { IsWindowEnabled(control(h, SAVE)) }, 0);
        app.command(SAVE, BN_CLICKED);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
        std::fs::write(&path, "{}").unwrap();
        app.command(RELOAD, BN_CLICKED);
        assert!(app.config_error.is_none());
        assert_eq!(app.read(), Settings::default());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        drop(app);
        unsafe {
            DestroyWindow(h);
        }
    }
    #[test]
    fn hidden_startup() {
        let h = create();
        assert!(!h.is_null());
        let app = App::new(h, true);
        assert_eq!(app.read(), Settings::default());
        assert!(!app.ctl.active());
        unsafe {
            assert_eq!(IsWindowVisible(h), 0);
            assert_eq!(IsWindowEnabled(control(h, START)), 0);
            assert_eq!(text(control(h, WORD)), DEFAULTS[1]);
            assert!(!control(h, REGEX).is_null());
            for i in 1..4 {
                assert!(control(h, WORD + i).is_null());
                assert!(control(h, REGEX + i).is_null());
            }
            assert!(!control(h, STOP).is_null());
            drop(app);
            DestroyWindow(h);
        }
    }
}
