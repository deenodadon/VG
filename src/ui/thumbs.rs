//! Small pictures for the deck builder's card grid. Only the cards on screen are asked for;
//! they are downloaded, decoded and shrunk in the background, and ones not seen for a while
//! are dropped from memory.

use crate::cards::index;
use crate::scraper::{self, online};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::DynamicImage;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const WORKERS: usize = 5;
const SIZE: (u32, u32) = (164, 238);
/// Pictures kept in memory, about 150 KB each.
const KEEP: usize = 500;
/// Pictures of cards that were only looked at, smaller than the originals.
const BROWSE_DIR: &str = "data/cache/browse";
const BROWSE_FILES: usize = 4000;

type Job = (String, String);

#[derive(Default)]
struct Queue {
    /// what is on screen now, first card last
    wanted: Vec<Job>,
    busy: HashSet<String>,
}

enum Pic {
    Ready(TextureHandle),
    /// tried at this time; tried again a while later
    Failed(Instant),
}

pub struct Thumbs {
    pics: HashMap<String, (Pic, u64)>,
    asked: Vec<Job>,
    frame: u64,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    done: Receiver<(String, Option<ColorImage>)>,
    /// kept until the workers start, which is when the first picture is asked for
    tx: Option<Sender<(String, Option<ColorImage>)>>,
}

pub enum Look<'a> {
    Ready(&'a TextureHandle),
    Loading,
    Missing,
}

/// Where the picture of a card that was only looked at is kept.
pub fn browse_path(id: &str) -> PathBuf {
    let name: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    Path::new(BROWSE_DIR).join(format!("{}.jpg", name))
}

impl Thumbs {
    pub fn new() -> Self {
        let (tx, done) = mpsc::channel();
        Thumbs { pics: HashMap::new(), asked: Vec::new(), frame: 0, queue: Default::default(), done, tx: Some(tx) }
    }

    /// The small picture of a card; `image` is a file or a web address.
    pub fn get(&mut self, id: &str, image: &str) -> Look<'_> {
        if image.is_empty() { return Look::Missing; }
        // a card can get another picture later
        let key = format!("{}\u{1}{}", id, image);
        let retry = matches!(self.pics.get(&key), Some((Pic::Failed(at), _)) if at.elapsed() > Duration::from_secs(20));
        if retry { self.pics.remove(&key); }
        if !self.pics.contains_key(&key) {
            self.asked.push((key, image.to_string()));
            return Look::Loading;
        }
        let entry = self.pics.get_mut(&key).unwrap();
        entry.1 = self.frame;
        match &entry.0 {
            Pic::Ready(t) => Look::Ready(t),
            Pic::Failed(_) => Look::Missing,
        }
    }

    /// Call once a frame, after drawing.
    pub fn end_frame(&mut self, ctx: &Context) {
        self.frame += 1;
        while let Ok((key, img)) = self.done.try_recv() {
            let pic = match img {
                Some(i) => Pic::Ready(ctx.load_texture(&key, i, TextureOptions::LINEAR)),
                None => Pic::Failed(Instant::now()),
            };
            self.pics.insert(key, (pic, self.frame));
        }
        if self.pics.len() > KEEP {
            let mut ages: Vec<u64> = self.pics.values().map(|p| p.1).collect();
            ages.sort_unstable();
            let limit = ages[ages.len() - KEEP].min(self.frame.saturating_sub(2));
            self.pics.retain(|_, p| p.1 >= limit);
        }
        let mut wanted = std::mem::take(&mut self.asked);
        if !wanted.is_empty() {
            if let Some(tx) = self.tx.take() { self.start(tx, ctx); }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        wanted.reverse();
        let (lock, wake) = &*self.queue;
        let mut q = lock.lock().unwrap();
        // whatever scrolled away is forgotten
        wanted.retain(|(k, _)| !q.busy.contains(k));
        let any = !wanted.is_empty();
        q.wanted = wanted;
        drop(q);
        if any { wake.notify_all(); }
    }

    fn start(&self, tx: Sender<(String, Option<ColorImage>)>, ctx: &Context) {
        std::thread::spawn(|| tidy(Path::new(BROWSE_DIR), BROWSE_FILES));
        for _ in 0..WORKERS {
            let (queue, tx, ctx) = (self.queue.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let agent = online::agent();
                loop {
                    let (key, image) = {
                        let (lock, wake) = &*queue;
                        let mut q = lock.lock().unwrap();
                        loop {
                            if let Some(job) = q.wanted.pop() {
                                q.busy.insert(job.0.clone());
                                break job;
                            }
                            q = wake.wait(q).unwrap();
                        }
                    };
                    let id = key.split('\u{1}').next().unwrap_or("");
                    // whatever goes wrong with one picture, the next ones still have to come
                    let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| small_picture(&agent, id, &image))).unwrap_or(None);
                    let gone = tx.send((key.clone(), img)).is_err();
                    ctx.request_repaint();
                    queue.0.lock().unwrap().busy.remove(&key);
                    if gone { return; }
                }
            });
        }
    }
}

fn open(p: &Path) -> Option<DynamicImage> { crate::ui::textures::read_picture(p) }

fn small_picture(agent: &ureq::Agent, id: &str, image: &str) -> Option<ColorImage> {
    let img = if !image.starts_with("http") {
        open(&crate::ui::textures::find_file(id, image)?)?
    } else {
        open(&browse_path(id)).or_else(|| download(agent, id, image).ok())?
    };
    let small = image::imageops::thumbnail(&img.to_rgba8(), SIZE.0, SIZE.1);
    Some(ColorImage::from_rgba_unmultiplied([SIZE.0 as usize, SIZE.1 as usize], &small))
}

/// The picture of any card, known by its number only: one that was looked at before, or the
/// one of the site that has the card. Ok(None) if there is none. The address is always one of
/// our own list or of the official site.
pub fn find_picture(agent: &ureq::Agent, id: &str) -> Result<Option<DynamicImage>, String> {
    if let Some(i) = open(&browse_path(id)) { return Ok(Some(i)); }
    let address = match index::picture_address(id) {
        Some(a) => a,
        // it may have been released since the list was read
        None if id.contains('/') => match scraper::fetch_card(agent, id) {
            Ok(r) => r.image,
            Err(e) if e.starts_with("no card") => return Ok(None),
            Err(e) => return Err(e),
        },
        None => return Ok(None),
    };
    if !address.starts_with("http") { return Ok(None); }
    download(agent, id, &address).map(Some)
}

fn download(agent: &ureq::Agent, id: &str, address: &str) -> Result<DynamicImage, String> {
    let img = image::load_from_memory(&scraper::picture_bytes(agent, address)?).map_err(|e| e.to_string())?;
    keep(&img, &browse_path(id));
    Ok(img)
}

fn keep(img: &DynamicImage, path: &Path) {
    let Some(dir) = path.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    // written beside it first, so a half-written picture is never read; the table and the deck
    // builder may be fetching the same one
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let part = path.with_extension(format!("{}.part", NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut bytes = Vec::new();
    let done = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85).encode_image(&img.to_rgb8());
    if done.is_ok() && (std::fs::write(&part, bytes).is_err() || std::fs::rename(&part, path).is_err()) {
        let _ = std::fs::remove_file(&part);
    }
}

/// Keep the newest pictures of cards that were looked at.
fn tidy(dir: &Path, most: usize) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = list
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "jpg" || e == "part"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    if files.len() <= most { return; }
    files.sort();
    for (_, p) in &files[..files.len() - most * 3 / 4] { let _ = std::fs::remove_file(p); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// cargo test -- --ignored live_table_pictures
    #[test]
    #[ignore]
    fn live_table_pictures() {
        let agent = online::agent();
        // from the official site, the wiki, by the name of a token, and not in our list
        for id in ["TD12/005EN", "D-TB06/026", "TOKEN-Plant"] {
            let had = browse_path(id).is_file();
            let i = find_picture(&agent, id).unwrap().unwrap_or_else(|| panic!("{}", id));
            println!("{}: {}x{}", id, i.width(), i.height());
            assert!(i.width() > 100 && browse_path(id).is_file());
            if !had { std::fs::remove_file(browse_path(id)).unwrap(); }
        }
        for id in ["XX-BT99/001EN", "SF-001x"] { assert!(matches!(find_picture(&agent, id), Ok(None)), "{}", id); }
    }

    #[test]
    fn old_pictures_make_room() {
        let dir = std::env::temp_dir().join(format!("vg_tidy_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..9 { std::fs::write(dir.join(format!("{}.jpg", i)), "x").unwrap(); }
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        tidy(&dir, 9);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 10, "not too many yet");
        tidy(&dir, 8);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 7, "six pictures and the other file");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(browse_path("D-BT05/005EN").file_name().unwrap(), "D-BT05_005EN.jpg");
    }
}
