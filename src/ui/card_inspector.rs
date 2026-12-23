use crate::cards::CardDef;
use crate::engine::protocol::CardSnap;
use crate::engine::watcher::{EffectWatch, WatchState};
use crate::ui::textures::TextureCache;
use egui::{text::LayoutJob, Color32, RichText, TextFormat, Ui, Vec2};

/// The panel for the card under the mouse on the table: picture on the left, everything
/// it says on the right. It never grows past `size`; the text is as large as fits, and
/// what still does not fit is scrolled with the mouse wheel, because the mouse has to
/// stay on the card.
#[allow(clippy::too_many_arguments)]
pub fn draw_card_inspector_snap(
    ui: &mut Ui,
    card: &CardSnap,
    effect_ready: bool,
    effects: &[&EffectWatch],
    textures: &mut TextureCache,
    ctx: &egui::Context,
    size: Vec2,
    wheel: bool,
) {
    let tex = textures.get_or_load(ctx, &card.id, &card.image);
    let pic_w = if tex.is_none() { 0.0 } else if size.x >= 560.0 { 230.0 } else if size.x >= 430.0 { 160.0 } else { 0.0 };
    let gap = 12.0;
    let text_w = if pic_w > 0.0 { size.x - pic_w - gap } else { size.x };
    let top = ui.cursor().top();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if pic_w > 0.0 {
            if let Some(tex) = tex {
                let aspect = tex.size_vec2().y / tex.size_vec2().x.max(1.0);
                ui.image((tex.id(), Vec2::new(pic_w, (pic_w * aspect).min(size.y))));
            }
            ui.add_space(gap);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(text_w);
            ui.label(RichText::new(drawable(&card.name)).font(crate::ui::theme::display(22.0)).color(Color32::WHITE));
            if effect_ready {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(165, 75, 0))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new("EFFECT READY - click the card to use it").strong().size(14.0).color(Color32::WHITE));
                    });
            }
            ui.horizontal_wrapped(|ui| {
                let stat = |s: String| RichText::new(s).size(15.0).strong();
                ui.label(stat(format!("G{}", card.grade)).color(Color32::from_rgb(140, 210, 255)));
                if card.base_power > 0 || card.power > 0 {
                    let pcol = if card.power > card.base_power {
                        Color32::from_rgb(110, 255, 130)
                    } else if card.power < card.base_power {
                        Color32::from_rgb(255, 110, 110)
                    } else {
                        Color32::from_rgb(235, 235, 245)
                    };
                    let pw_str = if card.power >= 100_000_000 { "100M+".into() } else { card.power.to_string() };
                    ui.label(stat(format!("PWR {}", pw_str)).color(pcol));
                }
                if card.shield > 0 {
                    ui.label(stat(format!("SHD {}", card.shield)).color(Color32::from_rgb(170, 225, 255)));
                }
                ui.label(stat(format!("CRIT {}", card.critical)).color(Color32::from_rgb(255, 215, 80)));
                if let Some(t) = card.trigger {
                    let [r, g, b] = t.color();
                    ui.label(stat(format!("{} TRIGGER", t.label())).color(Color32::from_rgb(r, g, b)));
                }
            });
            ui.separator();

            let room = (size.y - (ui.cursor().top() - top)).max(60.0);
            let (galley, fits) = fit_text(ui, text_w - 12.0, room, |px| {
                let mut job = LayoutJob::default();
                for w in effects {
                    let (word, col) = state_look(w.state);
                    let mut line = format!("[{}] {}", w.kind.tag(), word);
                    match w.state {
                        WatchState::Blocked => line.push_str(&format!(": {}", w.reasons.join("; "))),
                        WatchState::Armed => line.push_str(&format!(": {}", w.timing)),
                        _ => {}
                    }
                    job.append(&format!("{}\n", line), 0.0, TextFormat { font_id: egui::FontId::proportional(px), color: col, ..Default::default() });
                }
                if !effects.is_empty() { job.append("\n", 0.0, TextFormat { font_id: egui::FontId::proportional(px * 0.5), ..Default::default() }); }
                append_card_text(&mut job, &card.text, px);
                job
            });
            if fits {
                let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
                ui.painter().galley(rect.min, galley, Color32::WHITE);
                return;
            }

            // more than the panel holds
            let hint = 22.0;
            let view = room - hint;
            let most = (galley.size().y - view).max(0.0);
            let key = egui::Id::new("vg_inspect_scroll");
            let (was, mut off) = ctx.data(|d| d.get_temp::<(u64, f32)>(key)).unwrap_or((card.uid, 0.0));
            if was != card.uid { off = 0.0; }
            if wheel { off -= ctx.input(|i| i.smooth_scroll_delta.y); }
            off = off.clamp(0.0, most);
            ctx.data_mut(|d| d.insert_temp(key, (card.uid, off)));

            let (rect, _) = ui.allocate_exact_size(Vec2::new(text_w, view), egui::Sense::hover());
            let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            paint.galley(rect.min - Vec2::new(0.0, off), galley.clone(), Color32::WHITE);
            let bar_h = (view * view / galley.size().y).max(24.0);
            let bar_y = rect.top() + (view - bar_h) * off / most.max(1.0);
            let bar = |y: f32, h: f32| egui::Rect::from_min_size(egui::pos2(rect.right() - 5.0, y), Vec2::new(5.0, h));
            paint.rect_filled(bar(rect.top(), view), 2.5, Color32::from_rgba_unmultiplied(110, 225, 255, 35));
            paint.rect_filled(bar(bar_y, bar_h), 2.5, Color32::from_rgb(110, 225, 255));
            let words = if !wheel { "Point at the card itself and use the mouse wheel to read on" } else if off < most - 1.0 { "Mouse wheel: more text below" } else { "Mouse wheel: back up" };
            ui.label(RichText::new(words).size(13.0).strong().color(Color32::from_rgb(110, 225, 255)));
        });
    });
}

/// Lays the text out as large as the room allows. The second value is false if it does
/// not even fit at the smallest size that is comfortable to read.
fn fit_text(ui: &Ui, width: f32, room: f32, make: impl Fn(f32) -> LayoutJob) -> (std::sync::Arc<egui::Galley>, bool) {
    let mut px = 18.0;
    loop {
        let mut job = make(px);
        job.wrap.max_width = width;
        let g = ui.fonts(|f| f.layout_job(job));
        if g.size().y <= room { return (g, true); }
        if px <= 15.0 { return (g, false); }
        px -= 1.0;
    }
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
        // the saved decks below need some room too
        let room = (ui.available_height() - 250.0).max(240.0);
        egui::ScrollArea::vertical().id_salt("inspect_def").max_height(room).show(ui, |ui| {
            ui.label(highlight_card_text(&def.text, 15.0));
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
            ui.set_width(340.0);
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
                let room = (ctx.screen_rect().height() - 130.0).max(200.0);
                let (galley, _) = fit_text(ui, 340.0, room, |px| highlight_card_text(&def.text, px));
                ui.label(galley);
            }
        });
    });
}

/// Dueling Nexus-style syntax highlighting for Cardfight!! Vanguard card text.
pub fn highlight_card_text(text: &str, px: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    append_card_text(&mut job, text, px);
    job
}

/// The game's fonts have no Japanese signs, so the ones in card texts would be empty boxes.
pub(crate) fn drawable(text: &str) -> String {
    text.replace('・', "• ")
        .chars()
        .map(|c| match c {
            '‐' => '-',
            '《' | '〈' => '<',
            '》' | '〉' => '>',
            '。' => '.',
            '、' => ',',
            '\u{3000}' | '\u{a0}' => ' ',
            // full-width letters, digits and signs
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            c => c,
        })
        .collect()
}

fn append_card_text(job: &mut LayoutJob, text: &str, px: f32) {
    let font = egui::FontId::proportional(px);
    let normal = TextFormat { font_id: font.clone(), color: Color32::from_rgb(225, 230, 242), ..Default::default() };
    let header = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 165, 65), ..Default::default() };
    let cost_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 120, 120), ..Default::default() };
    let timing_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 225, 100), ..Default::default() };

    let text = drawable(text);
    let mut first = true;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // a gap between two effects
        if !std::mem::take(&mut first) { job.append("\n\n", 0.0, TextFormat { font_id: egui::FontId::proportional(px * 0.75), ..Default::default() }); }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_text_has_no_empty_boxes_and_keeps_every_effect() {
        let job = highlight_card_text("[AUTO]：When this unit is placed，draw a card．\n\n・［Power］＋5000。\n[CONT](RC):This unit gets 《X》.", 15.0);
        assert!(!job.text.contains(['・', '：', '，', '［', '＋', '《', '。']), "{}", job.text);
        assert_eq!(job.text.matches("\n\n").count(), 2, "a gap between two effects, none at the end: {:?}", job.text);
        assert!(job.text.contains("• [Power]+5000.") && job.text.ends_with("<X>."), "{}", job.text);
    }

    /// The longest texts of the card list are over 1,200 letters.
    #[test]
    fn long_texts_shrink_before_they_scroll() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let lay = |n: usize, room: f32| fit_text(ui, 360.0, room, |px| highlight_card_text(&"[AUTO](RC):When this unit attacks, draw a card.\n".repeat(n), px));
                let (short, ok) = lay(2, 500.0);
                assert!(ok);
                let (long, ok) = lay(8, 500.0);
                assert!(ok && long.size().y <= 500.0 && long.rows[0].height() <= short.rows[0].height());
                let (_, ok) = lay(60, 500.0);
                assert!(!ok, "this one has to scroll");
            });
        });
    }
}
