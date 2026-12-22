use crate::cards::CardDef;
use crate::engine::protocol::{CardAbilitySummary, CardSnap, EffectStatus};
use crate::ui::textures::TextureCache;
use egui::{text::LayoutJob, Color32, RichText, TextFormat, Ui, Vec2};

pub fn draw_card_inspector_snap(
    ui: &mut Ui,
    card: &CardSnap,
    effect_ready: bool,
    ability_summary: Option<&CardAbilitySummary>,
    textures: &mut TextureCache,
    ctx: &egui::Context,
) {
    ui.vertical(|ui| {
        ui.label(RichText::new(&card.name).strong().size(16.0).color(Color32::WHITE));
        ui.add_space(4.0);
        if let Some(tex) = textures.get_or_load(ctx, &card.id, &card.image) {
            let max_w = ui.available_width().min(220.0);
            let aspect = tex.size_vec2().y / tex.size_vec2().x.max(1.0);
            ui.centered_and_justified(|ui| {
                ui.image((tex.id(), Vec2::new(max_w, (max_w * aspect).min(270.0))));
            });
        }
        ui.add_space(4.0);
        if effect_ready {
            egui::Frame::NONE
                .fill(Color32::from_rgb(165, 75, 0))
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.label(RichText::new("★ EFFECT READY — click card to activate!").strong().size(12.0).color(Color32::WHITE));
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
        ui.separator();
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            ui.label(highlight_card_text(&card.text));
            if let Some(summary) = ability_summary {
                ui.add_space(6.0);
                ui.label(RichText::new("RULE ELIGIBILITY").strong().size(11.0).color(Color32::from_rgb(165, 200, 245)));
                for ab in &summary.abilities {
                    let (badge, bcol) = match ab.status {
                        EffectStatus::Ready => ("READY", Color32::from_rgb(255, 155, 30)),
                        EffectStatus::Standby => ("STANDBY", Color32::from_rgb(255, 220, 60)),
                        EffectStatus::Active => ("ACTIVE", Color32::from_rgb(85, 225, 145)),
                        EffectStatus::Unverified => ("CHECK COND", Color32::from_rgb(240, 190, 90)),
                        EffectStatus::Blocked => ("LOCKED", Color32::from_rgb(155, 160, 175)),
                    };
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(20, 26, 44))
                        .stroke(egui::Stroke::new(1.0, bcol.linear_multiply(0.7)))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("[{}]", ab.kind)).small().strong().color(Color32::from_rgb(215, 225, 245)));
                                ui.label(RichText::new(badge).small().strong().color(bcol));
                            });
                            for chk in &ab.checks {
                                let (sym, ccol) = if chk.passed {
                                    ("✓", Color32::from_rgb(110, 235, 145))
                                } else {
                                    ("✗", Color32::from_rgb(255, 125, 115))
                                };
                                ui.label(RichText::new(format!("{} {}", sym, chk.detail)).size(10.5).color(ccol));
                            }
                        });
                    ui.add_space(3.0);
                }
            }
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
