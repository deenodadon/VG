//! Files of the player (decks, cards, settings) are written whole or not at all, so nothing is
//! lost if the game or the computer stops in the middle of it.

use std::fs;
use std::path::{Path, PathBuf};

/// Write to a file beside it first, then take its place.
pub fn write_whole(path: &Path, content: impl AsRef<[u8]>) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = with_ending(path, "part");
    let done = fs::write(&part, content).and_then(|_| fs::rename(&part, path));
    if done.is_err() { let _ = fs::remove_file(&part); }
    done.map_err(|e| e.to_string())
}

/// Put a file that cannot be read aside instead of writing over it.
pub fn set_aside(path: &Path) {
    let spare = (1..1000).map(|n| with_ending(path, &if n == 1 { "broken".to_string() } else { format!("broken{}", n) })).find(|p| !p.exists());
    if let Some(p) = spare { let _ = fs::rename(path, p); }
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ending);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_written_whole() {
        let dir = std::env::temp_dir().join(format!("vg_files_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("a").join("deck.json");
        write_whole(&file, "one").unwrap();
        write_whole(&file, "two").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "two");
        assert_eq!(fs::read_dir(dir.join("a")).unwrap().count(), 1, "nothing is left behind");
        // two broken ones are both kept
        set_aside(&file);
        write_whole(&file, "three").unwrap();
        set_aside(&file);
        let at = |n: &str| fs::read_to_string(dir.join("a").join(n)).unwrap();
        assert_eq!((at("deck.json.broken"), at("deck.json.broken2")), ("two".into(), "three".into()));
        assert!(!file.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
