use crate::scraper::{online, safe_filename};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::DynamicImage;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct TextureCache {
    textures: HashMap<String, Option<TextureHandle>>,
    online: Online,
}

impl TextureCache {
    pub fn new() -> Self {
        TextureCache { textures: HashMap::new(), online: Online::new(crate::ui::thumbs::find_picture) }
    }

    /// Without the pictures that have to be downloaded.
    #[cfg(test)]
    pub fn offline() -> Self {
        TextureCache { textures: HashMap::new(), online: Online::new(|_, _| Ok(None)) }
    }

    pub fn get_or_load(&mut self, ctx: &Context, key: &str, image_field: &str) -> Option<&TextureHandle> {
        self.local(ctx, key, image_field).as_ref()
    }

    /// The picture of a card on the table. One that is not on this computer, as with the cards
    /// of an opponent online, is fetched in the background: until it is there, this is None.
    pub fn card(&mut self, ctx: &Context, id: &str, image_field: &str) -> Option<&TextureHandle> {
        if self.local(ctx, id, image_field).is_none() { return self.online.get(ctx, id); }
        self.get_or_load(ctx, id, image_field)
    }

    pub fn get_back(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        self.get_or_load(ctx, "__back__", "back.png")
    }

    pub fn get_mat(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        self.get_or_load(ctx, "__mat__", "mat_player.png")
    }

    fn local(&mut self, ctx: &Context, key: &str, image_field: &str) -> &Option<TextureHandle> {
        // keyed by card and picture, so a card whose picture arrives later
        // (downloaded, or re-scraped) is loaded again
        let k = format!("{}\u{1}{}", key, image_field);
        self.textures.entry(k).or_insert_with(|| load_texture(ctx, key, image_field))
    }
}

/// The file of a card's picture. `image_field` can come from the computer of an opponent, with
/// the folders and the separators of that one, so the file is also looked for by the number of
/// the card, and paths out of the folder of the game are left alone.
pub fn find_file(name: &str, image_field: &str) -> Option<PathBuf> {
    let inside = !image_field.is_empty() && Path::new(image_field).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    let given = [image_field.to_string(), format!("assets/cards/{}", image_field), format!("assets/cards/{}.png", name), format!("data/cache/images/{}", image_field)];
    let saved = ["png", "jpg", "webp"].map(|ext| format!("data/cache/images/{}.{}", safe_filename(name), ext));
    given.into_iter().filter(|_| inside).chain(saved).map(PathBuf::from).find(|p| p.is_file())
}

fn load_texture(ctx: &Context, name: &str, image_field: &str) -> Option<TextureHandle> {
    let img = shrunk(read_picture(&find_file(name, image_field)?)?, LARGEST_FILE);
    Some(ctx.load_texture(name, color_image(&img), TextureOptions::LINEAR))
}

/// A picture file. It is read in a thread of its own: one that a decoder trips over must not
/// take the game along.
pub fn read_picture(path: &Path) -> Option<DynamicImage> {
    // by content, not extension: some sites send WebP named .jpg
    std::thread::scope(|s| s.spawn(|| image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()).join()).ok().flatten()
}

fn shrunk(img: DynamicImage, most: u32) -> DynamicImage {
    if img.width().max(img.height()) > most { img.thumbnail(most, most) } else { img }
}

fn color_image(img: &DynamicImage) -> ColorImage {
    let rgba = img.to_rgba8();
    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba)
}

const WORKERS: usize = 4;
/// A picture that could not be read is asked for again after this time.
const RETRY: Duration = Duration::from_secs(60);
/// Some pictures of the wiki are far larger than a card ever is on the table.
const LARGEST: u32 = 1100;
/// The same for pictures on this computer, also for playmats: a graphics card takes no
/// picture larger than it can hold, and the game would stop there.
const LARGEST_FILE: u32 = 2048;

/// Reads the picture of a card. Ok(None) if there is none, an error if it cannot be read now.
type Find = fn(&ureq::Agent, &str) -> Result<Option<DynamicImage>, String>;
type Found = (String, Result<Option<ColorImage>, String>);

enum Pic {
    Ready(TextureHandle),
    Asked,
    Missing,
    /// asked for again then
    Later(Instant),
}

/// The pictures of the cards that are not on this computer, by the number of the card.
struct Online {
    find: Find,
    pics: HashMap<String, Pic>,
    /// the way to the workers and back, once there is something to fetch
    link: Option<(Sender<String>, Receiver<Found>)>,
}

impl Online {
    fn new(find: Find) -> Self {
        Online { find, pics: HashMap::new(), link: None }
    }

    fn get(&mut self, ctx: &Context, id: &str) -> Option<&TextureHandle> {
        while let Some(Ok((id, found))) = self.link.as_ref().map(|l| l.1.try_recv()) {
            let pic = match found {
                Ok(Some(img)) => Pic::Ready(ctx.load_texture(&id, img, TextureOptions::LINEAR)),
                Ok(None) => Pic::Missing,
                Err(_) => Pic::Later(Instant::now() + RETRY),
            };
            self.pics.insert(id, pic);
        }
        let ask = match self.pics.get(id) {
            None => true,
            Some(Pic::Later(at)) => *at <= Instant::now(),
            _ => false,
        };
        if ask {
            let find = self.find;
            let _ = self.link.get_or_insert_with(|| start(find, ctx)).0.send(id.to_string());
            self.pics.insert(id.to_string(), Pic::Asked);
        }
        match self.pics.get(id) {
            Some(Pic::Ready(t)) => Some(t),
            _ => None,
        }
    }
}

fn start(find: Find, ctx: &Context) -> (Sender<String>, Receiver<Found>) {
    let (jobs, todo) = mpsc::channel::<String>();
    let (tx, done) = mpsc::channel();
    let todo = Arc::new(Mutex::new(todo));
    for _ in 0..WORKERS {
        let (todo, tx, ctx) = (todo.clone(), tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let agent = online::agent();
            loop {
                let next = todo.lock().unwrap().recv();
                let Ok(id) = next else { return };
                // a picture the decoder trips over is one that cannot be read, no more
                let read = || find(&agent, &id).map(|img| img.map(|i| color_image(&shrunk(i, LARGEST))));
                let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or_else(|_| Ok(None));
                if tx.send((id, found)).is_err() { return; }
                ctx.request_repaint();
            }
        });
    }
    (jobs, done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn pictures_are_found_by_number() {
        assert!(find_file("FE-001", "FE-001.png").is_some(), "a card of the game");
        let file = Path::new("data/cache/images/TEST_PIC-7EN.jpg");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "x").unwrap();
        // the opponent has it at the same place, as Linux or as Windows writes that, with
        // another ending, or not at all
        for image in ["data/cache/images/TEST_PIC-7EN.jpg", "data/cache/images\\TEST_PIC-7EN.jpg", "data/cache/images\\TEST_PIC-7EN.png", ""] {
            assert_eq!(find_file("TEST/PIC-7EN", image).as_deref(), Some(file), "{:?}", image);
        }
        // only the folder of the game is looked at
        let there = std::fs::canonicalize(file).unwrap();
        for image in [there.to_str().unwrap(), "data/../data/cache/images/TEST_PIC-7EN.jpg"] {
            assert_eq!(find_file("TEST/PIC-8EN", image), None, "{:?}", image);
        }
        std::fs::remove_file(file).unwrap();
        assert_eq!(find_file("TEST/PIC-7EN", ""), None);
    }

    #[test]
    fn missing_pictures_are_fetched() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        fn find(_: &ureq::Agent, id: &str) -> Result<Option<DynamicImage>, String> {
            ASKED.fetch_add(1, Ordering::SeqCst);
            match id {
                "huge" => Ok(Some(DynamicImage::new_rgb8(3000, 4000))),
                "none" => Ok(None),
                _ => Err("no internet".into()),
            }
        }
        let ctx = Context::default();
        let mut o = Online::new(find);
        // drawn again and again, as the table does
        let mut draw = |o: &mut Online, times: usize| {
            for _ in 0..times {
                for id in ["huge", "none", "later"] { o.get(&ctx, id); }
                std::thread::sleep(Duration::from_millis(5));
            }
            (o.get(&ctx, "huge").map(|t| t.size()), ASKED.load(Ordering::SeqCst))
        };
        let end = Instant::now() + Duration::from_secs(10);
        while o.pics.len() < 3 || o.pics.values().any(|p| matches!(p, Pic::Asked)) {
            assert!(Instant::now() < end);
            draw(&mut o, 1);
        }
        assert_eq!(draw(&mut o, 20), (Some([825, 1100]), 3), "each is asked for once, and a huge one is made smaller");
        assert!(o.get(&Context::default(), "none").is_none() && o.get(&Context::default(), "later").is_none());
        // what could not be read is tried again after a while
        o.pics.insert("later".into(), Pic::Later(Instant::now()));
        assert_eq!(draw(&mut o, 20), (Some([825, 1100]), 4));
    }

    #[test]
    fn broken_and_huge_files_do_no_harm() {
        let dir = std::env::temp_dir().join(format!("vg_pictures_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.png");
        let mut png = Vec::new();
        DynamicImage::new_rgb8(5000, 300).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        for broken in [&b""[..], b"x", b"<html>not found</html>", &png[..20], &png[..png.len() / 2], b"RIFF\x10\0\0\0WEBPVP8 ", b"\xff\xd8\xff\xe0\0\x10JFIF"] {
            std::fs::write(&file, broken).unwrap();
            assert!(read_picture(&file).is_none(), "{:?}", &broken[..broken.len().min(20)]);
        }
        std::fs::write(&file, &png).unwrap();
        let img = shrunk(read_picture(&file).unwrap(), LARGEST_FILE);
        assert_eq!((img.width(), img.height()), (2048, 123));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture the decoder trips over must not take the thread along that reads the others.
    #[test]
    fn one_bad_picture_does_not_stop_the_others() {
        fn find(_: &ureq::Agent, id: &str) -> Result<Option<DynamicImage>, String> {
            if id.starts_with("bad") { panic!("a test: the decoder trips over {id}"); }
            Ok(Some(DynamicImage::new_rgb8(10, 14)))
        }
        let ctx = Context::default();
        let mut o = Online::new(find);
        let end = Instant::now() + Duration::from_secs(10);
        for i in 0..2 * WORKERS { o.get(&ctx, &format!("bad{i}")); }
        while o.get(&ctx, "good").is_none() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!((0..2 * WORKERS).all(|i| o.get(&ctx, &format!("bad{i}")).is_none()));
    }
}
