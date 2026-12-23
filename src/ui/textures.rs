use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::PathBuf;

pub struct TextureCache {
    textures: HashMap<String, Option<TextureHandle>>,
}

impl TextureCache {
    pub fn new() -> Self {
        TextureCache {
            textures: HashMap::new(),
        }
    }

    pub fn get_or_load(&mut self, ctx: &Context, key: &str, image_field: &str) -> Option<&TextureHandle> {
        // keyed by card and picture, so a card whose picture arrives later
        // (downloaded, or re-scraped) is loaded again
        let k = format!("{}\u{1}{}", key, image_field);
        if !self.textures.contains_key(&k) {
            let handle = load_texture(ctx, key, image_field);
            self.textures.insert(k.clone(), handle);
        }
        self.textures.get(&k).and_then(|o| o.as_ref())
    }

    pub fn get_back(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        self.get_or_load(ctx, "__back__", "back.png")
    }

    pub fn get_mat(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        self.get_or_load(ctx, "__mat__", "mat_player.png")
    }
}

/// The file of a card's picture.
pub fn find_file(name: &str, image_field: &str) -> Option<PathBuf> {
    if image_field.is_empty() {
        return None;
    }
    let candidates = [
        image_field.to_string(),
        format!("assets/cards/{}", image_field),
        format!("assets/cards/{}.png", name),
        format!("data/cache/images/{}", image_field),
    ];
    candidates.into_iter().map(PathBuf::from).find(|p| p.is_file())
}

fn load_texture(ctx: &Context, name: &str, image_field: &str) -> Option<TextureHandle> {
    // by content, not extension: some sites send WebP named .jpg
    let img = image::ImageReader::open(find_file(name, image_field)?).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, &rgba.into_raw());
    Some(ctx.load_texture(name, color_image, TextureOptions::LINEAR))
}
