use crate::{
    config::ConfigFile,
    controller::{Controller, key_label},
    input::{self, Target, text, wide},
    matching,
    settings::{Settings, WindowChoice, item_keys},
};
use minecraft_fishing_tool::subtitle::{Image, Region};
use std::{
    cell::RefCell,
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
        UI::{
            Controls::{DRAWITEMSTRUCT, EM_SETLIMITTEXT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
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

const RESET: u32 = 112;
const DEBUG: u32 = 113;
const DETAILS: u32 = 114;
const HIDE: u32 = 115;
const MINIMIZE: u32 = 116;
const EXIT: u32 = 117;
const WORD: u32 = 120;
const REGEX: u32 = 130;
const TIME: [u32; 5] = [140, 141, 142, 143, 144];
const COORD: [u32; 4] = [150, 151, 152, 153];
const FIRST_COORD: u32 = 150;
const CLASS: *const u16 = w!("MinecraftFishingTool.App");
const STYLE: u32 = WS_POPUP | WS_BORDER | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const AUX_STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const REPORT: u32 = WM_APP + 1;
const MAIN_SIZE: [i32; 2] = [448, 284];
const DETAIL_SIZE: [i32; 2] = [620, 600];
const DEBUG_SIZE: [i32; 2] = [606, 556];
const RANGE_SIZE: [i32; 2] = [716, 462];
const PREVIEW: [i32; 4] = [16, 50, 574, 323];
const BIG: [i32; 4] = [16, 16, 684, 385];
const TOP: i32 = 46;
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
mod draw;
#[cfg(test)]
mod tests;
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
const fn rgb(r: u8, g: u8, b: u8) -> u32 {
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
fn scale(v: i32, dpi: u32) -> i32 {
    (v * dpi as i32 + 48) / 96
}

fn outer_size(size: [i32; 2], style: u32, dpi: u32) -> (i32, i32) {
    let [w, h] = size;
    let mut r = rect(0, 0, scale(w, dpi), scale(h, dpi));
    unsafe {
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
    }
    (r.right - r.left, r.bottom - r.top)
}
fn window(owner: HWND, title: &str, size: [i32; 2]) -> HWND {
    let main = owner.is_null();
    let style = if main { STYLE } else { AUX_STYLE };
    unsafe {
        let dpi = if main {
            GetDpiForSystem()
        } else {
            GetDpiForWindow(owner)
        };
        let (w, h) = outer_size(size, style, dpi);
        let (x, y) = if main {
            (CW_USEDEFAULT, CW_USEDEFAULT)
        } else {
            (0, 0)
        };
        CreateWindowExW(
            if main { WS_EX_APPWINDOW } else { 0 },
            CLASS,
            wide(title).as_ptr(),
            style,
            x,
            y,
            w,
            h,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    }
}
fn create() -> HWND {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
    }
    // The taskbar keeps a name while the client has only the three tool buttons.
    window(
        null_mut(),
        concat!("Minecraft Fishing Tool v", env!("CARGO_PKG_VERSION")),
        MAIN_SIZE,
    )
}
struct Widget {
    id: u32,
    bounds: [i32; 4],
}
struct Panel {
    h: HWND,
    size: [i32; 2],
    dpi: u32,
    fonts: [HFONT; 3],
    widgets: Vec<Widget>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            for f in self.fonts {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}
impl Panel {
    fn new(h: HWND, size: [i32; 2]) -> Self {
        Self {
            h,
            size,
            dpi: unsafe { GetDpiForWindow(h) },
            fonts: [null_mut(); 3],
            widgets: vec![],
        }
    }
    fn s(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
    fn area(&self, b: [i32; 4]) -> RECT {
        let [x, y, w, h] = b.map(|v| self.s(v));
        rect(x, y, w, h)
    }
    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.h, null(), 0);
        }
    }
    fn widget(&mut self, id: u32, class: &str, title: &str, style: u32, bounds: [i32; 4]) {
        unsafe {
            let child = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(title).as_ptr(),
                style | WS_CHILD | WS_VISIBLE | WS_TABSTOP,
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
    fn button(&mut self, id: u32, title: &str, b: [i32; 4]) {
        self.widget(id, "BUTTON", title, BS_OWNERDRAW as u32, b);
    }
    fn combo(&mut self, id: u32, b: [i32; 4]) {
        self.widget(id, "COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL, b);
    }
    fn edit(&mut self, id: u32, b: [i32; 4], limit: usize) {
        let number = if id == WORD { 0 } else { ES_NUMBER as u32 };
        self.widget(
            id,
            "EDIT",
            "",
            WS_BORDER | ES_AUTOHSCROLL as u32 | number,
            b,
        );
        unsafe {
            SendMessageW(control(self.h, id), EM_SETLIMITTEXT, limit, 0);
        }
    }
    fn layout(&mut self) {
        unsafe {
            let old = self.fonts;
            self.fonts = [(15, 400), (15, 600), (13, 400)].map(|(n, b)| {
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
        self.invalidate();
    }
    fn open(&mut self, parent: HWND) {
        unsafe {
            if IsWindowVisible(self.h) == 0 {
                let mut r = RECT::default();
                GetWindowRect(parent, &mut r);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                GetMonitorInfoW(
                    MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST),
                    &mut info,
                );
                let work = info.rcWork;
                // Moving a hidden owned window can deliver WM_DPICHANGED
                // synchronously while the app is already borrowed.
                let dpi = GetDpiForWindow(parent);
                let (w, h) = outer_size(self.size, AUX_STYLE, dpi);
                let x = if r.right + w + 14 <= work.right {
                    r.right + 12
                } else if r.left - w - 14 >= work.left {
                    r.left - w - 12
                } else {
                    (r.left + r.right - w) / 2
                };
                let x = x.min(work.right - w).max(work.left);
                let y = r.top.min(work.bottom - h).max(work.top);
                SetWindowPos(
                    self.h,
                    null_mut(),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                if dpi != self.dpi {
                    self.dpi = dpi;
                    self.layout();
                }
                ShowWindow(self.h, SW_SHOW);
            }
            SetForegroundWindow(self.h);
        }
        self.invalidate();
    }
}
struct App {
    main: Panel,
    debug: Panel,
    detail: Panel,
    range: Panel,
    ctl: Controller,
    options: Settings,
    config: Option<ConfigFile>,
    config_error: Option<String>,
    targets: Vec<Target>,
    hotkey: bool,
    session: bool,
    locked: bool,
    testing: bool,
    drag: Option<([i32; 2], [i32; 2])>,
    history: String,
    preview: Option<Image>,
    debug_status: &'static str,
    pending: Option<(HWND, u32, Instant)>,
    error: Option<String>,
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.main.h, 1);
            }
            if self.session {
                WTSUnRegisterSessionNotification(self.main.h);
            }
        }
    }
}
impl App {
    fn new(h: HWND, testing: bool) -> Self {
        let mut main = Panel::new(h, MAIN_SIZE);
        let mut debug = Panel::new(window(h, "デバッグ", DEBUG_SIZE), DEBUG_SIZE);
        let mut detail = Panel::new(
            window(h, "詳細設定  ・  config.json", DETAIL_SIZE),
            DETAIL_SIZE,
        );
        let mut range = Panel::new(window(h, "範囲選択", RANGE_SIZE), RANGE_SIZE);
        main.button(DEBUG, "デバッグ", [7, 5, 106, 35]);
        main.button(DETAILS, "詳細設定", [114, 5, 108, 35]);
        main.button(ADJUST, "範囲選択", [223, 5, 108, 35]);
        main.button(MINIMIZE, "最小化", [362, 0, 42, TOP]);
        main.button(EXIT, "閉じる", [404, 0, 44, TOP]);
        main.combo(SELECT, [20, 90, 304, 290]);
        main.button(REFRESH, "再検索", [334, 86, 94, 32]);
        main.combo(KEY, [20, 158, 198, 370]);
        main.edit(OCR_INTERVAL, [230, 158, 198, 26], 3);
        main.button(START, "開始", [248, 229, 180, 40]);

        debug.button(ADJUST, "範囲選択", [472, 10, 118, 31]);
        debug.widget(
            HISTORY,
            "EDIT",
            "",
            WS_BORDER | WS_VSCROLL | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
            [16, 413, 574, 127],
        );
        range.button(RESET_BOX, "範囲リセット", [452, 414, 142, 33]);
        range.button(HIDE, "閉じる", [604, 414, 96, 33]);
        detail.combo(SELECT, [315, 13, 288, 295]);
        detail.edit(WORD, [315, 50, 288, 26], matching::LIMIT);
        detail.widget(
            REGEX,
            "BUTTON",
            "有効",
            BS_AUTOCHECKBOX as u32,
            [315, 87, 116, 25],
        );
        detail.combo(KEY, [315, 124, 288, 360]);
        detail.edit(DELAY, [315, 161, 288, 26], 4);
        detail.edit(OCR_INTERVAL, [315, 198, 288, 26], 3);
        detail.combo(STOPKEY, [315, 235, 288, 250]);
        for (i, id) in COORD.into_iter().enumerate() {
            detail.edit(id, [315 + 74 * i as i32, 289, 66, 26], 5);
        }
        for (i, id) in TIME.into_iter().enumerate() {
            detail.edit(id, [315, 363 + 37 * i as i32, 288, 26], 20);
        }
        detail.button(RESET, "設定を初期化", [451, 549, 152, 36]);
        for p in [&main, &detail] {
            for key in item_keys() {
                add(p.h, KEY, &key_label(key));
            }
        }
        for n in 5..=11 {
            add(detail.h, STOPKEY, &format!("Ctrl + Alt + F{n}"))
        }
        for panel in [&mut main, &mut detail, &mut debug, &mut range] {
            panel.layout();
        }
        let mut app = Self {
            main,
            debug,
            detail,
            range,
            testing,
            hotkey: false,
            locked: false,
            session: !testing
                && unsafe { WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) != 0 },
            ctl: Controller::default(),
            options: Settings::default(),
            config: None,
            config_error: None,
            targets: vec![],
            drag: None,
            history: String::new(),
            preview: None,
            debug_status: "",
            pending: None,
            error: None,
        };
        if !testing {
            match ConfigFile::beside_exe().and_then(|mut f| f.load().map(|s| (f, s))) {
                Ok((file, s)) => {
                    app.config = Some(file);
                    app.options = s;
                }
                Err(e) => app.file_error(e),
            }
        }
        app.populate();
        app.bind();
        app.refresh();
        if !testing && !app.session {
            app.report("セッションの監視を登録できません。アプリを再起動してください。".into());
        }
        app.sync();
        app
    }
    fn panel(&self, h: HWND) -> &Panel {
        if h == self.detail.h {
            &self.detail
        } else if h == self.debug.h {
            &self.debug
        } else if h == self.range.h {
            &self.range
        } else {
            &self.main
        }
    }
    fn report(&mut self, why: String) {
        if self.error.is_none() {
            self.error = Some(why);
            if !self.testing {
                unsafe {
                    PostMessageW(self.main.h, REPORT, 0, 0);
                }
            }
        }
    }
    fn file_error(&mut self, e: String) {
        self.config_error = Some(e.clone());
        self.report(e);
    }
    fn bind(&mut self) {
        if self.testing {
            return;
        }
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.main.h, 1);
            }
            self.hotkey = RegisterHotKey(
                self.main.h,
                1,
                MOD_ALT | MOD_CONTROL | MOD_NOREPEAT,
                VK_F1 as u32 + self.options.stop - 1,
            ) != 0;
        }
        if !self.hotkey {
            self.report(
                "緊急停止キーを登録できません。詳細設定で別のキーを選択してください。".into(),
            );
        }
    }
    fn populate(&self) {
        let d = self.detail.h;
        let s = &self.options;
        for h in [self.main.h, d] {
            if let Some(index) = item_keys().position(|k| k == s.key) {
                choose(h, KEY, index);
            }
            write(h, OCR_INTERVAL, &s.ocr_interval_ms.to_string());
        }
        write(d, WORD, &s.bite);
        write(d, DELAY, &s.delay.to_string());
        choose(d, STOPKEY, (s.stop - 5) as usize);
        unsafe {
            SendMessageW(control(d, REGEX), BM_SETCHECK, usize::from(s.use_regex), 0);
        }
        self.fill_coords();
        let t = s.timeouts_ms;
        for (id, v) in
            TIME.into_iter()
                .zip([t.first_cast, t.bite, t.reel, t.recast, t.bite_absence])
        {
            write(d, id, &v.to_string());
        }
    }
    fn fill_coords(&self) {
        for (id, v) in COORD.into_iter().zip(self.options.region.0) {
            let value = v.to_string();
            if text(control(self.detail.h, id)) != value {
                write(self.detail.h, id, &value);
            }
        }
    }
    fn refresh(&mut self) {
        if !self.testing {
            self.targets = input::candidates();
        }
        let chosen = self
            .options
            .target_window
            .as_ref()
            .and_then(|w| w.find(&self.targets));
        self.refresh_selected(chosen);
    }
    fn refresh_selected(&mut self, chosen: Option<usize>) {
        for h in [self.main.h, self.detail.h] {
            unsafe {
                SendMessageW(control(h, SELECT), CB_RESETCONTENT, 0, 0);
            }
            add(h, SELECT, "ウィンドウを選択");
            for t in &self.targets {
                add(h, SELECT, &format!("{}   (PID {})", t.title, t.pid));
            }
            if let Some(w) = &self.options.target_window
                && chosen.is_none()
            {
                add(h, SELECT, &format!("{}（未接続）", w.title));
                choose(h, SELECT, self.targets.len() + 1);
            } else {
                choose(h, SELECT, chosen.map_or(0, |i| i + 1));
            }
        }
        self.connect(chosen);
    }
    fn connect(&mut self, idx: Option<usize>) {
        self.ctl = Controller::default();
        self.preview = None;
        self.ctl.set_rules(&self.options);
        if let Some(i) = idx
            && !self.testing
            && self.config_error.is_none()
        {
            self.ctl
                .select(self.targets[i].clone(), self.options.clone());
            if self.ctl.monitor.is_none() {
                self.report(self.ctl.notice.clone())
            }
        }
        self.debug.invalidate();
    }
    fn ready(&self) -> bool {
        self.ctl.monitor.is_some()
            && self.config_error.is_none()
            && self.ctl.validation.is_none()
            && self.session
            && self.hotkey
            && !self.locked
            && !self.ctl.adjusting
    }
    fn sync(&mut self) {
        let active = self.ctl.active();
        let label = if active { "停止" } else { "開始" };
        if text(control(self.main.h, START)) != label {
            write(self.main.h, START, label);
            self.main.invalidate();
            unsafe {
                InvalidateRect(control(self.main.h, START), null(), 0);
            }
        }
        let writable =
            !active && !self.ctl.adjusting && self.config_error.is_none() && !self.locked;
        for panel in [&self.main, &self.detail, &self.debug, &self.range] {
            for item in &panel.widgets {
                let enable = match item.id {
                    START => active || self.ready(),
                    HISTORY | MINIMIZE | EXIT | HIDE | DEBUG | DETAILS => true,
                    ADJUST => writable && self.ctl.monitor.is_some(),
                    RESET_BOX => self.ctl.adjusting && !active && self.config_error.is_none(),
                    _ => writable,
                };
                unsafe {
                    let h = control(panel.h, item.id);
                    if (IsWindowEnabled(h) != 0) != enable {
                        EnableWindow(h, enable as i32);
                    }
                }
            }
        }
        if self.testing || unsafe { IsWindowVisible(self.debug.h) != 0 } {
            let status = self.ctl.preview_status();
            if self.debug_status != status {
                self.debug_status = status;
                self.debug.invalidate();
            }
            let log = self
                .ctl
                .history
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("\r\n");
            if log != self.history {
                write(self.debug.h, HISTORY, &log);
                self.history = log;
            }
        }
    }

    fn save(&mut self, next: Settings) -> bool {
        if let Err(e) = next.compile() {
            self.report(e);
            return false;
        }
        if self.config_error.is_some() {
            return false;
        }
        if next == self.options {
            return true;
        }
        if let Some(file) = self.config.as_mut()
            && let Err(e) = file.save(&next)
        {
            self.file_error(e);
            return false;
        }
        let old = std::mem::replace(&mut self.options, next);
        if old.stop != self.options.stop {
            self.bind();
        }
        if old.region != self.options.region {
            self.fill_coords();
            if !self.ctl.adjusting {
                self.ctl.change(self.options.clone(), false);
            }
            self.range.invalidate();
            self.debug.invalidate();
        }
        if old.ocr_interval_ms != self.options.ocr_interval_ms
            && let Err(e) = self.ctl.set_ocr_interval(self.options.ocr_interval_ms)
        {
            self.report(e);
        }
        if old.bite != self.options.bite || old.use_regex != self.options.use_regex {
            self.ctl.set_rules(&self.options);
        }
        true
    }
    fn read_edit(&self, h: HWND, id: u32) -> Result<Settings, String> {
        let mut next = self.options.clone();
        let raw = text(control(h, id));
        let number = || {
            raw.parse::<u64>()
                .map_err(|_| "時間はミリ秒単位の整数で指定してください。".to_string())
        };
        match id {
            WORD => next.bite = raw.clone(),
            OCR_INTERVAL => next.ocr_interval_ms = number()?,
            DELAY => next.delay = number()?,
            140 => next.timeouts_ms.first_cast = number()?,
            141 => next.timeouts_ms.bite = number()?,
            142 => next.timeouts_ms.reel = number()?,
            143 => next.timeouts_ms.recast = number()?,
            144 => next.timeouts_ms.bite_absence = number()?,
            FIRST_COORD..=153 => {
                for (i, id) in COORD.into_iter().enumerate() {
                    next.region.0[i] = text(control(h, id))
                        .parse()
                        .map_err(|_| "範囲の各座標は0〜10000で指定してください。")?;
                }
            }
            _ => return Err("設定項目を確認してください。".into()),
        }
        next.compile()?;
        Ok(next)
    }
    // Valid text edits save after typing pauses, or immediately on focus loss.
    // Incomplete edits never reach the file or the capture worker.
    fn flush(&mut self, finish: bool) -> bool {
        let Some((h, id, _)) = self.pending.take() else {
            return true;
        };
        match self.read_edit(h, id) {
            Ok(next) => {
                if !self.save(next) {
                    self.populate();
                    return false;
                }
                if id == OCR_INTERVAL {
                    let other = if h == self.main.h {
                        self.detail.h
                    } else {
                        self.main.h
                    };
                    write(other, id, &self.options.ocr_interval_ms.to_string());
                }
                true
            }
            Err(e) => {
                if finish {
                    self.populate();
                    self.report(e);
                } else {
                    self.pending = Some((h, id, Instant::now()));
                }
                false
            }
        }
    }
    fn open(&mut self, id: u32) {
        match id {
            DEBUG => {
                if !self.testing {
                    self.debug.open(self.main.h)
                }
            }
            DETAILS => {
                if !self.testing {
                    self.detail.open(self.main.h)
                }
            }
            ADJUST
                if !self.ctl.active()
                    && !self.ctl.adjusting
                    && self.ctl.monitor.is_some()
                    && self.config_error.is_none() =>
            {
                self.drag = None;
                self.ctl.change(self.options.clone(), true);
                if !self.testing {
                    self.range.open(self.main.h)
                }
            }
            _ => {}
        }
    }
    fn close(&mut self, h: HWND) {
        self.flush(true);
        if h == self.range.h {
            self.drag = None;
            unsafe {
                if GetCapture() == h {
                    ReleaseCapture();
                }
            }
            if self.ctl.adjusting {
                self.ctl.change(self.options.clone(), false);
            }
            self.debug.invalidate();
        } else if h == self.debug.h {
            self.preview = None;
            if let Some(m) = &self.ctl.monitor {
                m.debug_preview(false);
            }
        }
        unsafe {
            ShowWindow(h, SW_HIDE);
        }
        self.sync();
    }
    fn command_from(&mut self, h: HWND, id: u32, event: u32) {
        if matches!(id, MINIMIZE | EXIT | HIDE | IDCANCEL_U32) {
            unsafe {
                match id {
                    MINIMIZE => {
                        ShowWindow(self.main.h, SW_MINIMIZE);
                    }
                    IDCANCEL_U32 if h == self.main.h => {
                        if self.ctl.active() {
                            self.ctl.stop("停止しました。");
                            self.sync();
                        }
                    }
                    _ => {
                        PostMessageW(h, WM_CLOSE, 0, 0);
                    }
                }
            }
            return;
        }
        if id == START && event == BN_CLICKED && self.ctl.active() {
            self.ctl.stop("停止しました。");
            self.sync();
            return;
        }
        if matches!(id, DEBUG | DETAILS) && event == BN_CLICKED {
            self.flush(true);
            self.open(id);
            self.sync();
            return;
        }
        if self.ctl.active() || self.locked || self.config_error.is_some() {
            return;
        }
        if self.ctl.adjusting && id != RESET_BOX {
            return;
        }
        if matches!(id,WORD|OCR_INTERVAL|DELAY|140..=144|FIRST_COORD..=153) {
            match event {
                EN_CHANGE => {
                    self.pending = Some((h, id, Instant::now()));
                }
                EN_KILLFOCUS => {
                    self.flush(true);
                    self.sync();
                }
                _ => {}
            }
            return;
        }
        if !self.flush(true) {
            self.sync();
            return;
        }
        let mut next = self.options.clone();
        match id {
            SELECT if event == CBN_SELCHANGE => {
                let sel = selection(h, id);
                if sel > self.targets.len() {
                    return;
                }
                let idx = sel.checked_sub(1);
                next.target_window = idx.map(|i| {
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
                if self.save(next) {
                    self.refresh_selected(idx)
                } else {
                    self.refresh()
                }
            }
            REFRESH if event == BN_CLICKED => self.refresh(),
            ADJUST if event == BN_CLICKED => self.open(id),
            RESET_BOX if event == BN_CLICKED && self.ctl.adjusting => {
                next.region = Region::default();
                self.drag = None;
                self.save(next);
                self.range.invalidate();
            }
            KEY if event == CBN_DROPDOWN => unsafe {
                SendMessageW(control(h, KEY), CB_SETTOPINDEX, 0, 0);
            },
            KEY if event == CBN_SELCHANGE => {
                if let Some(k) = item_keys().nth(selection(h, id)) {
                    next.key = k;
                    self.save(next);
                    self.populate();
                }
            }
            STOPKEY if event == CBN_SELCHANGE => {
                next.stop = selection(h, id) as u32 + 5;
                self.save(next);
                self.populate();
            }
            REGEX if event == BN_CLICKED => {
                next.use_regex = unsafe { SendMessageW(control(h, id), BM_GETCHECK, 0, 0) != 0 };
                if !self.save(next) {
                    self.populate();
                }
            }
            RESET if event == BN_CLICKED => {
                if self.save(Settings::default()) {
                    self.populate();
                    self.refresh();
                }
            }
            START if event == BN_CLICKED && self.ready() && self.error.is_none() => {
                if let Err(e) = self.ctl.begin(self.options.clone()) {
                    self.report(e)
                }
            }
            _ => {}
        }
        self.sync();
    }
    fn timer(&mut self) {
        if self
            .pending
            .is_some_and(|(_, _, t)| t.elapsed() >= Duration::from_millis(500))
        {
            self.flush(false);
        }
        let adjusting = self.ctl.adjusting;
        let active = self.ctl.active();
        let source = self.ctl.monitor.is_some();
        let stamp = self.ctl.picture.as_ref().map(|p| p.frame.at);
        self.ctl.poll();
        if adjusting && !self.ctl.adjusting {
            self.close(self.range.h);
        }
        if source && self.ctl.monitor.is_none() {
            self.preview = None;
            self.debug.invalidate();
            self.report(self.ctl.notice.clone());
        } else if active && !self.ctl.active() {
            self.report(self.ctl.notice.clone());
        }
        let debug = unsafe { IsWindowVisible(self.debug.h) != 0 && IsIconic(self.debug.h) == 0 };
        if let Some(m) = &self.ctl.monitor
            && let Some(img) = m.debug_preview(debug)
            && debug
        {
            self.preview = Some(img);
            self.debug.invalidate();
        }
        if stamp != self.ctl.picture.as_ref().map(|p| p.frame.at) {
            if self.ctl.adjusting {
                self.range.invalidate();
            }
            if debug && (self.ctl.adjusting || self.preview.is_none()) {
                self.debug.invalidate();
            }
        }
        self.sync();
    }
    fn mouse(&mut self, msg: u32, l: LPARAM) {
        if !self.ctl.adjusting {
            return;
        }
        if msg == WM_CAPTURECHANGED {
            self.drag = None;
            self.range.invalidate();
            return;
        }
        let Some(img) = self.range_image() else {
            return;
        };
        let r = draw::fit(self.range.area(BIG), img);
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        let p = [x.clamp(r.left, r.right), y.clamp(r.top, r.bottom)];
        if msg == WM_LBUTTONDOWN && p == [x, y] {
            if !self.testing {
                unsafe {
                    SetCapture(self.range.h);
                }
            }
            self.drag = Some((p, p));
        }
        let Some((a, b)) = self.drag.as_mut() else {
            return;
        };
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
            self.drag = None;
            if !self.testing {
                unsafe {
                    ReleaseCapture();
                }
            }
            let region = Region([x.min(u), y.min(v), x.max(u), y.max(v)]);
            if region.valid() {
                self.save(Settings {
                    region,
                    ..self.options.clone()
                });
            }
        }
        self.range.invalidate();
    }
    fn range_image(&self) -> Option<&Image> {
        self.ctl
            .picture
            .as_ref()
            .filter(|p| p.frame.full)
            .map(|p| &p.frame.image)
    }
}
const IDCANCEL_U32: u32 = IDCANCEL as u32;

fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|cell| {
        if let Ok(mut value) = cell.try_borrow_mut()
            && let Some(app) = value.as_mut()
        {
            f(app)
        }
    });
}
unsafe extern "system" fn window_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let main = GetWindow(h, GW_OWNER).is_null();
        match msg {
            WM_NCHITTEST if main => {
                let mut pt = POINT {
                    x: l as i16 as i32,
                    y: (l >> 16) as i16 as i32,
                };
                ScreenToClient(h, &mut pt);
                if ChildWindowFromPoint(h, pt) == h {
                    return HTCAPTION as isize;
                }
            }
            WM_ERASEBKGND => return 1,
            WM_DRAWITEM if l != 0 => {
                draw::button(&*(l as *const DRAWITEMSTRUCT));
                return 1;
            }
            WM_PAINT | WM_PRINTCLIENT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = if msg == WM_PAINT {
                    BeginPaint(h, &mut paint)
                } else {
                    w as HDC
                };
                APP.with(|c| {
                    if let Ok(a) = c.try_borrow()
                        && let Some(app) = a.as_ref()
                    {
                        app.paint(h, dc)
                    }
                });
                if msg == WM_PAINT {
                    EndPaint(h, &paint);
                }
                return 0;
            }
            REPORT => {
                let mut report = None;
                with_app(|a| report = a.error.take());
                if let Some(e) = report {
                    MessageBoxW(
                        h,
                        wide(&e).as_ptr(),
                        w!("Minecraft Fishing Tool"),
                        MB_OK | MB_ICONWARNING,
                    );
                }
                return 0;
            }
            WM_CLOSE => {
                if main {
                    with_app(|a| {
                        a.ctl.stop("終了");
                        a.flush(true);
                    });
                    DestroyWindow(h);
                } else {
                    with_app(|a| a.close(h));
                }
                return 0;
            }
            WM_DESTROY if main => {
                KillTimer(h, 1);
                APP.with(|cell| {
                    if let Ok(mut v) = cell.try_borrow_mut()
                        && v.take().is_some()
                    {
                        PostQuitMessage(0);
                    }
                });
                return 0;
            }
            WM_COMMAND | WM_HOTKEY | WM_TIMER | WM_WTSSESSION_CHANGE | WM_DPICHANGED
            | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_CAPTURECHANGED => {
                let id = (w & 65535) as u32;
                let event = (w >> 16) as u32;
                // Modal dialogs run a nested message loop. Never hold the App borrow while showing one.
                if msg == WM_COMMAND
                    && id == RESET
                    && event == BN_CLICKED
                    && MessageBoxW(
                        h,
                        w!("全設定を初期値に戻しますか？"),
                        w!("設定の初期化"),
                        MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    ) != IDOK
                {
                    return 0;
                }
                with_app(|a| match msg {
                    WM_COMMAND => a.command_from(h, id, event),
                    WM_TIMER if main && w == 1 => a.timer(),
                    WM_HOTKEY if w == 1 => {
                        a.ctl.stop("緊急停止しました。");
                        a.sync();
                    }
                    WM_WTSSESSION_CHANGE => {
                        if w as u32 == WTS_SESSION_LOCK {
                            a.locked = true;
                            a.ctl.stop("画面ロックのため停止しました。");
                            a.ctl.monitor = None;
                            a.ctl.picture = None;
                            a.ctl.adjusting = false;
                            a.preview = None;
                            a.close(a.range.h);
                            a.debug.invalidate();
                        } else if w as u32 == WTS_SESSION_UNLOCK {
                            a.locked = false;
                        }
                        a.sync();
                    }
                    WM_DPICHANGED => {
                        let panel = if h == a.detail.h {
                            &mut a.detail
                        } else if h == a.debug.h {
                            &mut a.debug
                        } else if h == a.range.h {
                            a.drag = None;
                            &mut a.range
                        } else {
                            &mut a.main
                        };
                        panel.dpi = id;
                        let r = &*(l as *const RECT);
                        let (width, height) =
                            outer_size(panel.size, if main { STYLE } else { AUX_STYLE }, id);
                        SetWindowPos(
                            h,
                            null_mut(),
                            r.left,
                            r.top,
                            width,
                            height,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        panel.layout();
                    }
                    _ if h == a.range.h => a.mouse(msg, l),
                    _ => {}
                });
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(h, msg, w, l)
    }
}
pub fn check_startup() -> bool {
    let h = create();
    if h.is_null() {
        return false;
    }
    let app = App::new(h, true);
    let ok = text(h).contains(env!("CARGO_PKG_VERSION"))
        && app.options == Settings::default()
        && !app.ctl.active()
        && unsafe {
            [h, app.detail.h, app.debug.h, app.range.h]
                .into_iter()
                .all(|w| IsWindow(w) != 0 && IsWindowVisible(w) == 0)
                && IsWindowEnabled(control(h, START)) == 0
                && text(control(app.detail.h, TIME[1])) == "90000"
                && !control(app.range.h, RESET_BOX).is_null()
        };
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
            let root = GetAncestor(msg.hwnd, GA_ROOT);
            if root.is_null() || IsDialogMessageW(root, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
