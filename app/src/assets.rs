//! Card pictures: the demo cards are built into the program; scraped cards
//! are read from the image cache; anything else is downloaded once in the
//! background. Missing pictures are drawn as a framed text card.
use crate::model::CardDef;
use crate::storage;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use include_dir::{Dir, include_dir};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

static CARD_IMAGES: Dir = include_dir!("$CARGO_MANIFEST_DIR/../assets/cards");

pub struct Assets {
    tex: HashMap<String, Option<TextureHandle>>,
    loading: HashSet<String>,
    tx: Sender<(String, Option<ColorImage>)>,
    rx: Receiver<(String, Option<ColorImage>)>,
}

fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    // cards are drawn at most ~420 px tall; keep memory small
    let img = if img.height() > 700 { img.resize(700 * img.width() / img.height(), 700, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba))
}

pub fn embedded(name: &str) -> Option<&'static [u8]> {
    let want = format!("{}.png", name.to_lowercase());
    CARD_IMAGES.files().find(|f| f.path().to_string_lossy().to_lowercase() == want).map(|f| f.contents())
}

impl Assets {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self { tex: HashMap::new(), loading: HashSet::new(), tx, rx }
    }

    fn key_for(def: &CardDef) -> String {
        def.image.clone().unwrap_or_else(|| def.id.clone())
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.rx.try_recv() {
            self.loading.remove(&key);
            let t = img.map(|i| ctx.load_texture(&key, i, TextureOptions::LINEAR));
            self.tex.insert(key, t);
        }
    }

    pub fn named(&mut self, ctx: &egui::Context, name: &str) -> Option<TextureHandle> {
        if let Some(t) = self.tex.get(name) {
            return t.clone();
        }
        let t = embedded(name).and_then(decode).map(|i| ctx.load_texture(name, i, TextureOptions::LINEAR));
        self.tex.insert(name.to_string(), t.clone());
        t
    }

    pub fn back(&mut self, ctx: &egui::Context) -> Option<TextureHandle> {
        self.named(ctx, "back")
    }

    /// picture of a card, or None while it loads / if there is none
    pub fn card(&mut self, ctx: &egui::Context, def: &CardDef) -> Option<TextureHandle> {
        let key = Self::key_for(def);
        if let Some(t) = self.tex.get(&key) {
            return t.clone();
        }
        if self.loading.contains(&key) {
            return None;
        }
        // built-in pictures (demo cards: image field or id)
        if let Some(b) = embedded(&key).or_else(|| embedded(&def.id)) {
            let t = decode(b).map(|i| ctx.load_texture(&key, i, TextureOptions::LINEAR));
            self.tex.insert(key, t.clone());
            return t;
        }
        // cached file, then the web, off the UI thread
        let cached = storage::image_dir().join(format!("{}.png", storage::safe_name(&def.id)));
        let cached_jpg = storage::image_dir().join(format!("{}.jpg", storage::safe_name(&def.id)));
        let src = key.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        self.loading.insert(key.clone());
        std::thread::spawn(move || {
            let bytes = if let Some(p) = src.strip_prefix("file:") {
                std::fs::read(p).ok()
            } else if cached.exists() {
                std::fs::read(&cached).ok()
            } else if cached_jpg.exists() {
                std::fs::read(&cached_jpg).ok()
            } else if src.starts_with("http") {
                let b = crate::scrape::get_bytes(&src).ok();
                if let Some(b) = &b {
                    let _ = std::fs::write(&cached, b);
                }
                b
            } else {
                None
            };
            let _ = tx.send((src, bytes.as_deref().and_then(decode)));
            ctx2.request_repaint();
        });
        None
    }
}
