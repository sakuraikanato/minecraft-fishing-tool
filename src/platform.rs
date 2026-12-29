//! Process emergency stops and session changes independently of Rune's window lifetimes.
use std::{
    os::windows::io::AsRawHandle,
    ptr::{from_ref, null, null_mut},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        RemoteDesktop::{
            NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
            WTSUnRegisterSessionNotification,
        },
        Threading::{GetCurrentThreadId, WaitForSingleObject},
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const TIMEOUT: Duration = Duration::from_secs(2);
const UNAVAILABLE: &str = "緊急停止の監視に応答がありません。アプリを再起動してください。";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Emergency,
    Locked,
    Unlocked,
}

struct Rebind {
    key: u32,
    reply: Sender<Result<(), String>>,
}

pub struct Platform {
    worker: JoinHandle<()>,
    thread_id: u32,
    requests: Option<Sender<Rebind>>,
    events: Receiver<Event>,
}

impl Platform {
    /// Call only for an interactive launch. The key is Settings::stop (5 for Ctrl+Alt+F5).
    pub fn start(hotkey: u32) -> Result<Self, String> {
        let (events_tx, events) = mpsc::channel();
        let (requests, commands) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("platform".into())
            .spawn(move || {
                let mut window = match Listener::new(&events_tx, hotkey) {
                    Ok(window) => window,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                // Creating the HWND also creates the thread's message queue.
                if ready.send(Ok(unsafe { GetCurrentThreadId() })).is_ok() {
                    window.run(commands);
                }
            })
            .map_err(|e| format!("緊急停止の監視を開始できません。{e}"))?;
        let thread_id = started.recv_timeout(TIMEOUT).map_err(|_| UNAVAILABLE)??;
        Ok(Self {
            worker,
            thread_id,
            requests: Some(requests),
            events,
        })
    }

    pub fn rebind(&mut self, hotkey: u32) -> Result<(), String> {
        let (reply, result) = mpsc::channel();
        self.requests
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .send(Rebind { key: hotkey, reply })
            .map_err(|_| UNAVAILABLE)?;
        self.wake();
        result.recv_timeout(TIMEOUT).map_err(|_| UNAVAILABLE)?
    }

    pub fn events(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.try_iter()
    }

    fn wake(&self) {
        // Commands never travel in the posted message. If the queue is full the worker
        // will check its mailbox after dispatching the very next message anyway.
        unsafe { PostThreadMessageW(self.thread_id, WM_NULL, 0, 0) };
    }
}

impl Drop for Platform {
    fn drop(&mut self) {
        drop(self.requests.take());
        self.wake();
        // Let the owning thread release its registrations before a subsequent launch,
        // without blocking Rune indefinitely if a system service is unresponsive.
        unsafe { WaitForSingleObject(self.worker.as_raw_handle(), TIMEOUT.as_millis() as u32) };
    }
}

struct Listener<'a> {
    events: &'a Sender<Event>,
    instance: HINSTANCE,
    class: Vec<u16>,
    hwnd: HWND,
    session: bool,
    hotkey: Option<u32>,
}

impl<'a> Listener<'a> {
    fn new(events: &'a Sender<Event>, hotkey: u32) -> Result<Self, String> {
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = crate::input::wide(&format!("MinecraftFishingTool.Platform.{}", unsafe {
            GetCurrentThreadId()
        }));
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if instance.is_null() || unsafe { RegisterClassW(&wc) } == 0 {
            return Err("監視ウィンドウを登録できません。".into());
        }
        let mut listener = Self {
            events,
            instance,
            class,
            hwnd: unsafe {
                CreateWindowExW(
                    0,
                    wc.lpszClassName,
                    null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    instance,
                    null(),
                )
            },
            session: false,
            hotkey: None,
        };
        let hwnd = listener.hwnd;
        if hwnd.is_null() {
            return Err("監視ウィンドウを作成できません。".into());
        }
        unsafe {
            let sender = from_ref(events) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, sender);
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != sender {
                return Err("監視ウィンドウを初期化できません。".into());
            }
            if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
                return Err(
                    "セッションの監視を登録できません。アプリを再起動してください。".into(),
                );
            }
        }
        listener.session = true;
        listener.bind(hotkey)?;
        Ok(listener)
    }

    fn bind(&mut self, hotkey: u32) -> Result<(), String> {
        let hwnd = self.hwnd;
        change_key(
            &mut self.hotkey,
            hotkey,
            |id, vk| unsafe {
                RegisterHotKey(hwnd, id, MOD_ALT | MOD_CONTROL | MOD_NOREPEAT, vk) != 0
            },
            |id| unsafe { UnregisterHotKey(hwnd, id) != 0 },
        )
    }

    fn run(&mut self, commands: Receiver<Rebind>) {
        let mut msg = MSG::default();
        loop {
            match commands.try_recv() {
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => (),
                Ok(request) => {
                    if request.reply.send(self.bind(request.key)).is_err() {
                        break;
                    }
                    continue;
                }
            }
            unsafe {
                if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                    break;
                }
                DispatchMessageW(&msg);
            }
        }
        // Never let automation continue after losing its emergency stop.
        let _ = self.events.send(Event::Locked);
    }
}

impl Drop for Listener<'_> {
    fn drop(&mut self) {
        unsafe {
            if let Some(key) = self.hotkey {
                UnregisterHotKey(self.hwnd, key as i32);
            }
            if self.session {
                WTSUnRegisterSessionNotification(self.hwnd);
            }
            if !self.hwnd.is_null() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
            }
            UnregisterClassW(self.class.as_ptr(), self.instance);
        }
    }
}

fn change_key(
    current: &mut Option<u32>,
    key: u32,
    register: impl FnOnce(i32, u32) -> bool,
    mut unregister: impl FnMut(i32) -> bool,
) -> Result<(), String> {
    if !(5..=11).contains(&key) {
        return Err("緊急停止キーは Ctrl+Alt+F5〜Ctrl+Alt+F11 です。".into());
    }
    if *current == Some(key) {
        return Ok(());
    }
    // Distinct IDs allow registering the replacement before releasing the old key.
    if !register(key as i32, VK_F1 as u32 + key - 1) {
        return Err("緊急停止キーを登録できません。詳細設定で別のキーを選択してください。".into());
    }
    if let Some(old) = *current
        && !unregister(old as i32)
    {
        unregister(key as i32);
        return Err("以前の緊急停止キーを解除できません。".into());
    }
    *current = Some(key);
    Ok(())
}

fn event(msg: u32, w: WPARAM) -> Option<Event> {
    match (msg, w as u32) {
        (WM_HOTKEY, 5..=11) => Some(Event::Emergency),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Some(Event::Locked),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => Some(Event::Unlocked),
        _ => None,
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(event) = event(msg, w) {
        // Listener borrows this sender from the thread stack and clears the slot before
        // destroying its window. Only the owning thread executes this window procedure.
        let sender = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Sender<Event>;
        if let Some(sender) = unsafe { sender.as_ref() } {
            let _ = sender.send(event);
        }
        return 0;
    }
    if msg == WM_CLOSE {
        return 0; // Only Listener::drop owns the lifetime of this message-only window.
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_emergency_and_session_lock_changes_are_forwarded() {
        assert_eq!(event(WM_HOTKEY, 5), Some(Event::Emergency));
        assert_eq!(event(WM_HOTKEY, 11), Some(Event::Emergency));
        assert_eq!(event(WM_HOTKEY, 12), None);
        assert_eq!(
            event(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize),
            Some(Event::Locked)
        );
        assert_eq!(
            event(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as usize),
            Some(Event::Unlocked)
        );
        assert_eq!(event(WM_WTSSESSION_CHANGE, 1), None);
        assert_eq!(event(WM_NULL, 5), None);
    }

    #[test]
    fn rebinding_preserves_working_registration_on_conflict() {
        let mut key = Some(5);
        assert!(change_key(&mut key, 0, |_, _| unreachable!(), |_| unreachable!()).is_err());
        change_key(&mut key, 5, |_, _| unreachable!(), |_| unreachable!()).unwrap();
        assert!(change_key(&mut key, 11, |_, _| false, |_| unreachable!()).is_err());
        assert_eq!(key, Some(5));
        change_key(
            &mut key,
            11,
            |id, vk| id == 11 && vk == VK_F11 as u32,
            |id| id == 5,
        )
        .unwrap();
        assert_eq!(key, Some(11));
    }

    #[test]
    fn failed_release_rolls_back_new_registration() {
        let mut key = Some(8);
        let mut released = Vec::new();
        assert!(
            change_key(
                &mut key,
                6,
                |_, _| true,
                |id| {
                    released.push(id);
                    id == 6
                }
            )
            .is_err()
        );
        assert_eq!(released, [8, 6]);
        assert_eq!(key, Some(8));
    }
}
