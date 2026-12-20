mod cards;
mod engine;
mod net;
mod scraper;
mod ui;
#[cfg(test)]
mod tests_mod;

use ui::VanguardApp;

fn main() -> eframe::Result<()> {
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
