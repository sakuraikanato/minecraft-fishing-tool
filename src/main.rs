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
mod settings;
mod ui;
fn main() {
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
    ui::run()
}
