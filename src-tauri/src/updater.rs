//! Updates for Atomic Notepad, from https://updates.thejeffreyfamily.com.
//!
//! When Atomic Notepad opens (and every few hours while it stays open) it asks
//! one question: "is there something newer than this version?" Nothing about
//! you or your notes is sent. If there is, a window asks whether to install it.
//! Only after "Install update" does it back up your notes, download the update,
//! check it against the SHA-256 the server lists, install it quietly and open
//! Atomic Notepad again. Notes live in your user folder, which the installer
//! never touches. Settings > About turns automatic checks off.
//!
//! Server answer: {"update": false} or {"update": true, "version", "notes",
//! "sha256", "size", "filename", "url": "/download/atomic-notepad/<ver>/<file>"}

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Always the public address: a copy on someone else's network must never
/// go looking for a device on their network.
pub const SERVER: &str = "https://updates.thejeffreyfamily.com";
pub const APP_ID: &str = "atomic-notepad";
const MAX_SIZE: u64 = 300 * 1024 * 1024;
const RECHECK: Duration = Duration::from_secs(6 * 3600);

#[derive(Serialize, Clone, Default)]
pub struct Status {
    /// off | idle | checking | up_to_date | available | downloading | installing | error
    pub state: String,
    pub progress: f64,
    pub current: String,
    pub latest: Option<String>,
    pub notes: String,
    pub message: String,
    pub auto: bool,
    pub checked_at: i64,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Prefs {
    off: bool,
}

pub struct UpdCtl {
    status: Mutex<Status>,
    dir: PathBuf,
    busy: Mutex<bool>,
    offer: Mutex<Option<Offer>>,
}

/// What a valid answer from the server looks like after checking every field.
#[derive(Debug, PartialEq, Clone)]
pub struct Offer {
    pub version: String,
    pub notes: String,
    pub sha256: String,
    pub size: u64,
    pub filename: String,
    pub url: String,
}

fn current() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub fn vtuple(v: &str) -> Option<(u64, u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let mut out = [0u64; 4];
    let mut any = false;
    for (i, part) in v.split('.').take(4).enumerate() {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            if i == 0 {
                return None;
            }
            break;
        }
        out[i] = digits.parse().ok()?;
        any = true;
    }
    any.then_some((out[0], out[1], out[2], out[3]))
}

pub fn is_newer(a: &str, b: &str) -> bool {
    match (vtuple(a), vtuple(b)) {
        (Some(x), Some(y)) => x > y,
        _ => false,
    }
}

/// Check the server's answer field by field. Anything off means "no update".
pub fn read_answer(v: &Value, current: &str) -> Result<Option<Offer>, String> {
    if !v.is_object() {
        return Err("The update server sent something unexpected.".into());
    }
    if !v["update"].as_bool().unwrap_or(false) {
        return Ok(None);
    }
    let version = v["version"].as_str().unwrap_or("").trim().trim_start_matches(['v', 'V']).to_string();
    if vtuple(&version).is_none() {
        return Err("The update server listed a version it couldn't read.".into());
    }
    if !is_newer(&version, current) {
        return Ok(None);
    }
    let url = v["url"].as_str().unwrap_or("");
    let prefix = format!("/download/{APP_ID}/");
    if !url.starts_with(&prefix) || url.contains("..") || url.contains(['?', '#', '\\']) || url.contains("://") {
        return Err("The update's download link isn't on the Atomic Notepad update server.".into());
    }
    let filename = v["filename"].as_str().unwrap_or("").to_string();
    let good_name = filename.starts_with("AtomicNotepad-")
        && filename.to_ascii_lowercase().ends_with("-windows.zip")
        && filename.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
    let last = url.rsplit('/').next().unwrap_or("");
    if !good_name || last != filename {
        return Err("The update file isn't named AtomicNotepad-<version>-Windows.zip.".into());
    }
    let sha256 = v["sha256"].as_str().unwrap_or("").to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("The update server didn't list a checksum for the update.".into());
    }
    let size = v["size"].as_u64().unwrap_or(0);
    if size == 0 || size > MAX_SIZE {
        return Err("The update's size looks wrong.".into());
    }
    Ok(Some(Offer {
        version,
        notes: v["notes"].as_str().unwrap_or("").chars().take(2000).collect(),
        sha256,
        size,
        filename,
        url: url.to_string(),
    }))
}

impl UpdCtl {
    pub fn new(config_dir: &Path) -> UpdCtl {
        let dir = config_dir.join("updates");
        let _ = fs::create_dir_all(&dir);
        let ctl = UpdCtl { status: Mutex::new(Status::default()), dir, busy: Mutex::new(false), offer: Mutex::new(None) };
        let auto = !ctl.prefs().off;
        *ctl.status.lock().unwrap() = Status { state: if auto { "idle".into() } else { "off".into() }, current: current(), auto, ..Default::default() };
        ctl.clear_stale();
        ctl
    }

    fn prefs(&self) -> Prefs {
        fs::read_to_string(self.dir.join("settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Leftover installers from updates that already happened.
    fn clear_stale(&self) {
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                if e.file_name() != "settings.json" {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }

    fn set(&self, app: &AppHandle, f: impl FnOnce(&mut Status)) {
        let snap = {
            let mut s = self.status.lock().unwrap();
            f(&mut s);
            s.clone()
        };
        let _ = app.emit("update-status", snap);
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(60))
        .user_agent(&format!("AtomicNotepad/{}", current()))
        .build()
}

/// Lets tests point at a stand-in server. Not settable by users.
fn server() -> String {
    #[cfg(feature = "testhooks")]
    if let Ok(s) = std::env::var("ATOMIC_UPDATE_SERVER") {
        return s;
    }
    SERVER.to_string()
}

fn net_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(404, _) => "The update server doesn't list Atomic Notepad yet.".into(),
        ureq::Error::Status(c, _) => format!("The update server answered {c}."),
        ureq::Error::Transport(_) => "Couldn't reach the update server. Check your internet connection.".into(),
    }
}

fn check(app: &AppHandle, ctl: &UpdCtl) -> Result<(), String> {
    ctl.set(app, |s| {
        s.state = "checking".into();
        s.message.clear();
    });
    let url = format!("{}/check/{APP_ID}?v={}", server(), current());
    let body = agent().get(&url).timeout(Duration::from_secs(10)).call().map_err(net_error)?;
    let mut text = String::new();
    body.into_reader().take(200_000).read_to_string(&mut text).map_err(|_| "Couldn't read the update server's answer.".to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|_| "The update server sent something unexpected.".to_string())?;
    let Some(offer) = read_answer(&v, &current())? else {
        *ctl.offer.lock().unwrap() = None;
        ctl.set(app, |s| {
            s.state = "up_to_date".into();
            s.latest = Some(current());
            s.checked_at = now_ms();
        });
        return Ok(());
    };
    ctl.set(app, |s| {
        s.state = "available".into();
        s.latest = Some(offer.version.clone());
        s.notes = offer.notes.clone();
        s.checked_at = now_ms();
    });
    *ctl.offer.lock().unwrap() = Some(offer);
    Ok(())
}

/// Download the zip, check its SHA-256, and pull the installer out of it.
pub fn download(ctl: &UpdCtl, offer: &Offer, base: &str, progress: &dyn Fn(f64)) -> Result<PathBuf, String> {
    let zip_path = ctl.dir.join(format!("{}.part", offer.filename));
    let resp = agent().get(&format!("{base}{}", offer.url)).call().map_err(net_error)?;
    let mut out = fs::File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut reader = resp.into_reader().take(MAX_SIZE + 1);
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    let mut last = std::time::Instant::now();
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => {
                drop(out);
                let _ = fs::remove_file(&zip_path);
                return Err("The update download was interrupted. It'll try again later.".into());
            }
        };
        if out.write_all(&buf[..n]).is_err() {
            drop(out);
            let _ = fs::remove_file(&zip_path);
            return Err("Couldn't save the update. Is the disk full?".into());
        }
        h.update(&buf[..n]);
        done += n as u64;
        if last.elapsed() > Duration::from_millis(200) {
            last = std::time::Instant::now();
            progress(done as f64 / offer.size as f64);
        }
    }
    drop(out);
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != offer.sha256 || done != offer.size {
        let _ = fs::remove_file(&zip_path);
        return Err("The update got damaged on the way. It'll try again later.".into());
    }
    let exe = extract_installer(&zip_path, &ctl.dir, &offer.version);
    let _ = fs::remove_file(&zip_path);
    exe
}

/// Take the one installer .exe out of the zip. Paths inside the zip are
/// ignored; it's always written to a fixed name in the updates folder.
pub fn extract_installer(zip_path: &Path, dir: &Path, version: &str) -> Result<PathBuf, String> {
    let f = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "The update isn't a proper zip file.".to_string())?;
    let mut found: Option<usize> = None;
    for i in 0..z.len() {
        let e = z.by_index(i).map_err(|_| "The update zip is damaged.".to_string())?;
        if e.is_file() && e.name().to_ascii_lowercase().ends_with(".exe") {
            if found.is_some() {
                return Err("The update zip has more than one program in it.".into());
            }
            found = Some(i);
        }
    }
    let i = found.ok_or("The update zip doesn't have the installer in it.")?;
    let mut e = z.by_index(i).map_err(|_| "The update zip is damaged.".to_string())?;
    let v: String = version.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
    let dest = dir.join(format!("AtomicNotepad-{v}-setup.exe"));
    let mut out = fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut head = [0u8; 2];
    let mut first = true;
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let n = e.read(&mut buf).map_err(|_| "The update zip is damaged.".to_string())?;
        if n == 0 {
            break;
        }
        if first {
            let k = n.min(2);
            head[..k].copy_from_slice(&buf[..k]);
            first = false;
        }
        total += n as u64;
        if total > MAX_SIZE {
            drop(out);
            let _ = fs::remove_file(&dest);
            return Err("The installer in the update is too big.".into());
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    drop(out);
    if &head != b"MZ" {
        let _ = fs::remove_file(&dest);
        return Err("The update doesn't contain a Windows installer.".into());
    }
    Ok(dest)
}

/// Check when Atomic Notepad opens, then every few hours while it's open.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        loop {
            let ctl = app.state::<UpdCtl>();
            let st = ctl.status().state;
            if !ctl.prefs().off && !matches!(st.as_str(), "available" | "downloading" | "installing") {
                run_check(&app);
            }
            std::thread::sleep(RECHECK);
        }
    });
}

fn run_check(app: &AppHandle) {
    let ctl = app.state::<UpdCtl>();
    {
        let mut b = ctl.busy.lock().unwrap();
        if *b {
            return;
        }
        *b = true;
    }
    if let Err(e) = check(app, &ctl) {
        ctl.set(app, |s| {
            s.state = "error".into();
            s.message = e;
            s.checked_at = now_ms();
        });
    }
    *ctl.busy.lock().unwrap() = false;
}

// ---------------------------------------------------------------- commands

#[tauri::command]
pub fn update_status(ctl: tauri::State<UpdCtl>) -> Status {
    ctl.status()
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Status {
    let a = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || run_check(&a)).await;
    app.state::<UpdCtl>().status()
}

#[tauri::command]
pub fn update_set_auto(app: AppHandle, ctl: tauri::State<UpdCtl>, on: bool) -> Result<Status, String> {
    fs::write(ctl.dir.join("settings.json"), serde_json::to_string(&Prefs { off: !on }).unwrap_or_default()).map_err(|e| e.to_string())?;
    ctl.set(&app, |s| {
        s.auto = on;
        if !on && s.state != "available" {
            s.state = "off".into();
        } else if on && s.state == "off" {
            s.state = "idle".into();
        }
    });
    if on {
        let a = app.clone();
        std::thread::spawn(move || run_check(&a));
    }
    Ok(ctl.status())
}

/// "Install update": back up the notes, download and check the update,
/// install it quietly and open the new version.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let a = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || install(&a)).await.map_err(|e| e.to_string())?;
    if let Err(e) = &r {
        let ctl = app.state::<UpdCtl>();
        let msg = e.clone();
        ctl.set(&app, |s| {
            s.state = if ctl.offer.lock().unwrap().is_some() { "available".into() } else { "error".into() };
            s.message = msg;
            s.progress = 0.0;
        });
    }
    r
}

fn install(app: &AppHandle) -> Result<(), String> {
    let ctl = app.state::<UpdCtl>();
    let offer = ctl.offer.lock().unwrap().clone().ok_or("There's no update to install. Check again.")?;
    {
        let mut b = ctl.busy.lock().unwrap();
        if *b {
            return Err("Already busy with the update.".into());
        }
        *b = true;
    }
    let r = (|| {
        // An extra copy of every note first, just in case.
        crate::backup_for_update(app)?;
        ctl.set(app, |s| {
            s.state = "downloading".into();
            s.progress = 0.0;
            s.message.clear();
        });
        let exe = download(&ctl, &offer, &server(), &|f| ctl.set(app, |s| s.progress = f))?;
        ctl.set(app, |s| {
            s.state = "installing".into();
            s.progress = 1.0;
        });
        run_installer(&exe, true)
    })();
    *ctl.busy.lock().unwrap() = false;
    r?;
    let h = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        h.exit(0);
    });
    Ok(())
}

#[cfg(windows)]
fn run_installer(setup: &Path, reopen: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Wait for this copy to close, install silently, then (if asked) open the new one.
    let line = format!(
        "/S /C \"ping -n 3 127.0.0.1 >nul & start \"\" /wait \"{}\" /S{}\"",
        setup.display(),
        if reopen { format!(" & start \"\" \"{}\"", exe.display()) } else { String::new() }
    );
    std::process::Command::new("cmd")
        .raw_arg(line)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start the installer: {e}"))
}

#[cfg(not(windows))]
fn run_installer(_setup: &Path, _reopen: bool) -> Result<(), String> {
    Err("Updates install on Windows only.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn good() -> Value {
        json!({ "update": true, "version": "1.3.0", "notes": "Faster", "sha256": "ab".repeat(32), "size": 1234,
                "filename": "AtomicNotepad-1.3.0-Windows.zip", "url": "/download/atomic-notepad/1.3.0/AtomicNotepad-1.3.0-Windows.zip" })
    }

    #[test]
    fn versions() {
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(is_newer("v2", "1.2.0"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("latest", "1.2.0"));
        assert!(is_newer("1.2.1", "1.2.0"));
    }

    #[test]
    fn answers() {
        assert_eq!(read_answer(&json!({ "update": false }), "1.2.0").unwrap(), None);
        let o = read_answer(&good(), "1.2.0").unwrap().unwrap();
        assert_eq!(o.version, "1.3.0");
        assert_eq!(read_answer(&good(), "1.3.0").unwrap(), None, "same version isn't an update");
        let mut v = good();
        v["url"] = json!("https://evil.example/download/atomic-notepad/1.3.0/AtomicNotepad-1.3.0-Windows.zip");
        assert!(read_answer(&v, "1.2.0").is_err(), "links elsewhere refused");
        let mut v = good();
        v["url"] = json!("/download/atomic-notepad/../x/AtomicNotepad-1.3.0-Windows.zip");
        assert!(read_answer(&v, "1.2.0").is_err());
        let mut v = good();
        v["url"] = json!("/download/cockpit-anywhere/1.3.0/AtomicNotepad-1.3.0-Windows.zip");
        assert!(read_answer(&v, "1.2.0").is_err(), "another program's download refused");
        let mut v = good();
        v["filename"] = json!("evil.exe");
        assert!(read_answer(&v, "1.2.0").is_err());
        let mut v = good();
        v["sha256"] = json!("nope");
        assert!(read_answer(&v, "1.2.0").is_err());
        let mut v = good();
        v["size"] = json!(0);
        assert!(read_answer(&v, "1.2.0").is_err());
    }
}
