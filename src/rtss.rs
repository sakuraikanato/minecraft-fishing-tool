//! The RTSS profile SDK operates on the profile most recently loaded in this
//! process. Use it once, before Rune creates a swap chain, on the main thread.
use std::{
    ffi::{CStr, OsString, c_char},
    mem::{size_of, transmute},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{from_mut, null_mut},
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_SUCCESS, FreeLibrary, GetLastError, HMODULE,
            WAIT_OBJECT_0,
        },
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Memory::{FILE_MAP_READ, OpenFileMappingW},
            Registry::{
                HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY,
                RegGetValueW,
            },
            Threading::{GetExitCodeProcess, WaitForSingleObject},
        },
        UI::{
            Shell::{
                IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
                ShellExecuteExW,
            },
            WindowsAndMessaging::{
                IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_YESNO, MessageBoxW, SW_SHOWNORMAL,
            },
        },
    },
    core::w,
};

// An empty name means Global. Keep a fixed, nonempty name even if the caller
// is renamed or passed an arbitrary command line.
const PROFILE: &CStr = c"MinecraftFishingTool.exe";
const PROPERTY: &CStr = c"EnableOSD";

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    AlreadyOff,
    Disabled,
    Unavailable,
    NotSaved,
}

pub(crate) fn prepare() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if !is_tool(&exe) {
        return;
    }
    let Some(dll) = installation() else {
        return;
    };
    let outcome = configure(&dll);
    if outcome != Outcome::NotSaved || !server_running() {
        return;
    }
    // Program Files normally denies writes to a standard user. Only retry
    // for the registered SDK under Program Files, and never elevate the GUI.
    if unsafe { IsUserAnAdmin() } == 0 && protected_install(&dll) {
        let consent = unsafe {
            MessageBoxW(
                null_mut(),
                w!(
                    "RTSSの設定を保存するにはWindowsの承認が必要です。\nこのツールだけパフォーマンス表示をオフにしますか？\n\n「はい」で設定専用の処理を実行します。ゲームの設定は変わりません。「いいえ」でそのまま起動します。"
                ),
                w!("Minecraft Fishing Tool / RTSS"),
                MB_YESNO | MB_ICONINFORMATION,
            )
        };
        if consent != IDYES || request_profile_save(&exe) {
            return;
        }
    }
    unsafe {
        MessageBoxW(
            null_mut(),
            w!(
                "RTSSの設定を保存できませんでした。ツールはそのまま起動します。\n必要に応じてRTSSで MinecraftFishingTool.exe の On-Screen Display support をオフにしてください。"
            ),
            w!("Minecraft Fishing Tool / RTSS"),
            MB_ICONWARNING,
        );
    }
}

pub(crate) fn profile_exit_code() -> i32 {
    if !std::env::current_exe().is_ok_and(|p| is_tool(&p)) {
        return 1;
    }
    let Some(dll) = installation() else {
        return 1;
    };
    if !protected_install(&dll) {
        return 1;
    }
    match configure(&dll) {
        Outcome::AlreadyOff | Outcome::Disabled => 0,
        _ => 1,
    }
}

fn configure(path: &Path) -> Outcome {
    let Some(sdk) = Sdk::open(path) else {
        return Outcome::Unavailable;
    };
    disable_osd(&sdk)
}
fn is_tool(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("MinecraftFishingTool.exe"))
}
fn registry_path(key: *const u16, value: *const u16, view: u32) -> Option<PathBuf> {
    let mut data = [0u16; 1024];
    let mut bytes = size_of_val(&data) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            value,
            view | RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = data.iter().position(|&v| v == 0)?;
    let path = PathBuf::from(OsString::from_wide(&data[..end]));
    path.is_absolute().then_some(path)
}
fn installation() -> Option<PathBuf> {
    // RTSS is normally a 32-bit installation, even on x64.
    [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY]
        .into_iter()
        .find_map(|view| {
            let path = registry_path(w!(r"Software\Unwinder\RTSS"), w!("InstallPath"), view)?;
            if !path.file_name()?.eq_ignore_ascii_case("RTSS.exe") || !path.is_file() {
                return None;
            }
            let path = path.with_file_name("RTSSHooks64.dll");
            path.is_file().then_some(path)
        })
}

fn protected_install(dll: &Path) -> bool {
    let Ok(path) = dll.canonicalize() else {
        return false;
    };
    [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY]
        .into_iter()
        .any(|view| {
            registry_path(
                w!(r"Software\Microsoft\Windows\CurrentVersion"),
                w!("ProgramFilesDir"),
                view,
            )
            .and_then(|root| root.canonicalize().ok())
            .is_some_and(|root| path.starts_with(root))
        })
}
fn server_running() -> bool {
    // Only check existence. No shared memory is mapped or modified.
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ, 0, w!("RTSSSharedMemoryV2"));
        if h.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        CloseHandle(h);
        true
    }
}

fn request_profile_save(exe: &Path) -> bool {
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: path.as_ptr(),
        lpParameters: w!("--rtss-profile"),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return false;
        }
        let launched = ShellExecuteExW(&mut info);
        CoUninitialize();
        if launched == 0 || info.hProcess.is_null() {
            return false;
        }
        let mut code = 1;
        let ok = WaitForSingleObject(info.hProcess, 10000) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0
            && code == 0;
        CloseHandle(info.hProcess);
        ok
    }
}

trait Profiles {
    fn load(&self, name: &CStr);
    fn get(&self, key: &CStr) -> Option<u32>;
    fn set(&self, key: &CStr, value: u32) -> bool;
    fn save(&self, name: &CStr);
    fn update(&self);
}

fn disable_osd(api: &impl Profiles) -> Outcome {
    api.load(PROFILE);
    match api.get(PROPERTY) {
        Some(0) => return Outcome::AlreadyOff,
        Some(1) => {}
        _ => return Outcome::Unavailable,
    }
    if !api.set(PROPERTY, 0) {
        return Outcome::Unavailable;
    }
    api.save(PROFILE);
    // RTSS SaveProfile returns void. Reload before announcing an update.
    api.load(PROFILE);
    if api.get(PROPERTY) != Some(0) {
        return Outcome::NotSaved;
    }
    api.update();
    Outcome::Disabled
}

// Signatures from the SDK's RTSSProfileInterface.h. DWORD and BOOL are
// 32 bits on Win64. The x64 DLL uses the same ABI for both calling conventions.
type Export = unsafe extern "system" fn() -> isize;
type ProfileFn = unsafe extern "C" fn(*const c_char);
type PropertyFn = unsafe extern "C" fn(*const c_char, *mut u8, u32) -> i32;
type UpdateFn = unsafe extern "C" fn();
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
struct Sdk {
    _library: Library,
    load: ProfileFn,
    get: PropertyFn,
    set: PropertyFn,
    save: ProfileFn,
    update: UpdateFn,
}
impl Sdk {
    fn open(path: &Path) -> Option<Self> {
        if !path.is_absolute() || !path.is_file() {
            return None;
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // Never search beside the fishing executable or in the working directory.
        let handle =
            unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if handle.is_null() {
            return None;
        }
        let library = Library(handle);
        // SAFETY: resolve the complete SDK surface before the first profile call.
        // The module is held by this instance for the lifetime of its functions.
        unsafe {
            let resolve = |name: &CStr| GetProcAddress(handle, name.as_ptr().cast());
            Some(Self {
                _library: library,
                load: transmute::<Export, ProfileFn>(resolve(c"LoadProfile")?),
                get: transmute::<Export, PropertyFn>(resolve(c"GetProfileProperty")?),
                set: transmute::<Export, PropertyFn>(resolve(c"SetProfileProperty")?),
                save: transmute::<Export, ProfileFn>(resolve(c"SaveProfile")?),
                update: transmute::<Export, UpdateFn>(resolve(c"UpdateProfiles")?),
            })
        }
    }
}
impl Profiles for Sdk {
    fn load(&self, name: &CStr) {
        unsafe { (self.load)(name.as_ptr()) }
    }
    fn get(&self, key: &CStr) -> Option<u32> {
        let mut value = u32::MAX;
        let ok = unsafe {
            (self.get)(
                key.as_ptr(),
                from_mut(&mut value).cast(),
                size_of::<u32>() as u32,
            )
        };
        (ok != 0).then_some(value)
    }
    fn set(&self, key: &CStr, mut value: u32) -> bool {
        unsafe {
            (self.set)(
                key.as_ptr(),
                from_mut(&mut value).cast(),
                size_of::<u32>() as u32,
            ) != 0
        }
    }
    fn save(&self, name: &CStr) {
        unsafe { (self.save)(name.as_ptr()) }
    }
    fn update(&self) {
        unsafe { (self.update)() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    // Model the SDK's separate in-memory and persisted copies. In particular,
    // SaveProfile may silently fail even after a successful SetProfileProperty.
    struct Fake {
        disk: Cell<Option<u32>>,
        current: Cell<Option<u32>>,
        set_ok: bool,
        writable: bool,
        saves: Cell<u32>,
        updates: Cell<u32>,
    }

    impl Fake {
        fn new(osd: Option<u32>) -> Self {
            Self {
                disk: Cell::new(osd),
                current: Cell::new(None),
                set_ok: true,
                writable: true,
                saves: Cell::new(0),
                updates: Cell::new(0),
            }
        }
    }

    impl Profiles for Fake {
        fn load(&self, name: &CStr) {
            assert_eq!(name, c"MinecraftFishingTool.exe");
            self.current.set(self.disk.get());
        }
        fn get(&self, key: &CStr) -> Option<u32> {
            assert_eq!(key, c"EnableOSD");
            self.current.get()
        }
        fn set(&self, key: &CStr, value: u32) -> bool {
            assert_eq!(key, c"EnableOSD");
            assert_eq!(value, 0);
            assert_eq!(self.current.get(), Some(1));
            self.current.set(Some(value));
            self.set_ok
        }
        fn save(&self, name: &CStr) {
            assert_eq!(name, c"MinecraftFishingTool.exe");
            self.saves.set(self.saves.get() + 1);
            if self.writable {
                self.disk.set(self.current.get());
            }
        }
        fn update(&self) {
            assert_eq!(self.disk.get(), Some(0));
            self.updates.set(self.updates.get() + 1);
        }
    }

    #[test]
    fn saves_only_the_tools_osd_once() {
        let api = Fake::new(Some(1));
        assert_eq!(disable_osd(&api), Outcome::Disabled);
        assert_eq!(disable_osd(&api), Outcome::AlreadyOff);
        assert_eq!((api.saves.get(), api.updates.get()), (1, 1));
    }

    #[test]
    fn no_writes_for_off_or_unsupported_settings() {
        for (initial, outcome) in [
            (Some(0), Outcome::AlreadyOff),
            (Some(2), Outcome::Unavailable),
            (None, Outcome::Unavailable),
        ] {
            let api = Fake::new(initial);
            assert_eq!(disable_osd(&api), outcome);
            assert_eq!((api.saves.get(), api.updates.get()), (0, 0));
        }
        let api = Fake {
            set_ok: false,
            ..Fake::new(Some(1))
        };
        assert_eq!(disable_osd(&api), Outcome::Unavailable);
        assert_eq!((api.saves.get(), api.updates.get()), (0, 0));
    }

    #[test]
    fn detects_a_silent_write_failure_before_refreshing() {
        let api = Fake {
            writable: false,
            ..Fake::new(Some(1))
        };
        assert_eq!(disable_osd(&api), Outcome::NotSaved);
        assert_eq!(api.disk.get(), Some(1));
        assert_eq!(api.updates.get(), 0);
    }

    #[test]
    fn ignores_renamed_binaries_and_missing_libraries() {
        assert!(is_tool(Path::new(r"C:\日本語\minecraftfishingtool.EXE")));
        for name in [
            "javaw.exe",
            "java.exe",
            "Global",
            "",
            "MinecraftFishingTool.exe.bak",
        ] {
            assert!(!is_tool(Path::new(name)));
        }
        assert!(Sdk::open(Path::new("RTSSHooks64.dll")).is_none());
        let missing = std::env::current_exe().unwrap().join("RTSSHooks64.dll");
        assert_eq!(configure(&missing), Outcome::Unavailable);
        assert!(!protected_install(&missing));
        assert_eq!(profile_exit_code(), 1);
    }
}
