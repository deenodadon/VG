mod cards;
mod engine;
mod net;
mod scraper;
mod settings;
mod ui;
mod updater;
#[cfg(test)]
mod tests_mod;

use ui::VanguardApp;

/// Card art, the playmat and saved data are looked up next to the program, so it
/// works the same when started from a shortcut, a file manager or a terminal.
fn use_program_folder() {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        if dir.join("assets").is_dir() {
            let _ = std::env::set_current_dir(dir);
        }
    }
}

fn main() -> eframe::Result<()> {
    // used by the updater to check that a downloaded build starts on this system
    if std::env::args().any(|a| a == "--version") {
        println!("vanguard_rs {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    use_program_folder();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Cardfight!! Vanguard — Automated Simulator")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([1024.0, 680.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Cardfight!! Vanguard Automated",
        options,
        Box::new(|cc| Ok(Box::new(VanguardApp::new(cc)))),
    )
}
