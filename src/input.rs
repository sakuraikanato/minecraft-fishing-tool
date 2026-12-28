use windows_sys::Win32::{
    Foundation::*,
    System::Threading::*,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

// Preserve the original numeric value for right click in registry imports.
pub const RIGHT_CLICK: u8 = 0;
pub const LEFT_CLICK: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub hwnd: isize,
    pub pid: u32,
    born: u64,
    pub title: String,
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn text(h: HWND) -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n as usize])
}
fn process(hwnd: HWND) -> Option<(u32, u64, String)> {
    unsafe {
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut created = FILETIME::default();
        let mut exit = created;
        let mut kernel = created;
        let mut user = created;
        let mut name = [0u16; 1024];
        let mut n = name.len() as u32;
        let ok = GetProcessTimes(h, &mut created, &mut exit, &mut kernel, &mut user) != 0
            && QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        if !ok {
            return None;
        }
        let name = String::from_utf16_lossy(&name[..n as usize]);
        Some((
            pid,
            ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64,
            name,
        ))
    }
}
pub fn candidates() -> Vec<Target> {
    unsafe extern "system" fn visit(hwnd: HWND, ctx: LPARAM) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let title = text(hwnd);
            let lower = title.to_lowercase();
            let mut class = [0u16; 128];
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), 128);
            let class = String::from_utf16_lossy(&class[..len as usize]);
            if title.is_empty()
                || lower.contains("minecraft launcher")
                || !lower.contains("minecraft")
                || !(class.starts_with("GLFW")
                    || class.starts_with("SDL")
                    || class.starts_with("LWJGL")
                    || lower.starts_with("minecraft "))
            {
                return 1;
            }
            if let Some((pid, born, name)) = process(hwnd)
                && matches!(
                    name.rsplit('\\')
                        .next()
                        .unwrap_or("")
                        .to_lowercase()
                        .as_str(),
                    "java.exe" | "javaw.exe"
                )
            {
                (*(ctx as *mut Vec<Target>)).push(Target {
                    hwnd: hwnd as isize,
                    pid,
                    born,
                    title,
                });
            }
            1
        }
    }
    let mut out = Vec::<Target>::new();
    unsafe {
        EnumWindows(Some(visit), (&mut out as *mut Vec<Target>) as isize);
    }
    out
}
impl Target {
    #[cfg(test)]
    pub fn fixture(h: HWND) -> Self {
        let (pid, born, _) = process(h).unwrap();
        assert_eq!(pid, std::process::id());
        assert_eq!(unsafe { IsWindowVisible(h) }, 0);
        Self {
            hwnd: h as isize,
            pid,
            born,
            title: "Test fixture".into(),
        }
    }
    pub fn handle(&self) -> HWND {
        self.hwnd as HWND
    }
    pub fn foreground(&self) -> bool {
        unsafe { GetForegroundWindow() == self.handle() }
    }
    pub fn size(&self) -> Option<(u32, u32, u32)> {
        let mut r = RECT::default();
        unsafe {
            if GetClientRect(self.handle(), &mut r) == 0 || r.right < 180 || r.bottom < 120 {
                return None;
            }
            Some((
                r.right as u32,
                r.bottom as u32,
                GetDpiForWindow(self.handle()),
            ))
        }
    }
    pub fn check(&self) -> Result<(), &'static str> {
        let h = self.handle();
        unsafe {
            let visible = IsWindowVisible(h) != 0;
            // Tests own their hidden receiver. Production requires a visible target.
            #[cfg(test)]
            let visible = visible || self.pid == std::process::id();
            if IsWindow(h) == 0 || !visible {
                return Err("対象が終了しました。再検索してください。");
            }
            if IsIconic(h) != 0 {
                return Err("最小化中です。ウィンドウを戻してください。");
            }
            if IsHungAppWindow(h) != 0 {
                return Err("Minecraftが応答していません。");
            }
        }
        if !matches!(process(h),Some((pid,born,_)) if pid==self.pid && born==self.born) {
            return Err("対象プロセスが変わりました。再検索してください。");
        }
        Ok(())
    }
    pub fn send(&self, key: u8, size: (u32, u32, u32)) -> Result<(), &'static str> {
        self.check()?;
        if self.size() != Some(size) {
            return Err("解像度またはDPIが変更されました。");
        }
        post_pair(self.handle(), key, size.0, size.1)
    }
}
fn post_pair(hwnd: HWND, key: u8, w: u32, h: u32) -> Result<(), &'static str> {
    if hwnd.is_null() {
        return Err("送信先がありません。");
    }
    unsafe {
        let (down, up, press, release, p1, p2) = if matches!(key, LEFT_CLICK | RIGHT_CLICK) {
            let pos = (((h / 2) << 16) | (w / 2)) as isize;
            if key == LEFT_CLICK {
                (WM_LBUTTONDOWN, WM_LBUTTONUP, 1, 0, pos, pos)
            } else {
                (WM_RBUTTONDOWN, WM_RBUTTONUP, 2, 0, pos, pos)
            }
        } else if key.is_ascii_uppercase() || key.is_ascii_digit() {
            let scan = MapVirtualKeyW(key as u32, MAPVK_VK_TO_VSC);
            if scan == 0 {
                return Err("キーを変換できません。");
            }
            let flags = 1 | ((scan & 255) << 16);
            (
                WM_KEYDOWN,
                WM_KEYUP,
                key as usize,
                key as usize,
                flags as isize,
                (flags | 0xc0000000) as isize,
            )
        } else {
            return Err("未対応のキーです。");
        };
        if PostMessageW(hwnd, down, press, p1) == 0 {
            return Err("押下を送信できません。両方のアプリを通常権限で起動してください。");
        }
        if PostMessageW(hwnd, up, release, p2) == 0 {
            return Err("解放を送信できません。ゲームの入力状態を確認してください。");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::{Ocr, normalize, tests::sample};
    use minecraft_fishing_tool::{
        fishing::{Action, Fishing, State},
        subtitle::DEFAULTS,
    };
    #[test]
    fn captions_to_key_messages() {
        // The sink is an invisible message-only HWND in this test process.
        unsafe {
            let h = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!h.is_null());
            let mut engine = Ocr::new().unwrap();
            let mut f = Fishing::begin(0, 800);
            let rules = crate::settings::Settings::default().compile().unwrap();
            let mut sent = vec![];
            for (time, idx) in [
                (1, None),
                (310, None),
                (350, Some(0)),
                (410, Some(0)),
                (600, None),
                (950, None),
                (1000, Some(1)),
                (1070, Some(1)),
                (1200, Some(2)),
                (1300, Some(2)),
                (1870, Some(2)),
                (2000, Some(0)),
                (2100, Some(0)),
            ] {
                let img = sample(idx.map(|n| DEFAULTS[n]).unwrap_or(""));
                let values = engine.read(&img, 1, time).unwrap();
                let words = values.iter().map(|v| normalize(v)).collect::<Vec<_>>();
                let rows = words
                    .iter()
                    .map(|v| (v.as_str(), rules.check(v)))
                    .collect::<Vec<_>>();
                if f.observe(time, time, &rows) == Action::Use {
                    post_pair(h, b'K', 1280, 720).unwrap();
                    sent.push(time);
                }
            }
            assert_eq!(sent, [1000, 1870]);
            assert_eq!(f.cycles, 1);
            assert_eq!(f.state, State::Waiting);
            let mut msg = MSG::default();
            for expected in [WM_KEYDOWN, WM_KEYUP, WM_KEYDOWN, WM_KEYUP] {
                assert_ne!(
                    PeekMessageW(&mut msg, h, WM_KEYDOWN, WM_KEYUP, PM_REMOVE),
                    0
                );
                assert_eq!((msg.message, msg.wParam), (expected, b'K' as usize));
                assert_eq!(
                    (msg.lParam >> 30) & 3,
                    if expected == WM_KEYUP { 3 } else { 0 }
                );
            }
            assert_eq!(
                PeekMessageW(&mut msg, h, WM_KEYDOWN, WM_KEYUP, PM_REMOVE),
                0
            );
            for (key, down, up, pressed) in [
                (RIGHT_CLICK, WM_RBUTTONDOWN, WM_RBUTTONUP, 2),
                (LEFT_CLICK, WM_LBUTTONDOWN, WM_LBUTTONUP, 1),
            ] {
                post_pair(h, key, 1280, 720).unwrap();
                for (expected, flags) in [(down, pressed), (up, 0)] {
                    assert_ne!(
                        PeekMessageW(&mut msg, h, WM_LBUTTONDOWN, WM_RBUTTONUP, PM_REMOVE),
                        0
                    );
                    assert_eq!(
                        (msg.message, msg.wParam, msg.lParam),
                        (expected, flags, 360 << 16 | 640)
                    );
                }
                assert_eq!(
                    PeekMessageW(&mut msg, h, WM_LBUTTONDOWN, WM_RBUTTONUP, PM_REMOVE),
                    0
                );
            }
            DestroyWindow(h);
        }
    }
}
