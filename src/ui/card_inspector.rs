use crate::cards::{CardDef, CardType};
use crate::engine::protocol::CardSnap;
use crate::engine::watcher::{EffectWatch, WatchState};
use crate::ui::textures::TextureCache;
use crate::ui::theme;
use egui::{text::LayoutJob, Color32, RichText, Stroke, TextFormat, Ui, Vec2};

/// Small colored stat pill chip used in the card inspector (Grade / Power / Shield / Crit / Trigger).
/// A chip that does not fit into its line goes to the next one in one piece.
fn stat_chip(ui: &mut Ui, label: &str, color: Color32) -> egui::Response {
    let text = ui.painter().layout_no_wrap(label.to_string(), theme::display(13.5), color);
    let (rect, resp) = ui.allocate_exact_size(text.size() + Vec2::new(12.0, 4.0), egui::Sense::hover());
    ui.painter().rect(rect, 3.0, theme::a(color, 34), Stroke::new(1.0_f32, theme::a(color, 165)), egui::StrokeKind::Inside);
    ui.painter().galley(rect.min + Vec2::new(6.0, 2.0), text, color);
    resp
}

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
    let tex = textures.card(ctx, &card.id, &card.image);
    let pic_w = if tex.is_none() { 0.0 } else if size.x >= 560.0 { 224.0 } else if size.x >= 430.0 { 156.0 } else { 0.0 };
    let gap = 12.0;
    let text_w = if pic_w > 0.0 { size.x - pic_w - gap } else { size.x };
    let top = ui.cursor().top();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if pic_w > 0.0 {
            if let Some(tex) = tex {
                let aspect = tex.size_vec2().y / tex.size_vec2().x.max(1.0);
                let img_sz = Vec2::new(pic_w, (pic_w * aspect).min(size.y));
                let (rect, _) = ui.allocate_exact_size(img_sz, egui::Sense::hover());
                ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), Color32::WHITE);
                let border = if effect_ready { Color32::from_rgb(255, 145, 20) } else { theme::CYAN };
                ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.5_f32, theme::a(border, 200)), egui::StrokeKind::Inside);
            }
            ui.add_space(gap);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.set_width(text_w);
            // colored title bar accent
            let bar_col = if effect_ready { Color32::from_rgb(255, 145, 20) } else { theme::CYAN };
            let (bar, _) = ui.allocate_exact_size(Vec2::new(text_w, 3.0), egui::Sense::hover());
            ui.painter().rect_filled(bar, 1.0, bar_col);
            ui.label(RichText::new(drawable(&card.name)).font(theme::display(22.0)).color(Color32::WHITE));
            if effect_ready {
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(210, 95, 12, 225))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 210, 110)))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new("EFFECT READY — click the card to use it").font(theme::display(13.5)).color(Color32::WHITE));
                    });
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.spacing_mut().item_spacing.y = 4.0;
                stat_chip(ui, &format!("G{}", card.grade), Color32::from_rgb(135, 215, 255));
                if card.base_power > 0 || card.power > 0 {
                    let pcol = if card.power > card.base_power {
                        Color32::from_rgb(100, 245, 140)
                    } else if card.power < card.base_power {
                        Color32::from_rgb(255, 115, 115)
                    } else {
                        theme::GOLD
                    };
                    let pw_str = if card.power >= 100_000_000 { "100M+".into() } else { card.power.to_string() };
                    stat_chip(ui, &format!("PWR {}", pw_str), pcol);
                }
                if card.shield > 0 {
                    stat_chip(ui, &format!("SHD {}", card.shield), Color32::from_rgb(155, 225, 255));
                }
                match card.card_type {
                    CardType::Unit | CardType::G => { stat_chip(ui, &format!("CRIT {}", card.critical), Color32::from_rgb(255, 218, 92)); }
                    CardType::Order => { stat_chip(ui, "ORDER", theme::ICE); }
                    _ => {}
                }
                if let Some(t) = card.trigger {
                    let [r, g, b] = t.color();
                    stat_chip(ui, &format!("{} TRIGGER", t.label()), Color32::from_rgb(r, g, b));
                }
            });
            ui.separator();

            let room = (size.y - (ui.cursor().top() - top)).max(60.0);
            let (galley, fits) = fit_text(ui, text_w - 12.0, room, |px| {
                let mut job = LayoutJob::default();
                for w in effects {
                    let (word, col) = state_look_for(w);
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
            paint.rect_filled(bar(bar_y, bar_h), 2.5, theme::CYAN);
            let words = if !wheel { "Point at the card itself and use the mouse wheel to read on" } else if off < most - 1.0 { "Mouse wheel: more text below" } else { "Mouse wheel: back up" };
            ui.label(RichText::new(words).size(13.0).strong().color(theme::CYAN));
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
    // smaller in a small window, where the text and the saved decks need room too
    let pic_h = (ui.available_height() * 0.39).clamp(118.0, 268.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(drawable(&def.name)).font(theme::display(17.5)).color(Color32::WHITE));
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::cards::sets::number_or_site(&def.id)).small().color(Color32::from_rgb(142, 178, 200)));
            if let Some(s) = def.series {
                let (r, _) = ui.allocate_exact_size(theme::SERIES_PILL, egui::Sense::hover());
                theme::series_pill(ui.painter(), r, s);
                ui.label(RichText::new(s.label()).small().color(Color32::from_rgb(200, 222, 236)));
            }
        });
        if let Some(tex) = textures.get_or_load(ctx, &def.id, &def.image) {
            let full = tex.size_vec2().max(Vec2::splat(1.0));
            let scale = (ui.available_width().min(212.0) / full.x).min(pic_h / full.y);
            let sz = full * scale;
            let (rect, _) = ui.allocate_exact_size(sz, egui::Sense::hover());
            ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), Color32::WHITE);
            ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.2_f32, theme::a(theme::CYAN, 140)), egui::StrokeKind::Inside);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().item_spacing.y = 3.0;
            stat_chip(ui, &format!("G{}", def.grade), Color32::from_rgb(135, 215, 255));
            if def.is_order() {
                stat_chip(ui, "ORDER", theme::ICE);
            } else {
                stat_chip(ui, &format!("PWR {}", def.power), theme::GOLD);
                stat_chip(ui, &format!("SHD {}", def.shield), Color32::from_rgb(155, 225, 255));
                stat_chip(ui, &format!("CRIT {}", def.critical), Color32::from_rgb(255, 218, 92));
            }
        });
        if !def.nation.is_empty() || !def.clan.is_empty() {
            ui.label(RichText::new(format!("{} {}", def.nation, def.clan).trim()).small().color(Color32::from_rgb(168, 206, 224)));
        }
        if let Some(rep) = def.text_report.as_ref().filter(|r| r.full + r.partial + r.none > 0) {
            let col = match rep.status_label() {
                "FULL" => Color32::from_rgb(90, 235, 140),
                "PARTIAL" => Color32::from_rgb(255, 185, 70),
                _ => Color32::from_rgb(255, 110, 110),
            };
            ui.label(RichText::new(format!("Automation: {}", rep.status_label())).small().strong().color(col));
        }
        ui.separator();
        let left = ui.available_height();
        let room = (left - 245.0).max((left - 128.0).clamp(96.0, 236.0));
        egui::ScrollArea::vertical().id_salt("inspect_def").max_height(room).show(ui, |ui| {
            ui.label(highlight_card_text(&def.text, 14.5));
        });
    });
}

/// word and colour for the state of an effect
pub fn state_look(s: WatchState) -> (&'static str, Color32) {
    match s {
        WatchState::Ready => ("READY", Color32::from_rgb(255, 165, 55)),
        WatchState::Armed => ("WAITING", Color32::from_rgb(100, 224, 255)),
        WatchState::Active => ("ACTIVE", Color32::from_rgb(100, 240, 145)),
        WatchState::Blocked => ("NOT YET", Color32::from_rgb(185, 178, 176)),
        WatchState::Used => ("USED THIS TURN", Color32::from_rgb(138, 154, 172)),
        WatchState::Manual => ("BY HAND", Color32::from_rgb(230, 150, 255)),
    }
}

/// Word and colour for a specific watcher row, distinguishing fight-limited abilities.
pub fn state_look_for(w: &EffectWatch) -> (&'static str, Color32) {
    if w.state == WatchState::Used && w.reasons.iter().any(|r| r.contains("this fight")) {
        return ("USED THIS FIGHT", Color32::from_rgb(138, 154, 172));
    }
    state_look(w.state)
}

/// Dear Days / Dueling Nexus style syntax highlighting for Cardfight!! Vanguard card text.
pub fn highlight_card_text(text: &str, px: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    append_card_text(&mut job, text, px);
    job
}

/// The game's fonts have no Japanese signs, so the ones in card texts would be empty boxes.
pub(crate) fn drawable(text: &str) -> String {
    if text.is_ascii() { return text.to_string(); }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '・' => out.push_str("• "),
            '‐' | 'ー' => out.push('-'),
            '《' | '〈' => out.push('<'),
            '》' | '〉' => out.push('>'),
            '「' | '」' => out.push('"'),
            '。' => out.push('.'),
            '、' => out.push(','),
            '゠' => out.push('='),
            '✽' | '※' => out.push('*'),
            '\u{3000}' | '\u{a0}' => out.push(' '),
            // full-width letters, digits and signs
            '\u{ff01}'..='\u{ff5e}' => out.extend(char::from_u32(c as u32 - 0xfee0)),
            // digits in a circle, Roman numerals
            '①'..='⑨' => out.extend(char::from_u32(c as u32 - '①' as u32 + '1' as u32)),
            '⓪' => out.push('0'),
            'Ⅰ'..='Ⅹ' => out.push_str(["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"][c as usize - 'Ⅰ' as usize]),
            c => out.push(c),
        }
    }
    out
}

fn append_card_text(job: &mut LayoutJob, text: &str, px: f32) {
    let font = egui::FontId::proportional(px);
    let normal = TextFormat { font_id: font.clone(), color: Color32::from_rgb(222, 234, 244), ..Default::default() };
    let auto_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 178, 72), ..Default::default() };
    let act_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(100, 235, 155), ..Default::default() };
    let cont_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(100, 218, 255), ..Default::default() };
    let cost_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 128, 124), ..Default::default() };
    let timing_fmt = TextFormat { font_id: font.clone(), color: Color32::from_rgb(255, 226, 108), ..Default::default() };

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
        let hdr = if rest.starts_with("[AUTO]") {
            Some(&auto_fmt)
        } else if rest.starts_with("[ACT]") {
            Some(&act_fmt)
        } else if rest.starts_with("[CONT]") {
            Some(&cont_fmt)
        } else {
            None
        };
        if let Some(hfmt) = hdr {
            if let Some(colon) = rest.find(':') {
                job.append(&rest[..=colon], 0.0, hfmt.clone());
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
