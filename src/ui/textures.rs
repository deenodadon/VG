use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::Path;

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
        if !self.textures.contains_key(key) {
            let handle = load_texture(ctx, key, image_field);
            self.textures.insert(key.to_string(), handle);
        }
        self.textures.get(key).and_then(|o| o.as_ref())
    }

    pub fn get_back(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        self.get_or_load(ctx, "__back__", "back.png")
    }

    pub fn get_mat(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        self.get_or_load(ctx, "__mat__", "mat_player.png")
    }
}

fn load_texture(ctx: &Context, name: &str, image_field: &str) -> Option<TextureHandle> {
    if image_field.is_empty() {
        return None;
    }
    let candidates = [
        image_field.to_string(),
        format!("assets/cards/{}", image_field),
        format!("assets/cards/{}.png", name),
        format!("data/cache/images/{}", image_field),
    ];
    for c in candidates {
        let p = Path::new(&c);
        if p.exists() && p.is_file() {
            if let Ok(img) = image::open(p) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let pixels = rgba.into_raw();
                let color_image = ColorImage::from_rgba_unmultiplied(size, &pixels);
                return Some(ctx.load_texture(name, color_image, TextureOptions::LINEAR));
            }
        }
    }
    None
}
