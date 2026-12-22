use crate::cards::CardDef;
use crate::engine::protocol::CardSnap;
use crate::engine::watcher::{EffectWatch, WatchState};
use crate::ui::textures::TextureCache;
use egui::{text::LayoutJob, Color32, RichText, TextFormat, Ui, Vec2};

pub fn draw_card_inspector_snap(
    ui: &mut Ui,
    card: &CardSnap,
    effect_ready: bool,
    effects: &[&EffectWatch],
    textures: &mut TextureCache,
    ctx: &egui::Context,
) {
    ui.vertical(|ui| {
        ui.label(RichText::new(&card.name).font(crate::ui::theme::display(20.0)).color(Color32::WHITE));
        ui.add_space(4.0);
        if let Some(tex) = textures.get_or_load(ctx, &card.id, &card.image) {
            let max_w = ui.available_width().min(240.0);
            let aspect = tex.size_vec2().y / tex.size_vec2().x.max(1.0);
            ui.vertical_centered(|ui| {
                ui.image((tex.id(), Vec2::new(max_w, (max_w * aspect).min(330.0))));
            });
        }
        ui.add_space(4.0);
        if effect_ready {
            egui::Frame::NONE
                .fill(Color32::from_rgb(165, 75, 0))
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.label(RichText::new("EFFECT READY - click the card to use it").strong().size(12.0).color(Color32::WHITE));
                });
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("G{}", card.grade)).strong().color(Color32::from_rgb(140, 210, 255)));
            if card.base_power > 0 || card.power > 0 {
                let pcol = if card.power > card.base_power {
                    Color32::from_rgb(110, 255, 130)
                } else if card.power < card.base_power {
                    Color32::from_rgb(255, 110, 110)
                } else {
                    Color32::from_rgb(235, 235, 245)
                };
                let pw_str = if card.power >= 100_000_000 { "100M+".into() } else { card.power.to_string() };
                ui.label(RichText::new(format!("PWR {}", pw_str)).strong().color(pcol));
            }
            if card.shield > 0 {
                ui.label(RichText::new(format!("SHD {}", card.shield)).color(Color32::from_rgb(170, 225, 255)));
            }
            ui.label(RichText::new(format!("CRIT {}", card.critical)).color(Color32::from_rgb(255, 215, 80)));
        });
        if let Some(t) = card.trigger {
            let [r, g, b] = t.color();
            ui.label(RichText::new(format!("{} TRIGGER", t.label())).strong().color(Color32::from_rgb(r, g, b)));
        }
        if !effects.is_empty() {
            ui.separator();
            for w in effects.iter().take(5) {
                let (word, col) = state_look(w.state);
                let mut line = format!("[{}] {}", w.kind.tag(), word);
                match w.state {
                    WatchState::Blocked => line.push_str(&format!(": {}", w.reasons.join("; "))),
                    WatchState::Armed => line.push_str(&format!(": {}", w.timing)),
                    _ => {}
                }
                ui.label(RichText::new(line).size(13.0).strong().color(col));
            }
        }
        ui.separator();
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            ui.label(highlight_card_text(&card.text));
        });
    });
}

pub fn draw_card_inspector_def(
    ui: &mut Ui,
    def: &CardDef,
    textures: &mut TextureCache,
    ctx: &egui::Context,
) {
    ui.vertical(|ui| {
        ui.label(RichText::new(&def.name).strong().size(16.0).color(Color32::WHITE));
        ui.label(RichText::new(&def.id).small().color(Color32::from_rgb(150, 165, 195)));
        ui.add_space(4.0);
        if let Some(tex) = textures.get_or_load(ctx, &def.id, &def.image) {
            let max_w = ui.available_width().min(220.0);
            let aspect = tex.size_vec2().y / tex.size_vec2().x.max(1.0);
            ui.image((tex.id(), Vec2::new(max_w, (max_w * aspect).min(275.0))));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("G{}", def.grade)).strong().color(Color32::from_rgb(140, 210, 255)));
            ui.label(RichText::new(format!("PWR {}", def.power)).color(Color32::WHITE));
            ui.label(RichText::new(format!("SHD {}", def.shield)).color(Color32::from_rgb(170, 225, 255)));
            ui.label(RichText::new(format!("CRIT {}", def.critical)).color(Color32::from_rgb(255, 215, 80)));
        });
        if !def.nation.is_empty() || !def.clan.is_empty() {
            ui.label(RichText::new(format!("{} {}", def.nation, def.clan).trim()).small().color(Color32::from_rgb(190, 205, 230)));
        }
        if let Some(ref rep) = def.text_report {
            let col = match rep.status_label() {
                "FULL" => Color32::from_rgb(90, 230, 130),
                "PARTIAL" => Color32::from_rgb(255, 185, 70),
                _ => Color32::from_rgb(255, 110, 110),
            };
            ui.label(RichText::new(format!("Automation: {}", rep.status_label())).small().strong().color(col));
        }
        ui.separator();
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            ui.label(highlight_card_text(&def.text));
        });
    });
}

/// word and colour for the state of an effect
pub fn state_look(s: WatchState) -> (&'static str, Color32) {
    match s {
        WatchState::Ready => ("READY", Color32::from_rgb(255, 165, 60)),
        WatchState::Armed => ("WAITING", Color32::from_rgb(110, 225, 255)),
        WatchState::Active => ("ACTIVE", Color32::from_rgb(120, 240, 140)),
        WatchState::Blocked => ("NOT YET", Color32::from_rgb(190, 175, 170)),
        WatchState::Used => ("USED THIS TURN", Color32::from_rgb(140, 150, 165)),
        WatchState::Manual => ("BY HAND", Color32::from_rgb(230, 150, 255)),
    }
}

/// Wide card panel (picture left, details and full effect right) for hover pop-ups.
pub fn draw_card_popup(ui: &mut Ui, def: &CardDef, textures: &mut TextureCache, ctx: &egui::Context, loading: bool) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(230.0);
            if let Some(tex) = textures.get_or_load(ctx, &def.id, &def.image) {
                let aspect = tex.size_vec2().y / tex.size_vec2().x.max(1.0);
                ui.image((tex.id(), Vec2::new(230.0, (230.0 * aspect).min(330.0))));
            } else if loading {
                ui.add_space(120.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Loading picture...").small().weak());
                });
            } else {
                ui.label(RichText::new("No picture available").small().weak());
            }
        });
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.set_width(300.0);
            ui.label(RichText::new(&def.name).strong().size(17.0).color(Color32::WHITE));
            ui.label(RichText::new(&def.id).small().color(Color32::from_rgb(150, 165, 195)));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("G{}", def.grade)).strong().color(Color32::from_rgb(140, 210, 255)));
                ui.label(RichText::new(format!("PWR {}", def.power)).color(Color32::WHITE));
                ui.label(RichText::new(format!("SHD {}", def.shield)).color(Color32::from_rgb(170, 225, 255)));
                ui.label(RichText::new(format!("CRIT {}", def.critical)).color(Color32::from_rgb(255, 215, 80)));
            });
            if !def.nation.is_empty() || !def.clan.is_empty() {
                ui.label(RichText::new(format!("{} {}", def.nation, def.clan).trim()).small().color(Color32::from_rgb(190, 205, 230)));
            }
            ui.separator();
            if def.text.trim().is_empty() {
                ui.label(RichText::new("(no effect text)").weak());
            } else {
                ui.label(highlight_card_text(&def.text));
            }
        });
    });
}

/// Dueling Nexus-style syntax highlighting for Cardfight!! Vanguard card text.
pub fn highlight_card_text(text: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = egui::FontId::proportional(13.0);
    let normal = TextFormat { font_id: font.clone(), color: Color32::from_rgb(225, 230, 242), ..Default::default() };
    let header = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 165, 65), ..Default::default() };
    let cost_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 120, 120), ..Default::default() };
    let timing_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 225, 100), ..Default::default() };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut rest = trimmed;
        if rest.starts_with("[AUTO]") || rest.starts_with("[ACT]") || rest.starts_with("[CONT]") {
            if let Some(colon) = rest.find(':') {
                job.append(&rest[..=colon], 0.0, header.clone());
                rest = rest[colon + 1..].trim_start();
                job.append(" ", 0.0, normal.clone());
            }
        }
        if rest.starts_with("When ") || rest.starts_with("At ") || rest.starts_with("During ") || rest.starts_with("Limit Break") || rest.starts_with("Generation Break") {
            if let Some(comma) = rest.find(',') {
                job.append(&rest[..=comma], 0.0, timing_fmt.clone());
                rest = &rest[comma + 1..];
            }
        }
        // Highlight COST [...] inside the remainder
        while let Some(cpos) = rest.find("COST [") {
            job.append(&rest[..cpos], 0.0, normal.clone());
            let after = &rest[cpos..];
            if let Some(end) = after.find(']') {
                job.append(&after[..=end], 0.0, cost_fmt.clone());
                rest = &after[end + 1..];
            } else {
                job.append(after, 0.0, cost_fmt.clone());
                rest = "";
            }
        }
        if !rest.is_empty() {
            job.append(rest, 0.0, normal.clone());
        }
        job.append("\n\n", 0.0, normal.clone());
    }
    job
}
