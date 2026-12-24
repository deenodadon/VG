// started with a click on Windows: only the game, no console window behind it
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cards;
mod engine;
mod files;
mod net;
mod scraper;
mod settings;
mod ui;
mod updater;
#[cfg(test)]
mod tests_mod;

use ui::VanguardApp;

#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Card art, the playmat and saved data are looked up next to the program, so it
/// works the same when started from a shortcut, a file manager or a terminal.
fn use_program_folder() {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        if dir.join("assets").is_dir() {
            let _ = std::env::set_current_dir(dir);
        }
    }
}

/// What went wrong is written down here, so it can be sent to whoever fixes the game.
const ERRORS: &str = "data/error.txt";

fn note_error(what: &str) {
    let path = std::path::Path::new(ERRORS);
    let before = std::fs::read_to_string(path).unwrap_or_default();
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // the newest first, and not without end
    let text: String = format!("version {}, time {}\n{}\n\n{}", env!("CARGO_PKG_VERSION"), when, what, before).chars().take(20_000).collect();
    let _ = files::write_whole(path, &text);
}

/// If the program trips over something, write down where. The window is gone if that happens
/// while it is drawn, so then say so too.
fn note_errors() {
    let usual = std::panic::take_hook();
    static THOUGHT: std::sync::Once = std::sync::Once::new();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().name() == Some(engine::bot::think::NAME) {
            // the bot leaves this thought out and goes on; once is enough to find out why
            THOUGHT.call_once(|| note_error(&format!("The bot tripped over a thought: {}", info)));
            return;
        }
        note_error(&info.to_string());
        usual(info);
        if std::thread::current().name() == Some("main") {
            // in a thread of its own: the broken window must not be drawn again meanwhile
            let _ = std::thread::spawn(|| tell(&format!("The game ran into an error and has to close. What happened is written down in {}.", ERRORS))).join();
        }
    }));
}

/// Say something without the window of the game.
#[cfg(windows)]
fn tell(text: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(window: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    const ERROR: u32 = 0x10;
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Cardfight!! Vanguard").as_ptr(), ERROR) };
}

#[cfg(not(windows))]
fn tell(text: &str) {
    eprintln!("{}", text);
}

fn main() {
    // used by the updater to check that a downloaded build starts on this system
    if std::env::args().any(|a| a == "--version") {
        println!("vanguard_rs {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    use_program_folder();
    note_errors();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Cardfight!! Vanguard — Automated Simulator")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([1024.0, 680.0]),
        ..Default::default()
    };

    let shown = eframe::run_native(
        "Cardfight!! Vanguard Automated",
        options,
        Box::new(|cc| Ok(Box::new(VanguardApp::new(cc)))),
    );
    if let Err(e) = shown {
        let what = format!("The window of the game could not be opened: {}", e);
        note_error(&what);
        tell(&format!("{}\nThe game needs a graphics driver with OpenGL 2 or newer.", what));
        std::process::exit(1);
    }
}
