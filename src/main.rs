#![cfg_attr(
    all(not(debug_assertions), not(feature = "test-build")),
    windows_subsystem = "windows"
)]
mod capture;
mod config;
mod controller;
mod glyph;
mod input;
mod matching;
mod ocr;
mod platform;
mod rtss;
mod settings;
mod ui;
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--licenses")) {
        // The GUI build has no console. Export the embedded notices beside the EXE.
        let result = std::env::current_exe().and_then(|path| {
            let path = path.with_file_name("FishingTool-Licenses.txt");
            let notices = concat!(
                include_str!("../assets/NOTICES.txt"),
                "\n",
                include_str!("../assets/RUNE-NOTICES.txt")
            )
            .as_bytes();
            if std::fs::read(&path).is_ok_and(|b| b == notices) {
                return Ok(());
            }
            use std::io::Write;
            std::fs::File::create_new(path)?.write_all(notices)
        });
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--init-config")) {
        let result = config::ConfigFile::beside_exe().and_then(|mut file| file.load());
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--self-test")) {
        // Noninteractive packaging check: never search for games, capture a screen
        // or register/send keys.
        let result = crate::ocr::Ocr::new().is_ok() && ui::check_startup();
        std::process::exit(if result { 0 } else { 1 });
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--rtss-profile")) {
        // This mode is limited to the one RTSS profile. Never start the GUI,
        // capture, input, or a second authorization request from this branch.
        std::process::exit(rtss::profile_exit_code());
    }
    if !rune::is_headless() {
        rtss::prepare();
    }
    ui::run()
}
