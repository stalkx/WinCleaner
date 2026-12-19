#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = clearwin_app::run() {
        eprintln!("ClearWin failed to start: {error}");
        std::process::exit(1);
    }
}
