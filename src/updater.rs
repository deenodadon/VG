//! Launch-time self-updater.
//!
//! Every launch, a background thread asks GitHub for the latest release of the
//! repository. When its version is newer than this build, the archive for this
//! platform is downloaded, the running executable is swapped for the new one
//! and the bundled assets are refreshed in place, so nothing has to be
//! reinstalled. User data (`data/`: decks, downloaded cards, settings) is never
//! touched. The window then restarts into the new version.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

pub const REPO: &str = "deenodadon/VG";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(windows)]
const ASSET_NAME: &str = "vanguard_rs-windows-x86_64.zip";
#[cfg(not(windows))]
const ASSET_NAME: &str = "vanguard_rs-linux-x86_64.tar.gz";

#[cfg(windows)]
const EXE_NAME: &str = "vanguard_rs.exe";
#[cfg(not(windows))]
const EXE_NAME: &str = "vanguard_rs";

const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    Checking,
    UpToDate,
    Downloading(String),
    /// the new version is installed; restarting will run it
    Installed(String),
    Failed(String),
    Skipped(String),
}

/// "v0.2.10" -> [0, 2, 10]
pub fn parse_version(s: &str) -> Vec<u64> {
    s.trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse_version(latest), parse_version(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

fn exe_path() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.canonicalize().ok().or(Some(p)))
}

/// Builds run from a cargo `target` folder are development builds: never replace them.
fn is_dev_build(exe: &Path) -> bool {
    cfg!(debug_assertions) || exe.components().any(|c| c.as_os_str() == "target")
}

/// Start the background check. Returns None when updating is turned off.
pub fn start(enabled: bool) -> Option<Receiver<UpdateStatus>> {
    if std::env::var_os("VANGUARD_NO_UPDATE").is_some() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    if !enabled {
        let _ = tx.send(UpdateStatus::Skipped("automatic updates are off".into()));
        return Some(rx);
    }
    let exe = exe_path()?;
    if is_dev_build(&exe) && std::env::var_os("VANGUARD_FORCE_UPDATE").is_none() {
        let _ = tx.send(UpdateStatus::Skipped("development build, updates are not installed".into()));
        return Some(rx);
    }
    thread::spawn(move || {
        let _ = tx.send(UpdateStatus::Checking);
        let _ = tx.send(run(&exe, &tx).unwrap_or_else(UpdateStatus::Failed));
    });
    Some(rx)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent(concat!("vanguard_rs-updater/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// The version and the download of this release, if it is one to install.
fn newer(release: &serde_json::Value, current: &str) -> Result<(String, String), UpdateStatus> {
    let tag = release["tag_name"].as_str().unwrap_or("").to_string();
    if tag.is_empty() || !is_newer(&tag, current) { return Err(UpdateStatus::UpToDate); }
    let asset = release["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(ASSET_NAME)));
    match asset.and_then(|x| x["browser_download_url"].as_str()) {
        Some(url) => Ok((tag, url.to_string())),
        // published a moment ago: the files follow when they are built
        None => Err(UpdateStatus::Skipped(format!("version {} is out, but its download is not ready yet. Start the game again in a few minutes to get it.", tag.trim_start_matches(['v', 'V'])))),
    }
}

/// Look for a newer version, and install it if there is one.
fn run(exe: &Path, tx: &Sender<UpdateStatus>) -> Result<UpdateStatus, String> {
    let agent = agent();
    let url = format!("https://api.github.com/repos/{}/releases/latest", REPO);
    let body = agent
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub could not be reached ({})", crate::scraper::reason(&e)))?
        .into_string()
        .map_err(|e| e.to_string())?;
    let release: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let (tag, asset_url) = match newer(&release, CURRENT_VERSION) {
        Ok(found) => found,
        Err(status) => return Ok(status),
    };

    let _ = tx.send(UpdateStatus::Downloading(tag.clone()));
    let mut bytes = Vec::new();
    agent
        .get(&asset_url)
        .call()
        .map_err(|e| format!("the download failed ({})", crate::scraper::reason(&e)))?
        .into_reader()
        .take(MAX_DOWNLOAD)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("the download broke off ({})", e))?;

    let dir = exe.parent().ok_or("No program folder")?.to_path_buf();
    let staging = dir.join(".update_tmp");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let result = install(&bytes, &staging, exe, &dir, &tag);
    let _ = std::fs::remove_dir_all(&staging);
    result.map(|_| UpdateStatus::Installed(tag))
}

/// Run the downloaded program with --version: it must start on this system and
/// report the release's version, or nothing is replaced.
fn check_runs(new_exe: &Path, tag: &str) -> Result<(), String> {
    let out = std::process::Command::new(new_exe)
        .arg("--version")
        .output()
        .map_err(|e| format!("The new version could not be started: {}", e))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let want = parse_version(tag);
    let got = text.split_whitespace().last().map(parse_version).unwrap_or_default();
    if !out.status.success() || got != want {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.lines().next().unwrap_or("").trim();
        return Err(format!(
            "{} does not run on this system{}; keeping the current version.",
            tag,
            if err.is_empty() { String::new() } else { format!(" ({})", err) }
        ));
    }
    Ok(())
}

fn install(bytes: &[u8], staging: &Path, exe: &Path, dir: &Path, tag: &str) -> Result<(), String> {
    extract(bytes, staging)?;
    // the archive holds one folder (vanguard_rs-<platform>/) with the program in it
    let root = find_root(staging).ok_or("The download did not contain the program.")?;
    let new_exe = root.join(EXE_NAME);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&new_exe, std::fs::Permissions::from_mode(0o755));
    }
    check_runs(&new_exe, tag)?;
    // refresh bundled files first, so a failure leaves the old program working
    for entry in std::fs::read_dir(&root).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name();
        if name == EXE_NAME || name == "data" {
            continue;
        }
        copy_tree(&entry.path(), &dir.join(&name)).map_err(|e| format!("Could not copy {:?}: {}", name, e))?;
    }
    self_replace::self_replace(&new_exe).map_err(|e| format!("Could not replace the program: {}", e))?;
    let _ = exe;
    Ok(())
}

fn find_root(staging: &Path) -> Option<PathBuf> {
    if staging.join(EXE_NAME).is_file() {
        return Some(staging.to_path_buf());
    }
    std::fs::read_dir(staging)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join(EXE_NAME).is_file())
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for e in std::fs::read_dir(src)?.flatten() {
            copy_tree(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, dst).map(|_| ())
    }
}

/// Unpack only plain relative paths inside `dest`.
fn safe_join(dest: &Path, name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let mut out = dest.to_path_buf();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p if p.contains(':') => return None,
            p => out.push(p),
        }
    }
    Some(out)
}

fn extract(bytes: &[u8], dest: &Path) -> Result<(), String> {
    if bytes.starts_with(b"PK") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = f.name().to_string();
            let Some(path) = safe_join(dest, &name) else { continue };
            if name.ends_with('/') || name.ends_with('\\') {
                std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
                continue;
            }
            if let Some(p) = path.parent() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
            std::io::copy(&mut f, &mut out).map_err(|e| e.to_string())?;
        }
    } else {
        let gz = flate2::read::GzDecoder::new(bytes);
        let mut ar = tar::Archive::new(gz);
        for entry in ar.entries().map_err(|e| e.to_string())? {
            let mut entry = entry.map_err(|e| e.to_string())?;
            let name = entry.path().map_err(|e| e.to_string())?.to_string_lossy().to_string();
            let Some(path) = safe_join(dest, &name) else { continue };
            let kind = entry.header().entry_type();
            if kind.is_dir() {
                std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            } else if kind.is_file() {
                if let Some(p) = path.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

/// Start the freshly installed program and close this one.
pub fn restart(exe: &Path) -> ! {
    let _ = std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn();
    std::process::exit(0);
}

/// The executable path, taken before any update replaces it.
pub fn launch_path() -> Option<PathBuf> {
    exe_path()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("0.2.1", "0.2"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
        assert!(!is_newer("garbage", "0.2.0"));
    }

    /// A release is there a few minutes before its files are.
    #[test]
    fn finds_the_download_of_a_release() {
        let release = |tag: &str, files: &[&str]| serde_json::json!({"tag_name": tag, "assets": files.iter().map(|f| serde_json::json!({"name": f, "browser_download_url": format!("https://x/{}", f)})).collect::<Vec<_>>()});
        assert_eq!(newer(&release("v0.3.0", &["notes.txt", ASSET_NAME]), "0.2.0").ok(), Some(("v0.3.0".into(), format!("https://x/{}", ASSET_NAME))));
        for (tag, files) in [("v0.2.0", vec![ASSET_NAME]), ("", vec![])] {
            assert!(matches!(newer(&release(tag, &files), "0.2.0"), Err(UpdateStatus::UpToDate)));
        }
        match newer(&release("v0.3.0", &[]), "0.2.0") {
            Err(UpdateStatus::Skipped(why)) => assert!(why.starts_with("version 0.3.0 is out"), "{}", why),
            _ => panic!("there is nothing to download"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn new_build_must_start_and_match() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("vg_chk_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mk = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, body).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let good = mk("good", "#!/bin/sh\necho vanguard_rs 0.3.0\n");
        let wrong = mk("wrong", "#!/bin/sh\necho vanguard_rs 0.2.0\n");
        let broken = mk("broken", "#!/bin/sh\necho 'version GLIBC_2.43 not found' >&2\nexit 1\n");
        assert!(check_runs(&good, "v0.3.0").is_ok());
        assert!(check_runs(&wrong, "v0.3.0").is_err());
        let e = check_runs(&broken, "v0.3.0").unwrap_err();
        assert!(e.contains("GLIBC_2.43") && e.contains("keeping the current version"), "{}", e);
        assert!(check_runs(&dir.join("missing"), "v0.3.0").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsafe_paths_rejected() {
        let d = Path::new("/x");
        assert!(safe_join(d, "../evil").is_none());
        assert!(safe_join(d, "a\\..\\..\\evil").is_none());
        assert_eq!(safe_join(d, "pkg\\assets\\a.png").unwrap(), Path::new("/x/pkg/assets/a.png"));
    }

    #[test]
    fn tar_and_zip_extract() {
        let base = std::env::temp_dir().join(format!("vg_upd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // tar.gz
        let mut tarbuf = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut tarbuf, flate2::Compression::fast());
            let mut b = tar::Builder::new(gz);
            let data = b"bin";
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            b.append_data(&mut h, format!("pkg/{}", EXE_NAME), &data[..]).unwrap();
            b.into_inner().unwrap().finish().unwrap();
        }
        let t = base.join("t");
        extract(&tarbuf, &t).unwrap();
        assert_eq!(find_root(&t).unwrap(), t.join("pkg"));
        // zip with Windows separators
        let mut zbuf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut zbuf);
            let o: zip::write::SimpleFileOptions = Default::default();
            z.start_file(format!("pkg\\{}", EXE_NAME), o).unwrap();
            std::io::Write::write_all(&mut z, b"bin").unwrap();
            z.start_file("pkg\\assets\\cards\\a.png", o).unwrap();
            z.finish().unwrap();
        }
        let zd = base.join("z");
        extract(zbuf.get_ref(), &zd).unwrap();
        assert!(zd.join("pkg").join("assets").join("cards").join("a.png").is_file());
        assert_eq!(find_root(&zd).unwrap(), zd.join("pkg"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
