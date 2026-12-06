//! Atomic Notepad engine: SQLite storage, tree operations, search,
//! backups, export/import and optional encryption.
//!
//! Security notes
//! - Encrypted folders: the text AND names of everything in a folder marked
//!   encrypted are sealed with AES-256-GCM under a random data key. The master
//!   password (via Argon2id, 64 MiB, 3 passes) unwraps that key; a one-time
//!   recovery key can unwrap it too. The key only lives in memory while
//!   unlocked and is wiped (zeroized) on lock and on exit.
//! - Encrypted items go to the sync server still sealed: the server can't read them.
//! - `secure_delete` is on, so deleted or overwritten text is zeroed in the file.
//! - The web page can't touch arbitrary files: every file dialog runs here in
//!   Rust, and the page only ever receives what the user picked.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

mod sync;
mod updater;
use std::time::{SystemTime, UNIX_EPOCH};

use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use zeroize::Zeroize;

type Res<T> = Result<T, String>;
type Key = [u8; 32];

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

const ENC_PREFIX: &str = "ENC1:";
const ENC_CHECK_PLAIN: &str = "atomic-notepad-key-check";
/// Argon2id cost used for new passwords. Older files without a stored value
/// fall back to LEGACY_KDF.
const KDF_DEFAULT: &str = "m=65536,t=3,p=1";
const LEGACY_KDF: &str = "m=19456,t=2,p=1";
const MIN_PASSWORD: usize = 8;
/// After every 3 wrong passwords the app makes you wait, longer each time.
const TRIES_PER_STEP: i64 = 3;
const LOCK_STEPS_SECS: [i64; 5] = [30, 60, 300, 900, 3600];
/// New passwords must need at least this many guesses (zxcvbn estimate):
/// about 30 years at 1,000 guesses a second.
const MIN_GUESSES: f64 = 1e12;
const OFFLINE_GUESSES_PER_SEC: f64 = 1000.0;
const MAX_BACKUPS: usize = 10;
const BACKUP_INTERVAL_MS: i64 = 60 * 60 * 1000;
const LAUNCH_BACKUP_MIN_GAP_MS: i64 = 10 * 60 * 1000;
const MAX_IMPORT_BYTES: u64 = 20 * 1024 * 1024;

// ---------------------------------------------------------------- state

struct Inner {
    conn: Connection,
    db_path: PathBuf,
    key: Option<Key>,
    last_backup: i64,
}

impl Inner {
    /// For reading: opens whatever is sealed (if unlocked).
    fn crypt(&self) -> Crypt {
        Crypt { key: self.key, on: false }
    }
    /// For writing something new into `parent`: seals it if that folder is encrypted.
    fn crypt_for(&self, parent: Option<i64>) -> Crypt {
        Crypt { key: self.key, on: enc_of(&self.conn, parent) }
    }
    /// For changing an existing item: seals if it's encrypted.
    fn crypt_item(&self, id: i64) -> Crypt {
        Crypt { key: self.key, on: item_enc(&self.conn, id) }
    }
    fn forget_key(&mut self) {
        if let Some(k) = self.key.as_mut() {
            k.zeroize();
        }
        self.key = None;
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.forget_key();
    }
}

struct AppState {
    inner: Mutex<Option<Inner>>,
    /// Syncing with an Atomic Notes server.
    sync: Arc<sync::SyncCtl>,
    config_dir: PathBuf,
    pending_move: Mutex<Option<PathBuf>>,
    last_export: Mutex<Option<PathBuf>>,
    /// A .an file waiting to be imported: (file name, bytes).
    pending_an: Mutex<Option<(String, Vec<u8>)>>,
}

#[derive(Serialize, Deserialize, Default)]
struct Config {
    db_path: Option<String>,
}

fn config_file(dir: &Path) -> PathBuf {
    dir.join("config.json")
}

fn read_config(dir: &Path) -> Config {
    fs::read_to_string(config_file(dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_config(dir: &Path, cfg: &Config) -> Res<()> {
    fs::create_dir_all(dir).map_err(err)?;
    fs::write(config_file(dir), serde_json::to_string_pretty(cfg).map_err(err)?).map_err(err)
}

fn harden(conn: &Connection) -> Res<()> {
    // Zero out deleted/overwritten content inside the file, and never keep
    // temp tables on disk.
    conn.execute_batch("PRAGMA secure_delete = ON; PRAGMA temp_store = MEMORY;")
        .map_err(err)
}

fn open_db(path: &Path) -> Res<Connection> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(err)?;
    }
    let conn = Connection::open(path).map_err(err)?;
    harden(&conn)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = OFF;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS items(
            id INTEGER PRIMARY KEY,
            parent_id INTEGER,
            kind TEXT NOT NULL,
            title TEXT NOT NULL,
            content TEXT NOT NULL DEFAULT '',
            sort REAL NOT NULL DEFAULT 0,
            pinned INTEGER NOT NULL DEFAULT 0,
            expanded INTEGER NOT NULL DEFAULT 0,
            auto_title INTEGER NOT NULL DEFAULT 0,
            trashed INTEGER NOT NULL DEFAULT 0,
            trashed_at INTEGER,
            created INTEGER NOT NULL,
            updated INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_items_parent ON items(parent_id);
         CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
    .map_err(err)?;
    // v1.0.1: remember each note's view (edit or Markdown preview).
    let has_view: bool = conn
        .query_row("SELECT COUNT(*) FROM pragma_table_info('items') WHERE name='view'", [], |r| r.get::<_, i64>(0))
        .map(|n| n > 0)
        .unwrap_or(false);
    if !has_view {
        conn.execute_batch("ALTER TABLE items ADD COLUMN view TEXT NOT NULL DEFAULT 'edit';")
            .map_err(err)?;
    }
    migrate_v11(&conn)?;
    Ok(conn)
}

fn has_column(conn: &Connection, table: &str, col: &str) -> bool {
    conn.query_row(
        &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name=?1"),
        params![col],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .unwrap_or(false)
}

/// v1.1: per-folder encryption and server sync.
/// - enc: this item's name and text are sealed (it's in an encrypted folder).
/// - uid: permanent id shared with the server; base_rev: the server's change
///   number when we last synced it (0 = never); dirty/lv: changed here since.
/// - share_id/owner/perm: a copy of something another person shared with us.
/// Triggers mark local changes for the next sync, except while a sync is
/// applying the server's changes (sync_ctl.applying = 1).
fn migrate_v11(conn: &Connection) -> Res<()> {
    if !has_column(conn, "items", "enc") {
        conn.execute_batch(
            "ALTER TABLE items ADD COLUMN enc INTEGER NOT NULL DEFAULT 0;
             -- Before v1.1 a password encrypted everything: those items stay encrypted.
             UPDATE items SET enc = 1 WHERE title LIKE 'ENC1:%';",
        )
        .map_err(err)?;
        let had_enc: i64 = conn.query_row("SELECT COUNT(*) FROM items WHERE enc=1", [], |r| r.get(0)).unwrap_or(0);
        if had_enc > 0 {
            put_setting(conn, "enc_migrate_pending", "1")?;
        }
    }
    for (col, ddl) in [
        ("uid", "ALTER TABLE items ADD COLUMN uid TEXT;"),
        ("base_rev", "ALTER TABLE items ADD COLUMN base_rev INTEGER NOT NULL DEFAULT 0;"),
        ("dirty", "ALTER TABLE items ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;"),
        ("lv", "ALTER TABLE items ADD COLUMN lv INTEGER NOT NULL DEFAULT 0;"),
        ("share_id", "ALTER TABLE items ADD COLUMN share_id INTEGER;"),
        ("owner", "ALTER TABLE items ADD COLUMN owner TEXT;"),
        ("perm", "ALTER TABLE items ADD COLUMN perm TEXT;"),
    ] {
        if !has_column(conn, "items", col) {
            conn.execute_batch(ddl).map_err(err)?;
        }
    }
    conn.execute_batch(
        "UPDATE items SET uid = lower(hex(randomblob(16))) WHERE uid IS NULL;
         CREATE INDEX IF NOT EXISTS idx_items_uid ON items(uid);
         CREATE TABLE IF NOT EXISTS pending_deletes(uid TEXT PRIMARY KEY, base_rev INTEGER NOT NULL, share_id INTEGER);
         CREATE TABLE IF NOT EXISTS sync_ctl(applying INTEGER NOT NULL);
         INSERT INTO sync_ctl(applying) SELECT 0 WHERE NOT EXISTS (SELECT 1 FROM sync_ctl);
         UPDATE sync_ctl SET applying = 0;
         CREATE TRIGGER IF NOT EXISTS d_ins AFTER INSERT ON items WHEN (SELECT applying FROM sync_ctl) = 0 BEGIN
           UPDATE items SET dirty = 1, lv = lv + 1, uid = COALESCE(NEW.uid, lower(hex(randomblob(16)))) WHERE id = NEW.id;
           DELETE FROM pending_deletes WHERE uid = NEW.uid;
         END;
         CREATE TRIGGER IF NOT EXISTS d_upd
           AFTER UPDATE OF parent_id, kind, title, content, sort, pinned, auto_title, trashed, trashed_at, view, enc ON items
           WHEN (SELECT applying FROM sync_ctl) = 0
         BEGIN
           UPDATE items SET dirty = 1, lv = lv + 1 WHERE id = NEW.id;
         END;
         CREATE TRIGGER IF NOT EXISTS d_del AFTER DELETE ON items
           WHEN (SELECT applying FROM sync_ctl) = 0 AND OLD.base_rev <> 0
         BEGIN
           INSERT OR REPLACE INTO pending_deletes(uid, base_rev, share_id) VALUES (OLD.uid, OLD.base_rev, OLD.share_id);
         END;",
    )
    .map_err(err)?;
    Ok(())
}

/// True if this folder (or one above it) is encrypted, so things put in it
/// must be encrypted too. None (the top level) is never encrypted.
fn enc_of(conn: &Connection, mut id: Option<i64>) -> bool {
    let mut n = 0;
    while let Some(cur) = id {
        n += 1;
        if n > 10_000 {
            return false;
        }
        let row: Option<(Option<i64>, i64)> = conn
            .query_row("SELECT parent_id, enc FROM items WHERE id=?1", params![cur], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()
            .flatten();
        match row {
            Some((p, e)) => {
                if e != 0 {
                    return true;
                }
                id = p;
            }
            None => return false,
        }
    }
    false
}

fn item_enc(conn: &Connection, id: i64) -> bool {
    conn.query_row("SELECT enc FROM items WHERE id=?1", params![id], |r| r.get::<_, i64>(0)).map(|e| e != 0).unwrap_or(false)
}

/// (share id, owner, permission) if this item is a copy of something shared with us.
fn share_of(conn: &Connection, id: i64) -> Option<(i64, String, String)> {
    conn.query_row("SELECT share_id, owner, perm FROM items WHERE id=?1 AND share_id IS NOT NULL", params![id], |r| {
        Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, Option<String>>(2)?.unwrap_or_default()))
    })
    .optional()
    .ok()
    .flatten()
}

fn not_yours(owner: &str) -> String {
    format!("This belongs to {owner}. Right-click it and choose Request delete to ask them to remove it.")
}

/// Refuse changes to something shared with us as view only.
fn need_edit(conn: &Connection, id: i64) -> Res<()> {
    if let Some((_, owner, perm)) = share_of(conn, id) {
        if perm != "edit" {
            return Err(format!("{owner} shared this with you as view only."));
        }
    }
    Ok(())
}

fn backups_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"))
}

fn list_backup_files(db_path: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(backups_dir(db_path))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("atomic-notes_") && n.ends_with(".db"))
                        .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// When a backup was made: read from its file name (re-encrypting a backup
/// changes the file's modified time), falling back to the file time.
fn backup_time(p: &Path) -> i64 {
    use chrono::TimeZone;
    let name = p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let stamp: String = name.trim_start_matches("atomic-notes_").chars().take(19).collect();
    if let Ok(nd) = chrono::NaiveDateTime::parse_from_str(&stamp, "%Y-%m-%d_%H-%M-%S") {
        if let Some(dt) = chrono::Local.from_local_datetime(&nd).earliest() {
            return dt.timestamp_millis();
        }
    }
    fs::metadata(p)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn latest_backup_time(db_path: &Path) -> i64 {
    list_backup_files(db_path).last().map(|p| backup_time(p)).unwrap_or(0)
}

fn do_backup(inner: &mut Inner) -> Res<String> {
    let dir = backups_dir(&inner.db_path);
    fs::create_dir_all(&dir).map_err(err)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut target = dir.join(format!("atomic-notes_{stamp}.db"));
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("atomic-notes_{stamp}-{n}.db"));
        n += 1;
    }
    inner
        .conn
        .execute("VACUUM INTO ?1", params![target.to_string_lossy()])
        .map_err(err)?;
    inner.last_backup = now_ms();
    let files = list_backup_files(&inner.db_path);
    if files.len() > MAX_BACKUPS {
        for old in &files[..files.len() - MAX_BACKUPS] {
            let _ = fs::remove_file(old);
        }
    }
    Ok(target.file_name().unwrap().to_string_lossy().to_string())
}

fn item_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
        .unwrap_or(0)
}

fn with<T>(state: &State<AppState>, f: impl FnOnce(&mut Inner) -> Res<T>) -> Res<T> {
    let mut guard = state.inner.lock().map_err(|_| "state poisoned".to_string())?;
    let inner = guard.as_mut().ok_or("database is not open")?;
    f(inner)
}

// ---------------------------------------------------------------- crypto

fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", params![key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

fn put_setting(conn: &Connection, key: &str, value: &str) -> Res<()> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )
    .map_err(err)?;
    Ok(())
}

/// A master password exists (new-style vault, or a pre-1.1 password not yet converted).
fn enc_enabled(conn: &Connection) -> bool {
    vault_get(conn).is_some() || get_setting(conn, "enc_salt").is_some()
}

/// The master-password vault. A random data key seals encrypted folders; the
/// password (and separately the recovery key) only unwrap that data key, so
/// changing the password never re-encrypts anything. Synced to the server so
/// every desktop of the account uses the same master password. It never
/// contains the password or the data key in the clear.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Vault {
    v: u8,
    salt: String,
    kdf: String,
    /// data key sealed with the password-derived key
    wrap: String,
    rsalt: String,
    /// data key sealed with the recovery-key-derived key
    rwrap: String,
    /// ENC_CHECK_PLAIN sealed with the data key: same for every vault holding this key
    check: String,
}

fn vault_get(conn: &Connection) -> Option<Vault> {
    get_setting(conn, "vault").filter(|s| !s.is_empty()).and_then(|s| serde_json::from_str(&s).ok())
}

fn vault_put(conn: &Connection, v: &Vault) -> Res<()> {
    put_setting(conn, "vault", &serde_json::to_string(v).map_err(err)?)?;
    put_setting(conn, "vault_dirty", "1")
}

fn wrap_key(with: &Key, data: &Key) -> Res<String> {
    encrypt(with, &B64.encode(data))
}

fn unwrap_key(with: &Key, wrapped: &str) -> Res<Key> {
    let s = decrypt(with, wrapped)?;
    let b = B64.decode(s).map_err(|_| "corrupt key")?;
    let mut k = [0u8; 32];
    if b.len() != 32 {
        return Err("corrupt key".into());
    }
    k.copy_from_slice(&b);
    Ok(k)
}

const B32: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// 32 characters from a 32-letter alphabet (160 bits), in groups of four.
fn new_recovery_code() -> String {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    let chars: Vec<char> = b.iter().map(|x| B32[(*x as usize) % 32] as char).collect();
    chars.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

fn norm_code(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

fn salt_b64() -> (String, [u8; 16]) {
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    (B64.encode(salt), salt)
}

fn make_vault(data: &Key, password: &str, code: &str, check: Option<String>) -> Res<Vault> {
    let (salt, sb) = salt_b64();
    let (rsalt, rb) = salt_b64();
    let mut pk = derive_key(password, &sb, KDF_DEFAULT)?;
    let mut rk = derive_key(&norm_code(code), &rb, KDF_DEFAULT)?;
    let v = Vault {
        v: 2,
        salt,
        kdf: KDF_DEFAULT.into(),
        wrap: wrap_key(&pk, data)?,
        rsalt,
        rwrap: wrap_key(&rk, data)?,
        check: match check {
            Some(c) => c,
            None => encrypt(data, ENC_CHECK_PLAIN)?,
        },
    };
    pk.zeroize();
    rk.zeroize();
    Ok(v)
}

fn vault_check(v: &Vault, data: &Key) -> bool {
    decrypt(data, &v.check).map(|s| s == ENC_CHECK_PLAIN).unwrap_or(false)
}

fn parse_kdf(s: &str) -> (u32, u32, u32) {
    let mut m = 19456;
    let mut t = 2;
    let mut p = 1;
    for part in s.split(',') {
        let mut kv = part.splitn(2, '=');
        let k = kv.next().unwrap_or("").trim();
        let v: u32 = kv.next().unwrap_or("").trim().parse().unwrap_or(0);
        match k {
            "m" if v >= 8 => m = v,
            "t" if v >= 1 => t = v,
            "p" if v >= 1 => p = v,
            _ => {}
        }
    }
    (m, t, p)
}

fn derive_key(password: &str, salt: &[u8], kdf: &str) -> Res<Key> {
    let (m, t, p) = parse_kdf(kdf);
    let params = argon2::Params::new(m, t, p, Some(32)).map_err(err)?;
    let a2 = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = [0u8; 32];
    a2.hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| format!("key derivation failed: {e}"))?;
    Ok(key)
}

fn encrypt(key: &Key, plain: &str) -> Res<String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(err)?;
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ct = cipher.encrypt(&nonce, plain.as_bytes()).map_err(|_| "encryption failed")?;
    let mut blob = nonce.to_vec();
    blob.extend_from_slice(&ct);
    Ok(format!("{ENC_PREFIX}{}", B64.encode(blob)))
}

fn decrypt(key: &Key, stored: &str) -> Res<String> {
    let data = B64
        .decode(stored.trim_start_matches(ENC_PREFIX))
        .map_err(|_| "corrupt encrypted data")?;
    if data.len() < 12 {
        return Err("corrupt encrypted data".into());
    }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(err)?;
    let plain = cipher
        .decrypt(Nonce::from_slice(&data[..12]), &data[12..])
        .map_err(|_| "wrong password or corrupt data")?;
    String::from_utf8(plain).map_err(err)
}

/// A snapshot of the encryption state, safe to use while the connection is
/// mutably borrowed by a transaction. Wipes its key copy when dropped.
struct Crypt {
    key: Option<Key>,
    on: bool,
}

impl Crypt {
    fn open(&self, stored: String) -> Res<String> {
        if stored.starts_with(ENC_PREFIX) {
            match &self.key {
                Some(k) => decrypt(k, &stored),
                None => Err("LOCKED".into()),
            }
        } else {
            Ok(stored)
        }
    }
    fn seal(&self, plain: &str) -> Res<String> {
        if self.on {
            match &self.key {
                Some(k) => encrypt(k, plain),
                None => Err("LOCKED".into()),
            }
        } else {
            Ok(plain.to_string())
        }
    }
    /// An item with its name opened. While locked, encrypted items show a
    /// placeholder name and are marked locked instead of failing.
    fn item(&self, mut it: Item) -> Res<Item> {
        if it.title.starts_with(ENC_PREFIX) && self.key.is_none() {
            it.title = if it.kind == "folder" { "Encrypted folder".into() } else { "Encrypted note".into() };
            it.locked = true;
            return Ok(it);
        }
        match self.open(it.title) {
            Ok(t) => it.title = t,
            // Sealed with some other key: show it, but locked, rather than failing the whole list.
            Err(_) => {
                it.title = if it.kind == "folder" { "Encrypted folder (can't open)".into() } else { "Encrypted note (can't open)".into() };
                it.locked = true;
            }
        }
        Ok(it)
    }
    fn ready(&self) -> Res<()> {
        if self.on && self.key.is_none() {
            Err("LOCKED".into())
        } else {
            Ok(())
        }
    }
}

impl Drop for Crypt {
    fn drop(&mut self) {
        if let Some(k) = self.key.as_mut() {
            k.zeroize();
        }
    }
}

fn check_key(conn: &Connection, key: &Key) -> bool {
    if let Some(v) = vault_get(conn) {
        return vault_check(&v, key);
    }
    get_setting(conn, "enc_check")
        .map(|c| decrypt(key, &c).map(|s| s == ENC_CHECK_PLAIN).unwrap_or(false))
        .unwrap_or(false)
}

fn verify_password(conn: &Connection, password: &str) -> Res<Key> {
    if let Some(v) = vault_get(conn) {
        let salt = B64.decode(&v.salt).map_err(err)?;
        let mut pk = derive_key(password, &salt, &v.kdf)?;
        let res = unwrap_key(&pk, &v.wrap);
        pk.zeroize();
        return match res {
            Ok(k) if vault_check(&v, &k) => Ok(k),
            _ => Err("Wrong password".into()),
        };
    }
    // A password from before v1.1: the key was made straight from it.
    let salt = get_setting(conn, "enc_salt").ok_or("No master password is set")?;
    let kdf = get_setting(conn, "enc_kdf").unwrap_or_else(|| LEGACY_KDF.to_string());
    let salt = B64.decode(salt).map_err(err)?;
    let mut key = derive_key(password, &salt, &kdf)?;
    if check_key(conn, &key) {
        Ok(key)
    } else {
        key.zeroize();
        Err("Wrong password".into())
    }
}

fn setting_i64(conn: &Connection, key: &str) -> i64 {
    get_setting(conn, key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Seconds left before another password attempt is allowed.
fn lock_wait_secs(conn: &Connection) -> i64 {
    let now = now_ms();
    let until = setting_i64(conn, "enc_lock_until");
    let last_fail = setting_i64(conn, "enc_last_fail");
    // If the clock was turned back past the last failure, restart the wait
    // instead of letting it expire early.
    if last_fail > now && until > 0 {
        let fails = setting_i64(conn, "enc_fails").max(TRIES_PER_STEP);
        let step = ((fails / TRIES_PER_STEP - 1) as usize).min(LOCK_STEPS_SECS.len() - 1);
        let new_until = now + LOCK_STEPS_SECS[step] * 1000;
        let _ = put_setting(conn, "enc_lock_until", &new_until.to_string());
        let _ = put_setting(conn, "enc_last_fail", &now.to_string());
        return LOCK_STEPS_SECS[step];
    }
    ((until - now + 999) / 1000).max(0)
}

/// Password check with brute-force protection. The counter lives in the
/// database, so restarting the app doesn't reset it. Errors:
/// "WAIT:<secs>" while locked out, "WRONG:<tries left before a wait>".
fn guarded_verify(conn: &Connection, password: &str) -> Res<Key> {
    let wait = lock_wait_secs(conn);
    if wait > 0 {
        return Err(format!("WAIT:{wait}"));
    }
    match verify_password(conn, password) {
        Ok(k) => {
            let _ = conn.execute(
                "DELETE FROM settings WHERE key IN ('enc_fails','enc_lock_until','enc_last_fail')",
                [],
            );
            Ok(k)
        }
        Err(e) if e == "Wrong password" => {
            let fails = setting_i64(conn, "enc_fails") + 1;
            let now = now_ms();
            put_setting(conn, "enc_fails", &fails.to_string())?;
            put_setting(conn, "enc_last_fail", &now.to_string())?;
            if fails % TRIES_PER_STEP == 0 {
                let step = ((fails / TRIES_PER_STEP - 1) as usize).min(LOCK_STEPS_SECS.len() - 1);
                let secs = LOCK_STEPS_SECS[step];
                put_setting(conn, "enc_lock_until", &(now + secs * 1000).to_string())?;
                return Err(format!("WAIT:{secs}"));
            }
            Err(format!("WRONG:{}", TRIES_PER_STEP - fails % TRIES_PER_STEP))
        }
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------- password strength

#[derive(Serialize)]
struct Strength {
    /// 0..=5 for the meter
    level: u8,
    ok: bool,
    crack_time: String,
    warning: Option<String>,
    suggestions: Vec<String>,
}

fn human_duration(secs: f64) -> String {
    let units = [
        (60.0, "second"),
        (60.0, "minute"),
        (24.0, "hour"),
        (30.4, "day"),
        (12.0, "month"),
        (100.0, "year"),
    ];
    if secs < 1.0 {
        return "instantly".into();
    }
    let mut v = secs;
    for (div, name) in units {
        if v < div {
            let n = v.round().max(1.0) as u64;
            return format!("about {n} {name}{}", if n == 1 { "" } else { "s" });
        }
        v /= div;
    }
    // v is now in centuries
    if v < 10_000.0 {
        let n = v.round().max(1.0) as u64;
        format!("about {n} centur{}", if n == 1 { "y" } else { "ies" })
    } else {
        "more than a million years".into()
    }
}

fn strength_of(password: &str) -> Strength {
    let e = zxcvbn::zxcvbn(
        password,
        &["atomic", "notepad", "atomicnotepad", "atomic notepad", "password"],
    );
    let guesses = e.guesses() as f64;
    let lg = guesses.max(1.0).log10();
    let level = if lg < 6.0 { 0 } else if lg < 8.0 { 1 } else if lg < 10.0 { 2 } else if lg < 12.0 { 3 } else if lg < 14.0 { 4 } else { 5 };
    let long_enough = password.chars().count() >= MIN_PASSWORD;
    let (warning, suggestions) = match e.feedback() {
        Some(f) => (
            f.warning().map(|w| w.to_string()),
            f.suggestions().iter().map(|s| s.to_string()).collect(),
        ),
        None => (None, vec![]),
    };
    Strength {
        level: if password.is_empty() { 0 } else { level },
        ok: long_enough && guesses >= MIN_GUESSES,
        crack_time: human_duration(guesses / OFFLINE_GUESSES_PER_SEC),
        warning,
        suggestions,
    }
}

#[tauri::command]
fn password_strength(password: String) -> Strength {
    strength_of(&password)
}

/// Re-encode every title and note body from `old` to `new` (None = plain text).
fn vacuum(conn: &Connection) {
    let _ = conn.execute_batch("VACUUM");
}

/// Re-seal every encrypted value from one data key to another (used when a
/// PC adopts the account's master password).
fn rekey_values(conn: &mut Connection, old: &Key, new: &Key) -> Res<()> {
    let from = Crypt { key: Some(*old), on: false };
    let to = Crypt { key: Some(*new), on: true };
    let tx = conn.transaction().map_err(err)?;
    {
        let rows: Vec<(i64, String, String)> = {
            let mut st = tx.prepare("SELECT id, title, content FROM items WHERE title LIKE 'ENC1:%' OR content LIKE 'ENC1:%'").map_err(err)?;
            let it = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
            it.collect::<rusqlite::Result<Vec<_>>>().map_err(err)?
        };
        for (id, title, content) in rows {
            let t = if title.starts_with(ENC_PREFIX) { to.seal(&from.open(title)?)? } else { title };
            let c = if content.starts_with(ENC_PREFIX) { to.seal(&from.open(content)?)? } else { content };
            tx.execute("UPDATE items SET title=?1, content=?2 WHERE id=?3", params![t, c, id]).map_err(err)?;
        }
    }
    tx.commit().map_err(err)?;
    Ok(())
}

/// The same for every backup and GoBack point, so they stay readable.
fn rekey_files(db_path: &Path, old: &Key, new: &Key) {
    for p in list_backup_files(db_path).into_iter().chain(list_checkpoints(&goback_dir(db_path))) {
        if let Ok(mut c) = Connection::open(&p) {
            if rekey_values(&mut c, old, new).is_ok() {
                let _ = c.execute_batch("VACUUM");
            }
        }
    }
}

fn new_salt() -> (String, [u8; 16]) {
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    (B64.encode(salt), salt)
}

// ---------------------------------------------------------------- items

#[derive(Serialize, Clone)]
struct Item {
    id: i64,
    parent_id: Option<i64>,
    kind: String,
    title: String,
    sort: f64,
    pinned: bool,
    expanded: bool,
    trashed: bool,
    trashed_at: Option<i64>,
    created: i64,
    updated: i64,
    view: String,
    enc: bool,
    /// Encrypted and the master password hasn't been entered yet.
    locked: bool,
    uid: String,
    /// Has been to the server at least once.
    synced: bool,
    /// Shared with someone (the owner's side).
    shared: bool,
    /// A copy of something shared with me.
    share_id: Option<i64>,
    owner: Option<String>,
    perm: Option<String>,
    #[serde(rename = "virtual")]
    is_virtual: bool,
}

/// Item columns; older databases (backups, GoBack points) fill in defaults.
fn item_cols(conn: &Connection) -> String {
    let c = |col: &str, dflt: &str| if has_column(conn, "items", col) { col.to_string() } else { dflt.to_string() };
    format!(
        "id,parent_id,kind,title,sort,pinned,expanded,trashed,trashed_at,created,updated,{},{},{},{},{},{},{}",
        c("view", "'edit'"),
        c("enc", "(title LIKE 'ENC1:%')"),
        c("uid", "''"),
        c("base_rev", "0"),
        c("share_id", "NULL"),
        c("owner", "NULL"),
        c("perm", "NULL")
    )
}

fn row_item(r: &rusqlite::Row) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        kind: r.get(2)?,
        title: r.get(3)?,
        sort: r.get(4)?,
        pinned: r.get::<_, i64>(5)? != 0,
        expanded: r.get::<_, i64>(6)? != 0,
        trashed: r.get::<_, i64>(7)? != 0,
        trashed_at: r.get(8)?,
        created: r.get(9)?,
        updated: r.get(10)?,
        view: r.get(11)?,
        enc: r.get::<_, i64>(12)? != 0,
        locked: false,
        uid: r.get::<_, Option<String>>(13)?.unwrap_or_default(),
        synced: r.get::<_, i64>(14)? != 0,
        shared: false,
        share_id: r.get(15)?,
        owner: r.get(16)?,
        perm: r.get(17)?,
        is_virtual: false,
    })
}

/// Raw item (title may still be encrypted).
fn get_item(conn: &Connection, id: i64) -> Res<Item> {
    conn.query_row(
        &format!("SELECT {} FROM items WHERE id=?1", item_cols(conn)),
        params![id],
        row_item,
    )
    .map_err(|_| "item not found".to_string())
}

fn all_items(conn: &Connection) -> Res<Vec<Item>> {
    let mut st = conn
        .prepare(&format!("SELECT {} FROM items", item_cols(conn)))
        .map_err(err)?;
    let it = st.query_map([], row_item).map_err(err)?;
    it.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
}

fn children_ids(conn: &Connection, parent: Option<i64>) -> Res<Vec<i64>> {
    let mut st = conn
        .prepare("SELECT id FROM items WHERE parent_id IS ?1 ORDER BY sort, id")
        .map_err(err)?;
    let it = st.query_map(params![parent], |r| r.get(0)).map_err(err)?;
    it.collect::<rusqlite::Result<Vec<i64>>>().map_err(err)
}

fn descendants(conn: &Connection, id: i64) -> Res<Vec<i64>> {
    let mut out = vec![id];
    let mut i = 0;
    while i < out.len() {
        let kids = children_ids(conn, Some(out[i]))?;
        out.extend(kids);
        i += 1;
    }
    Ok(out)
}

/// True if the item or any ancestor is in the trash.
fn in_trash(conn: &Connection, mut id: Option<i64>) -> bool {
    let mut guard = 0;
    while let Some(cur) = id {
        guard += 1;
        if guard > 10_000 {
            return false;
        }
        let row: Option<(Option<i64>, i64)> = conn
            .query_row(
                "SELECT parent_id, trashed FROM items WHERE id=?1",
                params![cur],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        match row {
            Some((parent, trashed)) => {
                if trashed != 0 {
                    return true;
                }
                id = parent;
            }
            None => return false,
        }
    }
    false
}

fn renumber(conn: &Connection, parent: Option<i64>) -> Res<()> {
    for (i, id) in children_ids(conn, parent)?.iter().enumerate() {
        conn.execute("UPDATE items SET sort=?1 WHERE id=?2", params![i as f64, id])
            .map_err(err)?;
    }
    Ok(())
}

fn next_sort(conn: &Connection, parent: Option<i64>) -> f64 {
    conn.query_row(
        "SELECT COALESCE(MAX(sort), -1) + 1 FROM items WHERE parent_id IS ?1",
        params![parent],
        |r| r.get(0),
    )
    .unwrap_or(0.0)
}

fn auto_title_from(content: &str) -> String {
    let line = content
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let line = line.trim_start_matches('#').trim();
    let line = line
        .trim_start_matches("- [ ]")
        .trim_start_matches("- [x]")
        .trim_start_matches("- ")
        .trim();
    let t: String = line.chars().take(60).collect();
    if t.is_empty() {
        "Untitled".into()
    } else {
        t
    }
}

/// Insert with already-sealed title/content.
fn insert_item(
    conn: &Connection,
    parent: Option<i64>,
    kind: &str,
    title: &str,
    content: &str,
    auto_title: bool,
    sort: f64,
) -> Res<i64> {
    let t = now_ms();
    conn.execute(
        "INSERT INTO items(parent_id,kind,title,content,sort,auto_title,created,updated)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
        params![parent, kind, title, content, sort, auto_title as i64, t],
    )
    .map_err(err)?;
    let id = conn.last_insert_rowid();
    // Things made inside an encrypted folder are encrypted (the caller sealed
    // them with crypt_for(parent)); things made inside a shared folder belong
    // to that share.
    if has_column(conn, "items", "enc") {
        conn.execute(
            "UPDATE items SET enc = ?2,
                share_id = (SELECT share_id FROM items WHERE id = ?3),
                owner = (SELECT owner FROM items WHERE id = ?3),
                perm = (SELECT perm FROM items WHERE id = ?3)
             WHERE id = ?1",
            params![id, enc_of(conn, parent) as i64, parent],
        )
        .map_err(err)?;
    }
    Ok(id)
}

// ---------------------------------------------------------------- commands: tree

#[tauri::command]
fn get_tree(state: State<AppState>) -> Res<Vec<Item>> {
    with(&state, |i| {
        let c = i.crypt();
        let shared: HashSet<String> = get_setting(&i.conn, "shared_uids")
            .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
            .map(|v| v.into_iter().collect())
            .unwrap_or_default();
        let mut out: Vec<Item> = all_items(&i.conn)?.into_iter().map(|it| c.item(it)).collect::<Res<_>>()?;
        let mut any_shared_in = false;
        for it in out.iter_mut() {
            if it.share_id.is_some() {
                any_shared_in = true;
                if it.parent_id.is_none() {
                    it.parent_id = Some(-1); // under "Shared with me"
                }
                it.pinned = false;
            } else if shared.contains(&it.uid) {
                it.shared = true;
            }
        }
        if any_shared_in {
            out.push(Item {
                id: -1,
                parent_id: None,
                kind: "folder".into(),
                title: "Shared with me".into(),
                sort: 1e12,
                pinned: false,
                expanded: get_setting(&i.conn, "shared_root_collapsed").is_none(),
                trashed: false,
                trashed_at: None,
                created: 0,
                updated: 0,
                view: "edit".into(),
                enc: false,
                locked: false,
                uid: String::new(),
                synced: true,
                shared: false,
                share_id: None,
                owner: None,
                perm: None,
                is_virtual: true,
            });
        }
        Ok(out)
    })
}

fn create_note_with(i: &mut Inner, parent_id: Option<i64>, title: &str, content: &str, auto: bool) -> Res<Item> {
    if let Some(p) = parent_id {
        need_edit(&i.conn, p)?;
    }
    let c = i.crypt_for(parent_id);
    c.ready()?;
    let sort = next_sort(&i.conn, parent_id);
    let id = insert_item(&i.conn, parent_id, "note", &c.seal(title)?, &c.seal(content)?, auto, sort)?;
    if let Some(p) = parent_id {
        i.conn
            .execute("UPDATE items SET expanded=1 WHERE id=?1", params![p])
            .map_err(err)?;
    }
    c.item(get_item(&i.conn, id)?)
}

fn check_parent(conn: &Connection, parent_id: Option<i64>) -> Res<()> {
    if let Some(p) = parent_id {
        let parent = get_item(conn, p)?;
        if parent.kind != "folder" {
            return Err("parent is not a folder".into());
        }
    }
    Ok(())
}

#[tauri::command]
fn create_item(
    state: State<AppState>,
    parent_id: Option<i64>,
    kind: String,
    title: Option<String>,
) -> Res<Item> {
    with(&state, |i| {
        if kind != "note" && kind != "folder" {
            return Err("bad kind".into());
        }
        check_parent(&i.conn, parent_id)?;
        let given: String = title.unwrap_or_default().trim().chars().take(500).collect();
        if kind == "note" {
            let auto = given.is_empty();
            let t = if auto { "Untitled".to_string() } else { given };
            return create_note_with(i, parent_id, &t, "", auto);
        }
        let t = if given.is_empty() { "New folder".to_string() } else { given };
        if let Some(p) = parent_id {
            need_edit(&i.conn, p)?;
        }
        let c = i.crypt_for(parent_id);
        c.ready()?;
        let sort = next_sort(&i.conn, parent_id);
        let id = insert_item(&i.conn, parent_id, "folder", &c.seal(&t)?, "", false, sort)?;
        if let Some(p) = parent_id {
            i.conn
                .execute("UPDATE items SET expanded=1 WHERE id=?1", params![p])
                .map_err(err)?;
        }
        c.item(get_item(&i.conn, id)?)
    })
}

fn note_text(i: &Inner, id: i64) -> Res<String> {
    let stored: String = i
        .conn
        .query_row("SELECT content FROM items WHERE id=?1", params![id], |r| r.get(0))
        .map_err(|_| "note not found".to_string())?;
    i.crypt().open(stored)
}

#[tauri::command]
fn get_note(state: State<AppState>, id: i64) -> Res<String> {
    with(&state, |i| note_text(i, id))
}

#[derive(Serialize)]
struct SaveResult {
    title: String,
    updated: i64,
}

#[tauri::command]
fn save_note(state: State<AppState>, id: i64, content: String) -> Res<SaveResult> {
    with(&state, |i| {
        need_edit(&i.conn, id)?;
        let c = i.crypt_item(id);
        c.ready()?;
        let (title, auto): (String, i64) = i
            .conn
            .query_row(
                "SELECT title, auto_title FROM items WHERE id=?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| "note not found".to_string())?;
        let stored = c.seal(&content)?;
        let plain_title = if auto != 0 { auto_title_from(&content) } else { c.open(title)? };
        // GoBack: a safety snapshot right before a big deletion, and a
        // checkpoint after roughly every 500 words of changes.
        let old = note_text(i, id).unwrap_or_default();
        let (removed, added) = changed_words(&old, &content);
        let gb = goback_dir(&i.db_path);
        if removed >= GOBACK_BIG_DELETE {
            let _ = checkpoint(&i.conn, &gb, "delete", Some(60_000));
        }
        let t = now_ms();
        i.conn
            .execute(
                "UPDATE items SET content=?1, title=?2, updated=?3 WHERE id=?4",
                params![stored, c.seal(&plain_title)?, t, id],
            )
            .map_err(err)?;
        drop(c);
        // A big deletion already got its safety snapshot; don't also spend a
        // checkpoint on the state right after it.
        let total = if removed >= GOBACK_BIG_DELETE { 0 } else { setting_i64(&i.conn, "goback_words") + removed.max(added) as i64 };
        if total >= GOBACK_EVERY_WORDS {
            put_setting(&i.conn, "goback_words", "0")?;
            let _ = checkpoint(&i.conn, &gb, "words", None);
        } else {
            put_setting(&i.conn, "goback_words", &total.to_string())?;
        }
        if t - i.last_backup > BACKUP_INTERVAL_MS {
            let _ = do_backup(i);
        }
        Ok(SaveResult { title: plain_title, updated: t })
    })
}

#[tauri::command]
fn rename_item(state: State<AppState>, id: i64, title: String) -> Res<Item> {
    with(&state, |i| {
        let t: String = title.trim().chars().take(500).collect();
        if t.is_empty() {
            return Err("Name can't be empty".into());
        }
        need_edit(&i.conn, id)?;
        let c = i.crypt_item(id);
        c.ready()?;
        i.conn
            .execute(
                "UPDATE items SET title=?1, auto_title=0 WHERE id=?2",
                params![c.seal(&t)?, id],
            )
            .map_err(err)?;
        c.item(get_item(&i.conn, id)?)
    })
}

/// Put `ordered_ids` (in order) under `parent_id`; other children follow.
#[tauri::command]
fn move_items(state: State<AppState>, parent_id: Option<i64>, ordered_ids: Vec<i64>) -> Res<()> {
    with(&state, |i| {
        if parent_id == Some(-1) {
            return Err("Choose a shared folder.".into());
        }
        check_parent(&i.conn, parent_id)?;
        // Shared things stay inside their share; my things stay mine.
        let target_share = parent_id.and_then(|p| share_of(&i.conn, p)).map(|s| s.0);
        for id in &ordered_ids {
            let s = share_of(&i.conn, *id);
            if s.as_ref().map(|x| x.0) != target_share {
                return Err(match (&s, target_share) {
                    (Some(_), _) => "Shared notes stay inside the shared folder. Use Make my own copy to keep one of your own.".to_string(),
                    (None, Some(_)) => "Your notes can't be moved into a folder someone shared with you.".to_string(),
                    _ => "Those can't be moved there.".to_string(),
                });
            }
            need_edit(&i.conn, *id)?;
            if s.is_some() && get_item(&i.conn, *id)?.parent_id.is_none() {
                return Err("The shared folder itself can't be moved.".into());
            }
        }
        // Moving into an encrypted folder encrypts; moving out of one decrypts.
        let target_enc = enc_of(&i.conn, parent_id);
        let mut convert: Vec<(i64, bool)> = Vec::new();
        for id in &ordered_ids {
            let it = get_item(&i.conn, *id)?;
            if target_enc && !it.enc {
                convert.push((*id, true));
            } else if !target_enc && it.enc && enc_of(&i.conn, it.parent_id) {
                convert.push((*id, false));
            }
        }
        if !convert.is_empty() && i.key.is_none() {
            return Err("LOCKED".into());
        }
        if let Some(p) = parent_id {
            let mut chain = HashSet::new();
            let mut cur = Some(p);
            while let Some(c) = cur {
                if !chain.insert(c) {
                    break;
                }
                cur = i
                    .conn
                    .query_row("SELECT parent_id FROM items WHERE id=?1", params![c], |r| r.get(0))
                    .optional()
                    .map_err(err)?
                    .flatten();
            }
            for id in &ordered_ids {
                let it = get_item(&i.conn, *id)?;
                if it.kind == "folder" && chain.contains(id) {
                    return Err("Can't move a folder inside itself".into());
                }
            }
        }
        let tx = i.conn.transaction().map_err(err)?;
        let mut old_parents = HashSet::new();
        for (n, id) in ordered_ids.iter().enumerate() {
            let old: Option<i64> = tx
                .query_row("SELECT parent_id FROM items WHERE id=?1", params![id], |r| r.get(0))
                .map_err(err)?;
            old_parents.insert(old);
            tx.execute(
                "UPDATE items SET parent_id=?1, sort=?2 WHERE id=?3",
                params![parent_id, n as f64, id],
            )
            .map_err(err)?;
        }
        let listed: HashSet<i64> = ordered_ids.iter().copied().collect();
        let mut extra = unlisted_children(&tx, parent_id, &listed)?;
        extra.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let base = ordered_ids.len();
        for (k, (id, _)) in extra.iter().enumerate() {
            tx.execute(
                "UPDATE items SET sort=?1 WHERE id=?2",
                params![(base + k) as f64, id],
            )
            .map_err(err)?;
        }
        for p in old_parents {
            if p != parent_id {
                renumber(&tx, p)?;
            }
        }
        if let Some(p) = parent_id {
            tx.execute("UPDATE items SET expanded=1 WHERE id=?1", params![p])
                .map_err(err)?;
        }
        tx.commit().map_err(err)?;
        if let Some(key) = i.key {
            for (id, to_enc) in convert {
                convert_subtree(&mut i.conn, id, &key, to_enc)?;
            }
        }
        Ok(())
    })
}

fn unlisted_children(conn: &Connection, parent: Option<i64>, listed: &HashSet<i64>) -> Res<Vec<(i64, f64)>> {
    let mut st = conn
        .prepare("SELECT id, sort FROM items WHERE parent_id IS ?1")
        .map_err(err)?;
    let it = st
        .query_map(params![parent], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))
        .map_err(err)?;
    let mut v = Vec::new();
    for r in it {
        let (id, s) = r.map_err(err)?;
        if !listed.contains(&id) {
            v.push((id, s));
        }
    }
    Ok(v)
}

#[tauri::command]
fn set_pinned(state: State<AppState>, id: i64, pinned: bool) -> Res<()> {
    with(&state, |i| {
        if share_of(&i.conn, id).is_some() {
            return Err("Shared notes can't be pinned.".into());
        }
        i.conn
            .execute("UPDATE items SET pinned=?1 WHERE id=?2", params![pinned as i64, id])
            .map_err(err)?;
        Ok(())
    })
}

#[tauri::command]
fn set_expanded(state: State<AppState>, id: i64, expanded: bool) -> Res<()> {
    with(&state, |i| {
        if id == -1 {
            return if expanded {
                i.conn.execute("DELETE FROM settings WHERE key='shared_root_collapsed'", []).map(|_| ()).map_err(err)
            } else {
                put_setting(&i.conn, "shared_root_collapsed", "1")
            };
        }
        i.conn
            .execute("UPDATE items SET expanded=?1 WHERE id=?2", params![expanded as i64, id])
            .map_err(err)?;
        Ok(())
    })
}

#[tauri::command]
fn set_view(state: State<AppState>, id: i64, view: String) -> Res<()> {
    if view != "edit" && view != "preview" {
        return Err("bad view".into());
    }
    with(&state, |i| {
        if let Some((_, owner, _)) = share_of(&i.conn, id) {
            return Err(format!("Only {owner} can change how this note is shown."));
        }
        i.conn
            .execute("UPDATE items SET view=?1 WHERE id=?2 AND kind='note'", params![view, id])
            .map_err(err)?;
        Ok(())
    })
}

#[tauri::command]
fn collapse_all(state: State<AppState>) -> Res<()> {
    with(&state, |i| {
        i.conn.execute("UPDATE items SET expanded=0", []).map_err(err)?;
        Ok(())
    })
}

#[tauri::command]
fn trash_item(state: State<AppState>, id: i64) -> Res<()> {
    with(&state, |i| {
        if let Some((_, owner, _)) = share_of(&i.conn, id) {
            return Err(not_yours(&owner));
        }
        i.conn
            .execute(
                "UPDATE items SET trashed=1, trashed_at=?1, pinned=0 WHERE id=?2",
                params![now_ms(), id],
            )
            .map_err(err)?;
        Ok(())
    })
}

#[tauri::command]
fn restore_item(state: State<AppState>, id: i64) -> Res<()> {
    with(&state, |i| {
        let it = get_item(&i.conn, id)?;
        i.conn
            .execute("UPDATE items SET trashed=0, trashed_at=NULL WHERE id=?1", params![id])
            .map_err(err)?;
        let parent_ok = match it.parent_id {
            None => true,
            Some(p) => get_item(&i.conn, p).is_ok() && !in_trash(&i.conn, Some(p)),
        };
        if !parent_ok {
            let s = next_sort(&i.conn, None);
            i.conn
                .execute("UPDATE items SET parent_id=NULL, sort=?1 WHERE id=?2", params![s, id])
                .map_err(err)?;
        }
        Ok(())
    })
}

#[tauri::command]
fn delete_forever(state: State<AppState>, id: i64) -> Res<()> {
    with(&state, |i| {
        if let Some((_, owner, _)) = share_of(&i.conn, id) {
            return Err(not_yours(&owner));
        }
        let ids = descendants(&i.conn, id)?;
        let _ = checkpoint(&i.conn, &goback_dir(&i.db_path), "delete", Some(30_000));
        let tx = i.conn.transaction().map_err(err)?;
        for d in ids {
            tx.execute("DELETE FROM items WHERE id=?1", params![d]).map_err(err)?;
        }
        tx.commit().map_err(err)?;
        Ok(())
    })
}

#[tauri::command]
fn empty_trash(state: State<AppState>) -> Res<usize> {
    with(&state, |i| {
        let tops: Vec<i64> = {
            let mut st = i.conn.prepare("SELECT id FROM items WHERE trashed=1").map_err(err)?;
            let it = st.query_map([], |r| r.get(0)).map_err(err)?;
            it.collect::<rusqlite::Result<Vec<i64>>>().map_err(err)?
        };
        let mut all = Vec::new();
        for t in tops {
            all.extend(descendants(&i.conn, t)?);
        }
        if !all.is_empty() {
            let _ = checkpoint(&i.conn, &goback_dir(&i.db_path), "trash", Some(30_000));
        }
        let tx = i.conn.transaction().map_err(err)?;
        for d in &all {
            tx.execute("DELETE FROM items WHERE id=?1", params![d]).map_err(err)?;
        }
        tx.commit().map_err(err)?;
        vacuum(&i.conn);
        Ok(all.len())
    })
}

fn copy_subtree(conn: &Connection, c: &Crypt, id: i64, new_parent: Option<i64>, sort: f64, suffix: bool) -> Res<i64> {
    let (kind, title, content, auto): (String, String, String, i64) = conn
        .query_row(
            "SELECT kind,title,content,auto_title FROM items WHERE id=?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(err)?;
    // Re-seal for wherever the copy lands (encrypted or not).
    let dest = Crypt { key: c.key, on: enc_of(conn, new_parent) };
    let plain_title = c.open(title)?;
    let t = dest.seal(&if suffix { format!("{plain_title} (copy)") } else { plain_title })?;
    let content = if kind == "note" { dest.seal(&c.open(content)?)? } else { String::new() };
    let auto = !suffix && auto != 0;
    let nid = insert_item(conn, new_parent, &kind, &t, &content, auto, sort)?;
    for (n, ch) in children_ids(conn, Some(id))?.iter().enumerate() {
        if !in_trash(conn, Some(*ch)) {
            copy_subtree(conn, c, *ch, Some(nid), n as f64, false)?;
        }
    }
    Ok(nid)
}

#[tauri::command]
fn duplicate_item(state: State<AppState>, id: i64) -> Res<Item> {
    with(&state, |i| {
        let c = i.crypt();
        let it = get_item(&i.conn, id)?;
        if it.enc {
            Crypt { key: i.key, on: true }.ready()?;
        }
        // A copy of something shared with me becomes my own, at the top.
        let (parent, sort) = if it.share_id.is_some() { (None, next_sort(&i.conn, None)) } else { (it.parent_id, it.sort + 0.5) };
        let tx = i.conn.transaction().map_err(err)?;
        let nid = copy_subtree(&tx, &c, id, parent, sort, true)?;
        renumber(&tx, parent)?;
        tx.commit().map_err(err)?;
        c.item(get_item(&i.conn, nid)?)
    })
}

// ---------------------------------------------------------------- search

#[derive(Serialize)]
struct Hit {
    id: i64,
    title: String,
    snippet: String,
    score: i64,
    updated: i64,
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    if i > s.len() {
        i = s.len();
    }
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn make_snippet(content: &str, lower: &str, term: &str) -> String {
    let pos = if lower.len() == content.len() {
        lower.find(term).unwrap_or(0)
    } else {
        0
    };
    let start = floor_boundary(content, pos.saturating_sub(60));
    let end = floor_boundary(content, pos + term.len() + 100);
    let mut s: String = content[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        s = format!("…{s}");
    }
    if end < content.len() {
        s.push('…');
    }
    s
}

#[tauri::command]
fn search(state: State<AppState>, query: String) -> Res<Vec<Hit>> {
    with(&state, |i| {
        let c = i.crypt();
        let terms: Vec<String> = query
            .to_lowercase()
            .split_whitespace()
            .take(12)
            .map(|s| s.chars().take(100).collect())
            .collect();
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let items = all_items(&i.conn)?;
        let by_id: HashMap<i64, &Item> = items.iter().map(|x| (x.id, x)).collect();
        let hidden = |mut id: i64| -> bool {
            let mut n = 0;
            loop {
                n += 1;
                if n > 10_000 {
                    return false;
                }
                match by_id.get(&id) {
                    Some(it) if it.trashed => return true,
                    Some(it) => match it.parent_id {
                        Some(p) => id = p,
                        None => return false,
                    },
                    None => return false,
                }
            }
        };
        let mut st = i
            .conn
            .prepare("SELECT id, title, content, updated FROM items WHERE kind='note'")
            .map_err(err)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(err)?;
        let mut hits = Vec::new();
        for row in rows {
            let (id, stored_title, stored, updated) = row.map_err(err)?;
            if hidden(id) {
                continue;
            }
            let (Ok(title), Ok(content)) = (c.open(stored_title), c.open(stored)) else { continue };
            let tl = title.to_lowercase();
            let cl = content.to_lowercase();
            let mut score = 0;
            let mut all = true;
            for t in &terms {
                let in_t = tl.contains(t.as_str());
                let in_c = cl.contains(t.as_str());
                if !in_t && !in_c {
                    all = false;
                    break;
                }
                if in_t {
                    score += 10;
                }
                if in_c {
                    score += 1 + cl.matches(t.as_str()).count().min(20) as i64;
                }
            }
            if !all {
                continue;
            }
            let first = terms.iter().find(|t| cl.contains(t.as_str())).cloned();
            let snippet = match first {
                Some(t) => make_snippet(&content, &cl, &t),
                None => make_snippet(&content, &cl, ""),
            };
            hits.push(Hit { id, title, snippet, score, updated });
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then(b.updated.cmp(&a.updated)));
        hits.truncate(300);
        Ok(hits)
    })
}

// ---------------------------------------------------------------- settings

#[tauri::command]
fn get_settings(state: State<AppState>) -> Res<HashMap<String, String>> {
    with(&state, |i| {
        let mut st = i.conn.prepare("SELECT key, value FROM settings").map_err(err)?;
        let it = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(err)?;
        let mut m = HashMap::new();
        for r in it {
            let (k, v) = r.map_err(err)?;
            if !k.starts_with("enc_") {
                m.insert(k, v);
            }
        }
        Ok(m)
    })
}

#[tauri::command]
fn set_setting(state: State<AppState>, key: String, value: String) -> Res<()> {
    if !matches!(key.as_str(), "ui" | "session") || value.len() > 100_000 {
        return Err("unknown setting".into());
    }
    with(&state, |i| put_setting(&i.conn, &key, &value))
}

// ---------------------------------------------------------------- encryption commands

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VaultStatus {
    /// A master password is set.
    exists: bool,
    unlocked: bool,
    /// Encrypted items in this database.
    enc_items: i64,
    /// After converting a pre-1.1 password: ask which folders stay encrypted.
    migrate_pending: bool,
    /// This PC's master password differs from the account's on the server.
    conflict: bool,
}

#[tauri::command]
fn vault_status(state: State<AppState>) -> Res<VaultStatus> {
    with(&state, |i| {
        let exists = enc_enabled(&i.conn);
        let enc_items: i64 = i.conn.query_row("SELECT COUNT(*) FROM items WHERE enc=1", [], |r| r.get(0)).unwrap_or(0);
        Ok(VaultStatus {
            exists,
            unlocked: exists && i.key.is_some(),
            enc_items,
            migrate_pending: get_setting(&i.conn, "enc_migrate_pending").is_some(),
            conflict: get_setting(&i.conn, "vault_conflict").is_some(),
        })
    })
}

#[tauri::command]
fn unlock_wait(state: State<AppState>) -> Res<i64> {
    with(&state, |i| Ok(if enc_enabled(&i.conn) { lock_wait_secs(&i.conn) } else { 0 }))
}

#[derive(Serialize)]
struct UnlockResult {
    /// Set when an old-style password was just converted: show it once.
    recovery: Option<String>,
}

#[tauri::command]
fn unlock(state: State<AppState>, password: String) -> Res<UnlockResult> {
    with(&state, |i| {
        let key = guarded_verify(&i.conn, &password)?;
        let mut recovery = None;
        if vault_get(&i.conn).is_none() {
            // Convert a pre-1.1 password: same data key, now wrapped, plus a recovery key.
            let code = new_recovery_code();
            let v = make_vault(&key, &password, &code, None)?;
            vault_put(&i.conn, &v)?;
            i.conn
                .execute("DELETE FROM settings WHERE key IN ('enc_salt','enc_kdf','enc_check')", [])
                .map_err(err)?;
            recovery = Some(code);
        }
        i.forget_key();
        i.key = Some(key);
        Ok(UnlockResult { recovery })
    })
}

#[tauri::command]
fn lock(state: State<AppState>) -> Res<()> {
    with(&state, |i| {
        i.forget_key();
        Ok(())
    })
}

/// Set the master password for the first time. Nothing is encrypted until
/// you encrypt a folder. Returns the recovery key to write down.
#[tauri::command]
fn vault_create(state: State<AppState>, password: String) -> Res<String> {
    with(&state, |i| {
        if enc_enabled(&i.conn) {
            return Err("A master password is already set".into());
        }
        check_new_password(&password)?;
        let mut data = [0u8; 32];
        OsRng.fill_bytes(&mut data);
        let code = new_recovery_code();
        let v = make_vault(&data, &password, &code, None)?;
        vault_put(&i.conn, &v)?;
        i.forget_key();
        i.key = Some(data);
        Ok(code)
    })
}

#[tauri::command]
fn vault_change(state: State<AppState>, old_password: String, new_password: String) -> Res<()> {
    with(&state, |i| {
        let key = guarded_verify(&i.conn, &old_password)?;
        check_new_password(&new_password)?;
        let old = vault_get(&i.conn).ok_or("No master password is set")?;
        let (salt, sb) = salt_b64();
        let mut pk = derive_key(&new_password, &sb, KDF_DEFAULT)?;
        let v = Vault { salt, kdf: KDF_DEFAULT.into(), wrap: wrap_key(&pk, &key)?, ..old };
        pk.zeroize();
        vault_put(&i.conn, &v)?;
        i.forget_key();
        i.key = Some(key);
        Ok(())
    })
}

/// Forgot the master password: the recovery key opens the vault, and you
/// choose a new password.
#[tauri::command]
fn vault_recover(state: State<AppState>, code: String, new_password: String) -> Res<()> {
    with(&state, |i| {
        let old = vault_get(&i.conn).ok_or("No master password is set")?;
        check_new_password(&new_password)?;
        let rsalt = B64.decode(&old.rsalt).map_err(err)?;
        let mut rk = derive_key(&norm_code(&code), &rsalt, &old.kdf)?;
        let res = unwrap_key(&rk, &old.rwrap);
        rk.zeroize();
        let key = match res {
            Ok(k) if vault_check(&old, &k) => k,
            _ => return Err("That recovery key doesn't match.".into()),
        };
        let (salt, sb) = salt_b64();
        let mut pk = derive_key(&new_password, &sb, KDF_DEFAULT)?;
        let v = Vault { salt, kdf: KDF_DEFAULT.into(), wrap: wrap_key(&pk, &key)?, ..old };
        pk.zeroize();
        vault_put(&i.conn, &v)?;
        let _ = i.conn.execute("DELETE FROM settings WHERE key IN ('enc_fails','enc_lock_until','enc_last_fail')", []);
        i.forget_key();
        i.key = Some(key);
        Ok(())
    })
}

/// A new recovery key (the old one stops working).
#[tauri::command]
fn vault_new_recovery(state: State<AppState>, password: String) -> Res<String> {
    with(&state, |i| {
        let key = guarded_verify(&i.conn, &password)?;
        let old = vault_get(&i.conn).ok_or("No master password is set")?;
        let code = new_recovery_code();
        let (rsalt, rb) = salt_b64();
        let mut rk = derive_key(&norm_code(&code), &rb, KDF_DEFAULT)?;
        let v = Vault { rsalt, rwrap: wrap_key(&rk, &key)?, ..old };
        rk.zeroize();
        vault_put(&i.conn, &v)?;
        Ok(code)
    })
}

/// Remove the master password: every encrypted folder is decrypted first.
#[tauri::command]
fn vault_remove(state: State<AppState>, password: String) -> Res<()> {
    with(&state, |i| {
        let key = guarded_verify(&i.conn, &password)?;
        let tops: Vec<i64> = {
            let mut st = i
                .conn
                .prepare("SELECT id FROM items a WHERE enc=1 AND (parent_id IS NULL OR NOT EXISTS (SELECT 1 FROM items b WHERE b.id=a.parent_id AND b.enc=1))")
                .map_err(err)?;
            let rows = st.query_map([], |r| r.get(0)).map_err(err)?;
            rows.collect::<rusqlite::Result<Vec<i64>>>().map_err(err)?
        };
        for t in tops {
            convert_subtree(&mut i.conn, t, &key, false)?;
        }
        i.conn
            .execute("DELETE FROM settings WHERE key IN ('enc_salt','enc_kdf','enc_check','enc_migrate_pending','vault_conflict')", [])
            .map_err(err)?;
        put_setting(&i.conn, "vault", "")?;
        put_setting(&i.conn, "vault_dirty", "1")?;
        i.forget_key();
        Ok(())
    })
}

/// Encrypt or decrypt an item and everything inside it.
fn convert_subtree(conn: &mut Connection, id: i64, key: &Key, to_enc: bool) -> Res<()> {
    let ids = descendants(conn, id)?;
    let from = Crypt { key: Some(*key), on: false };
    let to = Crypt { key: Some(*key), on: to_enc };
    let tx = conn.transaction().map_err(err)?;
    for d in ids {
        let (title, content): (String, String) =
            tx.query_row("SELECT title, content FROM items WHERE id=?1", params![d], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        let t = to.seal(&from.open(title)?)?;
        let c = to.seal(&from.open(content)?)?;
        tx.execute("UPDATE items SET title=?1, content=?2, enc=?3 WHERE id=?4", params![t, c, to_enc as i64, d]).map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(())
}

#[tauri::command]
fn encrypt_item(state: State<AppState>, id: i64) -> Res<()> {
    with(&state, |i| {
        if !enc_enabled(&i.conn) {
            return Err("NEED_VAULT".into());
        }
        let key = i.key.ok_or("LOCKED")?;
        if share_of(&i.conn, id).is_some() {
            return Err("Something shared with you can't be encrypted.".into());
        }
        if get_setting(&i.conn, "shared_uids")
            .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
            .map(|v| v.contains(&get_item(&i.conn, id).map(|x| x.uid).unwrap_or_default()))
            .unwrap_or(false)
        {
            return Err("Stop sharing this first: encrypted folders can't be shared.".into());
        }
        if item_enc(&i.conn, id) {
            return Ok(());
        }
        convert_subtree(&mut i.conn, id, &key, true)
    })
}

#[tauri::command]
fn decrypt_item(state: State<AppState>, id: i64) -> Res<()> {
    with(&state, |i| {
        let key = i.key.ok_or("LOCKED")?;
        let it = get_item(&i.conn, id)?;
        if !it.enc {
            return Ok(());
        }
        if enc_of(&i.conn, it.parent_id) {
            return Err("This is inside an encrypted folder. Remove encryption from that folder instead.".into());
        }
        convert_subtree(&mut i.conn, id, &key, false)
    })
}

/// After converting a pre-1.1 password: everything was encrypted. The
/// folders and notes NOT in `keep` become normal (readable on the server).
#[tauri::command]
fn finish_migration(state: State<AppState>, keep: Vec<i64>) -> Res<()> {
    with(&state, |i| {
        let key = i.key.ok_or("LOCKED")?;
        let keep: HashSet<i64> = keep.into_iter().collect();
        let tops: Vec<i64> = children_ids(&i.conn, None)?;
        for t in tops {
            if !keep.contains(&t) && item_enc(&i.conn, t) {
                convert_subtree(&mut i.conn, t, &key, false)?;
            }
        }
        i.conn.execute("DELETE FROM settings WHERE key='enc_migrate_pending'", []).map_err(err)?;
        Ok(())
    })
}

fn check_new_password(p: &str) -> Res<()> {
    if p.chars().count() < MIN_PASSWORD {
        return Err(format!("Use at least {MIN_PASSWORD} characters"));
    }
    let s = strength_of(p);
    if !s.ok {
        let why = s.warning.map(|w| format!(" {w}")).unwrap_or_default();
        return Err(format!("That password is too easy to guess.{why} Try 4 or 5 random words."));
    }
    Ok(())
}

// ---------------------------------------------------------------- export / import

fn safe_name(title: &str) -> String {
    let mut s: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    s = s.trim().trim_end_matches(['.', ' ']).trim_start_matches('.').to_string();
    if s.is_empty() {
        s = "Untitled".into();
    }
    let upper = s.to_uppercase();
    let stem = upper.split('.').next().unwrap_or("").trim();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if reserved.contains(&stem) {
        s = format!("_{s}");
    }
    s.chars().take(120).collect()
}

fn unique_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{name}{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{name} ({n}){ext}"));
        n += 1;
    }
    p
}

fn split_note_name(title: &str) -> (String, String) {
    let name = safe_name(title);
    let lower = name.to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".txt") {
        let dot = name.rfind('.').unwrap();
        if dot > 0 {
            return (name[..dot].to_string(), name[dot..].to_string());
        }
    }
    (name, ".md".to_string())
}

fn export_children(i: &Inner, c: &Crypt, parent: Option<i64>, dir: &Path, count: &mut usize) -> Res<()> {
    for id in children_ids(&i.conn, parent)? {
        let it = c.item(get_item(&i.conn, id)?)?;
        if it.trashed {
            continue;
        }
        if it.kind == "folder" {
            let p = unique_path(dir, &safe_name(&it.title), "");
            fs::create_dir_all(&p).map_err(err)?;
            export_children(i, c, Some(it.id), &p, count)?;
        } else {
            let content = note_text(i, it.id)?;
            let (stem, ext) = split_note_name(&it.title);
            let p = unique_path(dir, &stem, &ext);
            fs::write(&p, content).map_err(err)?;
            *count += 1;
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct ExportResult {
    path: String,
    notes: usize,
}

fn export_to(i: &Inner, dir: &Path, root_id: Option<i64>) -> Res<ExportResult> {
    let c = i.crypt();
    c.ready()?;
    let label = match root_id {
        Some(r) => safe_name(&c.item(get_item(&i.conn, r)?)?.title),
        None => format!("Atomic Notepad export {}", chrono::Local::now().format("%Y-%m-%d %H-%M")),
    };
    let target = unique_path(dir, &label, "");
    fs::create_dir_all(&target).map_err(err)?;
    let mut count = 0;
    if let Some(r) = root_id {
        if get_item(&i.conn, r)?.kind != "folder" {
            return Err("Choose a folder to export".into());
        }
    }
    export_children(i, &c, root_id, &target, &mut count)?;
    Ok(ExportResult { path: target.to_string_lossy().to_string(), notes: count })
}

#[derive(Deserialize)]
struct ImportEntry {
    path: String,
    content: String,
}

const TEXT_EXTS: &[&str] = &[
    "txt", "md", "markdown", "text", "log", "csv", "json", "ini", "cfg", "conf", "yaml", "yml",
    "xml", "html", "htm", "css", "js", "ts", "py", "rs", "sh", "bat", "ps1", "c", "h", "cpp",
    "java", "toml", "srt", "nfo", "rtf",
];

fn strip_note_ext(name: &str) -> String {
    let lower = name.to_lowercase();
    for e in [".md", ".txt", ".markdown", ".text"] {
        if lower.ends_with(e) && name.len() > e.len() {
            return name[..name.len() - e.len()].to_string();
        }
    }
    name.to_string()
}

fn import_entries_into(i: &mut Inner, parent: Option<i64>, entries: Vec<ImportEntry>) -> Res<usize> {
    check_parent(&i.conn, parent)?;
    if let Some(p) = parent {
        need_edit(&i.conn, p)?;
    }
    let c = i.crypt_for(parent);
    c.ready()?;
    let tx = i.conn.transaction().map_err(err)?;
    let mut folders: HashMap<String, i64> = HashMap::new();
    let mut count = 0;
    for e in entries.into_iter().take(50_000) {
        let norm = e.path.replace('\\', "/");
        let parts: Vec<&str> = norm.split('/').filter(|p| !p.is_empty() && *p != "." && *p != "..").collect();
        if parts.is_empty() || parts.len() > 40 {
            continue;
        }
        let mut cur = parent;
        let mut acc = String::new();
        for seg in &parts[..parts.len() - 1] {
            acc.push('/');
            acc.push_str(seg);
            cur = Some(match folders.get(&acc) {
                Some(id) => *id,
                None => {
                    let s = next_sort(&tx, cur);
                    let name: String = seg.chars().take(500).collect();
                    let id = insert_item(&tx, cur, "folder", &c.seal(&name)?, "", false, s)?;
                    folders.insert(acc.clone(), id);
                    id
                }
            });
        }
        let title: String = strip_note_ext(parts[parts.len() - 1]).chars().take(500).collect();
        let s = next_sort(&tx, cur);
        insert_item(&tx, cur, "note", &c.seal(&title)?, &c.seal(&e.content)?, false, s)?;
        count += 1;
    }
    if let Some(p) = parent {
        tx.execute("UPDATE items SET expanded=1 WHERE id=?1", params![p]).map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(count)
}

fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|b| *b == 0)
}

fn gather_files(base: &Path, rel: &str, out: &mut Vec<ImportEntry>, depth: usize) {
    if depth > 32 || out.len() > 50_000 {
        return;
    }
    let Ok(rd) = fs::read_dir(base) else { return };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        // Don't follow links/junctions out of the chosen folder.
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let p = e.path();
        let r = format!("{rel}/{name}");
        if ft.is_dir() {
            gather_files(&p, &r, out, depth + 1);
        } else if ft.is_file() {
            add_file(&p, &r, out);
        }
    }
}

fn read_text(p: &Path) -> Res<String> {
    let meta = fs::metadata(p).map_err(err)?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err("That file is too large (over 20 MB)".into());
    }
    let bytes = fs::read(p).map_err(err)?;
    if looks_binary(&bytes) {
        return Err("That doesn't look like a text file".into());
    }
    let s = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    Ok(s.strip_prefix('\u{feff}').map(|x| x.to_string()).unwrap_or(s))
}

fn add_file(p: &Path, rel: &str, out: &mut Vec<ImportEntry>) {
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();
    if !ext.is_empty() && !TEXT_EXTS.contains(&ext.as_str()) {
        return;
    }
    if let Ok(content) = read_text(p) {
        out.push(ImportEntry { path: rel.to_string(), content });
    }
}

#[tauri::command]
fn import_texts(state: State<AppState>, parent_id: Option<i64>, entries: Vec<ImportEntry>) -> Res<usize> {
    let entries = entries
        .into_iter()
        .filter(|e| e.content.len() as u64 <= MAX_IMPORT_BYTES)
        .map(|e| ImportEntry { path: e.path, content: e.content.replace("\r\n", "\n") })
        .collect();
    with(&state, |i| import_entries_into(i, parent_id, entries))
}

// ---------------------------------------------------------------- file dialogs (run here, not in the page)

fn picked_path(fp: tauri_plugin_dialog::FilePath) -> Res<PathBuf> {
    fp.into_path().map_err(err)
}

#[tauri::command]
async fn open_file_as_note(window: tauri::Window, state: State<'_, AppState>, parent_id: Option<i64>) -> Res<Option<Item>> {
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Open a text file as a new note")
        .add_filter("Text files", TEXT_EXTS)
        .add_filter("All files", &["*"])
        .blocking_pick_file();
    let Some(fp) = picked else { return Ok(None) };
    let path = picked_path(fp)?;
    let content = read_text(&path)?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let title: String = strip_note_ext(&name).chars().take(500).collect();
    with(&state, |i| {
        check_parent(&i.conn, parent_id)?;
        create_note_with(i, parent_id, if title.is_empty() { "Untitled" } else { &title }, &content, false)
    })
    .map(Some)
}

#[tauri::command]
async fn save_note_as_file(window: tauri::Window, state: State<'_, AppState>, id: i64) -> Res<Option<String>> {
    let (title, content) = with(&state, |i| {
        let c = i.crypt();
        let it = c.item(get_item(&i.conn, id)?)?;
        Ok((it.title, note_text(i, id)?))
    })?;
    let (stem, ext) = split_note_name(&title);
    let ext = if ext == ".md" && !title.to_lowercase().ends_with(".md") { ".txt".to_string() } else { ext };
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Save note as a file")
        .set_file_name(format!("{stem}{ext}"))
        .add_filter("Text files", &["txt", "md"])
        .add_filter("All files", &["*"])
        .blocking_save_file();
    let Some(fp) = picked else { return Ok(None) };
    let path = picked_path(fp)?;
    let out = if cfg!(windows) { content.replace('\n', "\r\n") } else { content };
    fs::write(&path, out).map_err(err)?;
    Ok(path.file_name().map(|n| n.to_string_lossy().to_string()))
}

#[tauri::command]
async fn import_dialog(window: tauri::Window, state: State<'_, AppState>, parent_id: Option<i64>, folder: bool) -> Res<Option<usize>> {
    let mut entries = Vec::new();
    if folder {
        let Some(fp) = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Import a folder of notes")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        let p = picked_path(fp)?;
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Imported".into());
        gather_files(&p, &name, &mut entries, 0);
    } else {
        let Some(fps) = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Import text files")
            .add_filter("Text files", TEXT_EXTS)
            .add_filter("All files", &["*"])
            .blocking_pick_files()
        else {
            return Ok(None);
        };
        for fp in fps {
            let p = picked_path(fp)?;
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if p.is_file() {
                add_file(&p, &name, &mut entries);
            }
        }
    }
    with(&state, |i| import_entries_into(i, parent_id, entries)).map(Some)
}

#[tauri::command]
async fn export_dialog(window: tauri::Window, state: State<'_, AppState>, root_id: Option<i64>) -> Res<Option<ExportResult>> {
    let Some(fp) = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose where to export")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let dir = picked_path(fp)?;
    let r = with(&state, |i| export_to(i, &dir, root_id))?;
    if let Ok(mut le) = state.last_export.lock() {
        *le = Some(PathBuf::from(&r.path));
    }
    Ok(Some(r))
}

#[tauri::command]
fn reveal_last_export(app: tauri::AppHandle, state: State<AppState>) -> Res<()> {
    let p = state.last_export.lock().ok().and_then(|g| g.clone()).ok_or("nothing exported yet")?;
    app.opener().reveal_item_in_dir(p).map_err(err)
}

#[tauri::command]
fn reveal_db(app: tauri::AppHandle, state: State<AppState>) -> Res<()> {
    let p = with(&state, |i| Ok(i.db_path.clone()))?;
    app.opener().reveal_item_in_dir(p).map_err(err)
}

#[tauri::command]
fn open_link(app: tauri::AppHandle, url: String) -> Res<()> {
    let lower = url.to_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")) {
        return Err("Only web and email links can be opened".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(err)
}

// ---------------------------------------------------------------- .an files
//
// Layout:  "ATOMICNOTES" | version (1 byte) | flags (1 byte, bit 0 = encrypted)
//   plain:      deflate(JSON payload)
//   encrypted:  salt (16) | kdf length (1) | kdf text | nonce (12) |
//               AES-256-GCM(deflate(JSON payload)), with the whole header as
//               associated data so it can't be altered either.

const AN_MAGIC: &[u8] = b"ATOMICNOTES";
const AN_VERSION: u8 = 1;
const AN_MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
const AN_MAX_JSON: u64 = 1024 * 1024 * 1024;
const AN_MAX_ITEMS: usize = 2_000_000;

fn default_view() -> String {
    "edit".into()
}

#[derive(Serialize, Deserialize)]
struct AnItem {
    id: i64,
    parent: Option<i64>,
    kind: String,
    title: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    sort: f64,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    expanded: bool,
    #[serde(default = "default_view")]
    view: String,
    #[serde(default)]
    created: i64,
    #[serde(default)]
    updated: i64,
}

#[derive(Serialize, Deserialize)]
struct AnPayload {
    format: String,
    version: u32,
    kind: String,
    name: String,
    exported: i64,
    items: Vec<AnItem>,
}

#[derive(Serialize)]
struct AnInfo {
    file_name: String,
    encrypted: bool,
    kind: Option<String>,
    name: Option<String>,
    notes: Option<usize>,
    folders: Option<usize>,
    exported: Option<i64>,
}

fn an_encode(payload: &AnPayload, password: Option<&str>) -> Res<Vec<u8>> {
    let json = serde_json::to_vec(payload).map_err(err)?;
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&json).map_err(err)?;
    let comp = enc.finish().map_err(err)?;
    let mut out = AN_MAGIC.to_vec();
    out.push(AN_VERSION);
    match password {
        None => {
            out.push(0);
            out.extend_from_slice(&comp);
        }
        Some(pw) => {
            out.push(1);
            let (_, salt) = new_salt();
            out.extend_from_slice(&salt);
            out.push(KDF_DEFAULT.len() as u8);
            out.extend_from_slice(KDF_DEFAULT.as_bytes());
            let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
            out.extend_from_slice(&nonce);
            let mut key = derive_key(pw, &salt, KDF_DEFAULT)?;
            let cipher = Aes256Gcm::new_from_slice(&key).map_err(err)?;
            key.zeroize();
            let ct = cipher
                .encrypt(&nonce, Payload { msg: &comp, aad: &out })
                .map_err(|_| "encryption failed")?;
            out.extend_from_slice(&ct);
        }
    }
    Ok(out)
}

fn not_an() -> String {
    "That isn't an Atomic Notes (.an) file, or it's damaged.".into()
}

fn an_is_encrypted(bytes: &[u8]) -> Res<bool> {
    let h = AN_MAGIC.len();
    if bytes.len() < h + 2 || &bytes[..h] != AN_MAGIC {
        return Err(not_an());
    }
    if bytes[h] > AN_VERSION {
        return Err("This .an file was made by a newer version of Atomic Notepad. Please update the app.".into());
    }
    Ok(bytes[h + 1] & 1 == 1)
}

fn an_decode(bytes: &[u8], password: Option<&str>) -> Res<AnPayload> {
    let h = AN_MAGIC.len();
    let encrypted = an_is_encrypted(bytes)?;
    let comp: Vec<u8> = if encrypted {
        let pw = password.filter(|p| !p.is_empty()).ok_or("NEEDS_PASSWORD")?;
        let mut pos = h + 2;
        let salt = bytes.get(pos..pos + 16).ok_or_else(not_an)?;
        pos += 16;
        let kdf_len = *bytes.get(pos).ok_or_else(not_an)? as usize;
        pos += 1;
        let kdf = std::str::from_utf8(bytes.get(pos..pos + kdf_len).ok_or_else(not_an)?).map_err(|_| not_an())?;
        pos += kdf_len;
        // Refuse absurd cost settings in a crafted file (memory exhaustion).
        let (m, t, p) = parse_kdf(kdf);
        if m > 1_048_576 || t > 20 || p > 8 {
            return Err(not_an());
        }
        let nonce = bytes.get(pos..pos + 12).ok_or_else(not_an)?;
        pos += 12;
        let header = &bytes[..pos];
        let mut key = derive_key(pw, salt, kdf)?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(err)?;
        key.zeroize();
        cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: &bytes[pos..], aad: header })
            .map_err(|_| "Wrong password for this file (or the file is damaged).".to_string())?
    } else {
        bytes[h + 2..].to_vec()
    };
    // Decompress with a hard cap so a crafted file can't fill memory.
    let mut json = Vec::new();
    flate2::read::DeflateDecoder::new(&comp[..])
        .take(AN_MAX_JSON + 1)
        .read_to_end(&mut json)
        .map_err(|_| not_an())?;
    if json.len() as u64 > AN_MAX_JSON {
        return Err("That .an file is too large to import.".into());
    }
    let p: AnPayload = serde_json::from_slice(&json).map_err(|_| not_an())?;
    if p.format != "atomic-notes" || p.items.len() > AN_MAX_ITEMS {
        return Err(not_an());
    }
    Ok(p)
}

fn an_info(file_name: &str, bytes: &[u8]) -> Res<AnInfo> {
    let encrypted = an_is_encrypted(bytes)?;
    if encrypted {
        return Ok(AnInfo {
            file_name: file_name.into(),
            encrypted,
            kind: None,
            name: None,
            notes: None,
            folders: None,
            exported: None,
        });
    }
    let p = an_decode(bytes, None)?;
    Ok(AnInfo {
        file_name: file_name.into(),
        encrypted,
        notes: Some(p.items.iter().filter(|x| x.kind == "note").count()),
        folders: Some(p.items.iter().filter(|x| x.kind == "folder").count()),
        kind: Some(p.kind),
        name: Some(p.name),
        exported: Some(p.exported),
    })
}

/// Items hidden because they or an ancestor are in the trash.
fn trashed_set(items: &[Item]) -> HashSet<i64> {
    let by_id: HashMap<i64, &Item> = items.iter().map(|x| (x.id, x)).collect();
    let mut out = HashSet::new();
    for it in items {
        let mut cur = Some(it);
        let mut n = 0;
        while let Some(c) = cur {
            n += 1;
            if n > 10_000 {
                break;
            }
            if c.trashed {
                out.insert(it.id);
                break;
            }
            cur = c.parent_id.and_then(|p| by_id.get(&p).copied());
        }
    }
    out
}

fn an_collect(i: &Inner, root: Option<i64>) -> Res<AnPayload> {
    let c = i.crypt();
    c.ready()?;
    let items = all_items(&i.conn)?;
    let hidden = trashed_set(&items);
    let (kind, name, ids): (String, String, Vec<i64>) = match root {
        None => (
            "all".into(),
            "All notes".into(),
            items.iter().filter(|x| !hidden.contains(&x.id)).map(|x| x.id).collect(),
        ),
        Some(r) => {
            let top = c.item(get_item(&i.conn, r)?)?;
            let ids: Vec<i64> = descendants(&i.conn, r)?.into_iter().filter(|x| !hidden.contains(x)).collect();
            (if top.kind == "folder" { "folder" } else { "note" }.into(), top.title, ids)
        }
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let it = c.item(get_item(&i.conn, id)?)?;
        let content = if it.kind == "note" { note_text(i, id)? } else { String::new() };
        out.push(AnItem {
            id: it.id,
            parent: if Some(it.id) == root { None } else { it.parent_id },
            kind: it.kind,
            title: it.title,
            content,
            sort: it.sort,
            pinned: it.pinned,
            expanded: it.expanded,
            view: it.view,
            created: it.created,
            updated: it.updated,
        });
    }
    Ok(AnPayload {
        format: "atomic-notes".into(),
        version: 1,
        kind,
        name,
        exported: now_ms(),
        items: out,
    })
}

#[derive(Serialize)]
struct AnImportResult {
    notes: usize,
    folders: usize,
}

fn an_import_payload(i: &mut Inner, parent: Option<i64>, p: AnPayload) -> Res<AnImportResult> {
    check_parent(&i.conn, parent)?;
    if let Some(pp) = parent {
        need_edit(&i.conn, pp)?;
    }
    let c = i.crypt_for(parent);
    c.ready()?;
    let folder_ids: HashSet<i64> = p.items.iter().filter(|x| x.kind == "folder").map(|x| x.id).collect();
    // Group by parent; anything whose parent isn't a folder in the file goes to the top.
    let mut kids: HashMap<Option<i64>, Vec<&AnItem>> = HashMap::new();
    for it in &p.items {
        if it.kind != "note" && it.kind != "folder" {
            continue;
        }
        let par = it.parent.filter(|x| folder_ids.contains(x) && *x != it.id);
        kids.entry(par).or_default().push(it);
    }
    for v in kids.values_mut() {
        v.sort_by(|a, b| a.sort.partial_cmp(&b.sort).unwrap_or(std::cmp::Ordering::Equal).then(a.id.cmp(&b.id)));
    }
    let tx = i.conn.transaction().map_err(err)?;
    let base = next_sort(&tx, parent);
    let mut done: HashSet<i64> = HashSet::new();
    let mut queue: Vec<(Option<i64>, Option<i64>)> = vec![(None, parent)]; // (id in file, new parent)
    let (mut notes, mut folders) = (0, 0);
    while let Some((old_par, new_par)) = queue.pop() {
        let Some(list) = kids.get(&old_par) else { continue };
        for (n, it) in list.iter().enumerate() {
            if !done.insert(it.id) {
                continue; // cycle or duplicate id
            }
            let sort = if old_par.is_none() { base + n as f64 } else { n as f64 };
            let title: String = it.title.chars().take(500).collect();
            let title = if title.trim().is_empty() { "Untitled".to_string() } else { title };
            let content = if it.kind == "note" { c.seal(&it.content)? } else { String::new() };
            let nid = insert_item(&tx, new_par, &it.kind, &c.seal(&title)?, &content, false, sort)?;
            let view = if it.view == "preview" { "preview" } else { "edit" };
            let t = now_ms();
            tx.execute(
                "UPDATE items SET pinned=?1, expanded=?2, view=?3, created=?4, updated=?5 WHERE id=?6",
                params![
                    it.pinned as i64,
                    it.expanded as i64,
                    view,
                    if it.created > 0 { it.created } else { t },
                    if it.updated > 0 { it.updated } else { t },
                    nid
                ],
            )
            .map_err(err)?;
            if it.kind == "folder" {
                folders += 1;
                queue.push((Some(it.id), Some(nid)));
            } else {
                notes += 1;
            }
        }
    }
    if let Some(pp) = parent {
        tx.execute("UPDATE items SET expanded=1 WHERE id=?1", params![pp]).map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(AnImportResult { notes, folders })
}

fn stage_an(state: &AppState, file_name: String, bytes: Vec<u8>) -> Res<AnInfo> {
    let info = an_info(&file_name, &bytes)?;
    if let Ok(mut p) = state.pending_an.lock() {
        *p = Some((file_name, bytes));
    }
    Ok(info)
}

fn read_an_file(path: &Path) -> Res<(String, Vec<u8>)> {
    let meta = fs::metadata(path).map_err(err)?;
    if meta.len() > AN_MAX_FILE {
        return Err("That .an file is too large to import.".into());
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Ok((name, fs::read(path).map_err(err)?))
}

fn an_arg(args: &[String]) -> Option<PathBuf> {
    args.iter()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| p.extension().map(|e| e.eq_ignore_ascii_case("an")).unwrap_or(false) && p.is_file())
}

#[tauri::command]
async fn an_pick(window: tauri::Window, state: State<'_, AppState>) -> Res<Option<AnInfo>> {
    let Some(fp) = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Import an Atomic Notes file")
        .add_filter("Atomic Notes", &["an"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let (name, bytes) = read_an_file(&picked_path(fp)?)?;
    stage_an(&state, name, bytes).map(Some)
}

/// A .an file dropped on the window (sent as raw bytes, name in a header).
#[tauri::command]
fn an_stage_bytes(request: tauri::ipc::Request<'_>, state: State<AppState>) -> Res<AnInfo> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(not_an());
    };
    if bytes.len() as u64 > AN_MAX_FILE {
        return Err("That .an file is too large to import.".into());
    }
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(200).collect::<String>())
        .unwrap_or_else(|| "file.an".into());
    stage_an(&state, name, bytes.clone())
}

#[tauri::command]
fn an_pending(state: State<AppState>) -> Res<Option<AnInfo>> {
    let guard = state.pending_an.lock().map_err(|_| "state poisoned")?;
    match guard.as_ref() {
        Some((name, bytes)) => an_info(name, bytes).map(Some),
        None => Ok(None),
    }
}

#[tauri::command]
fn an_cancel(state: State<AppState>) {
    if let Ok(mut p) = state.pending_an.lock() {
        *p = None;
    }
}

#[tauri::command]
fn an_import(state: State<AppState>, password: Option<String>, parent_id: Option<i64>) -> Res<AnImportResult> {
    let bytes = {
        let guard = state.pending_an.lock().map_err(|_| "state poisoned")?;
        guard.as_ref().map(|(_, b)| b.clone()).ok_or("Nothing to import")?
    };
    let payload = an_decode(&bytes, password.as_deref())?;
    let res = with(&state, |i| an_import_payload(i, parent_id, payload))?;
    if let Ok(mut p) = state.pending_an.lock() {
        *p = None;
    }
    Ok(res)
}

#[tauri::command]
async fn an_export(
    window: tauri::Window,
    state: State<'_, AppState>,
    root_id: Option<i64>,
    password: Option<String>,
) -> Res<Option<String>> {
    let password = password.filter(|p| !p.is_empty());
    if let Some(pw) = &password {
        check_new_password(pw)?;
    }
    let payload = with(&state, |i| an_collect(i, root_id))?;
    let suggested = format!("{}.an", safe_name(&payload.name));
    let Some(fp) = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Save Atomic Notes file")
        .set_file_name(suggested)
        .add_filter("Atomic Notes", &["an"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let mut path = picked_path(fp)?;
    if !path.extension().map(|e| e.eq_ignore_ascii_case("an")).unwrap_or(false) {
        path.set_extension("an");
    }
    let bytes = an_encode(&payload, password.as_deref())?;
    let tmp = path.with_extension("an.partial");
    fs::write(&tmp, &bytes).map_err(err)?;
    fs::rename(&tmp, &path).map_err(err)?;
    Ok(path.file_name().map(|n| n.to_string_lossy().to_string()))
}

// ---------------------------------------------------------------- database & backups

#[derive(Serialize)]
struct DbInfo {
    db_path: String,
    backups_dir: String,
    size_bytes: u64,
    notes: i64,
    folders: i64,
}

#[tauri::command]
fn db_info(state: State<AppState>) -> Res<DbInfo> {
    with(&state, |i| {
        let notes = i
            .conn
            .query_row("SELECT COUNT(*) FROM items WHERE kind='note'", [], |r| r.get(0))
            .unwrap_or(0);
        let folders = i
            .conn
            .query_row("SELECT COUNT(*) FROM items WHERE kind='folder'", [], |r| r.get(0))
            .unwrap_or(0);
        Ok(DbInfo {
            db_path: i.db_path.to_string_lossy().to_string(),
            backups_dir: backups_dir(&i.db_path).to_string_lossy().to_string(),
            size_bytes: fs::metadata(&i.db_path).map(|m| m.len()).unwrap_or(0),
            notes,
            folders,
        })
    })
}

#[derive(Serialize)]
struct BackupInfo {
    name: String,
    size_bytes: u64,
    modified: i64,
}

#[tauri::command]
fn list_backups(state: State<AppState>) -> Res<Vec<BackupInfo>> {
    with(&state, |i| {
        let mut v: Vec<BackupInfo> = list_backup_files(&i.db_path)
            .iter()
            .map(|p| {
                let m = fs::metadata(p).ok();
                BackupInfo {
                    name: p.file_name().unwrap().to_string_lossy().to_string(),
                    size_bytes: m.as_ref().map(|m| m.len()).unwrap_or(0),
                    modified: backup_time(p),
                }
            })
            .collect();
        v.reverse();
        Ok(v)
    })
}

#[tauri::command]
fn backup_now(state: State<AppState>) -> Res<String> {
    with(&state, do_backup)
}

// ---------------------------------------------------------------- GoBack

const GOBACK_KEEP: usize = 5;
const GOBACK_EVERY_WORDS: i64 = 500;
const GOBACK_BIG_DELETE: usize = 50;

fn goback_dir(db_path: &Path) -> PathBuf {
    db_path.parent().map(|p| p.join("goback")).unwrap_or_else(|| PathBuf::from("goback"))
}

/// Roughly how many words were removed and added between two versions:
/// trims the common start and end, then counts words in what's left.
fn changed_words(old: &str, new: &str) -> (usize, usize) {
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p] == b[p] {
        p += 1;
    }
    let mut s = 0;
    while s < a.len() - p && s < b.len() - p && a[a.len() - 1 - s] == b[b.len() - 1 - s] {
        s += 1;
    }
    let wc = |v: &[char]| v.iter().collect::<String>().split_whitespace().count();
    (wc(&a[p..a.len() - s]), wc(&b[p..b.len() - s]))
}

fn list_checkpoints(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("cp_") && n.ends_with(".db"))
                        .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// (time in ms, reason) from a checkpoint file name: cp_<ms>_<reason>.db
fn checkpoint_meta(p: &Path) -> (i64, String) {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut parts = stem.splitn(3, '_');
    parts.next();
    let time = parts.next().and_then(|t| t.parse().ok()).unwrap_or(0);
    (time, parts.next().unwrap_or("").to_string())
}

/// Snapshot every note and folder. Encrypted notes stay encrypted in the
/// snapshot. `min_gap_ms` skips it if the newest snapshot of the same kind
/// is that recent. Keeps the newest GOBACK_KEEP.
fn checkpoint(conn: &Connection, dir: &Path, reason: &str, min_gap_ms: Option<i64>) -> Res<()> {
    let now = now_ms();
    if let Some(gap) = min_gap_ms {
        if let Some(last) = list_checkpoints(dir).last() {
            let (t, r) = checkpoint_meta(last);
            if r == reason && now - t < gap {
                return Ok(());
            }
        }
    }
    fs::create_dir_all(dir).map_err(err)?;
    let target = dir.join(format!("cp_{now:013}_{reason}.db"));
    if target.exists() {
        return Ok(());
    }
    conn.execute("VACUUM INTO ?1", params![target.to_string_lossy()]).map_err(err)?;
    let all = list_checkpoints(dir);
    if all.len() > GOBACK_KEEP {
        for old in &all[..all.len() - GOBACK_KEEP] {
            let _ = fs::remove_file(old);
        }
    }
    Ok(())
}

fn checkpoint_path(dir: &Path, name: &str) -> Res<PathBuf> {
    let ok = name.starts_with("cp_")
        && name.ends_with(".db")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
        && !name.contains("..");
    let p = dir.join(name);
    if !ok || !p.is_file() {
        return Err("That checkpoint is gone (only the last 5 are kept).".into());
    }
    Ok(p)
}

/// Open a snapshot read-only, making sure it can be read with the key in use
/// now. Returns the connection and a Crypt for reading it.
fn open_checkpoint(i: &Inner, name: &str) -> Res<(Connection, Crypt)> {
    let c = Connection::open_with_flags(checkpoint_path(&goback_dir(&i.db_path), name)?, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(err)?;
    // Encrypted items in it open with the current key (locked ones show as locked).
    Ok((c, Crypt { key: i.key, on: false }))
}

#[derive(Serialize)]
struct CheckpointInfo {
    name: String,
    time: i64,
    reason: String,
    notes: i64,
    words: i64,
}

#[tauri::command]
fn goback_list(state: State<AppState>) -> Res<Vec<CheckpointInfo>> {
    with(&state, |i| {
        let mut v = Vec::new();
        for p in list_checkpoints(&goback_dir(&i.db_path)) {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let (time, reason) = checkpoint_meta(&p);
            let Ok((c, cr)) = open_checkpoint(i, &name) else { continue };
            let contents: Vec<String> = c
                .prepare("SELECT content FROM items WHERE kind='note' AND trashed=0")
                .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0))?.collect())
                .unwrap_or_default();
            let words = contents.into_iter().map(|t| cr.open(t).map(|t| t.split_whitespace().count() as i64).unwrap_or(0)).sum();
            let _ = &cr;
            let notes = c
                .query_row("SELECT COUNT(*) FROM items WHERE kind='note' AND trashed=0", [], |r| r.get(0))
                .unwrap_or(0);
            v.push(CheckpointInfo { name, time, reason, notes, words });
        }
        v.reverse();
        Ok(v)
    })
}

#[tauri::command]
fn goback_tree(state: State<AppState>, checkpoint: String) -> Res<Vec<Item>> {
    with(&state, |i| {
        let (c, cr) = open_checkpoint(i, &checkpoint)?;
        all_items(&c)?.into_iter().map(|it| cr.item(it)).collect()
    })
}

#[derive(Serialize)]
struct CheckpointNote {
    content: String,
    updated: i64,
}

#[tauri::command]
fn goback_note(state: State<AppState>, checkpoint: String, id: i64) -> Res<CheckpointNote> {
    with(&state, |i| {
        let (c, cr) = open_checkpoint(i, &checkpoint)?;
        let (content, updated): (String, i64) = c
            .query_row("SELECT content, updated FROM items WHERE id=?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|_| "That note isn't in this checkpoint.".to_string())?;
        Ok(CheckpointNote { content: cr.open(content)?, updated })
    })
}

#[derive(Serialize)]
struct RestoredNote {
    id: i64,
    same: bool,
    copy: bool,
}

/// Bring one note back from a checkpoint. If it still exists and is
/// different, the old version comes back as a copy next to it.
#[tauri::command]
fn goback_restore_note(state: State<AppState>, checkpoint: String, id: i64) -> Res<RestoredNote> {
    with(&state, |i| {
        let (time, _) = checkpoint_meta(&goback_dir(&i.db_path).join(&checkpoint));
        let (c, cr) = open_checkpoint(i, &checkpoint)?;
        let old = cr.item(get_item(&c, id)?)?;
        if old.kind != "note" {
            return Err("Choose a note".into());
        }
        let old_text: String = c
            .query_row("SELECT content FROM items WHERE id=?1", params![id], |r| r.get(0))
            .map_err(err)
            .and_then(|t| cr.open(t))?;
        drop(c);
        drop(cr);
        let current = get_item(&i.conn, id).ok();
        let visible = current.as_ref().map(|it| !in_trash(&i.conn, Some(it.id))).unwrap_or(false);
        if visible {
            if note_text(i, id)? == old_text {
                return Ok(RestoredNote { id, same: true, copy: false });
            }
            let when = chrono::DateTime::from_timestamp_millis(time)
                .map(|d| d.with_timezone(&chrono::Local).format("%-I:%M %p").to_string())
                .unwrap_or_default();
            let it = current.unwrap();
            let title = format!("{} (from {when})", old.title);
            let cur = i.crypt_for(it.parent_id);
            cur.ready()?;
            let nid = insert_item(&i.conn, it.parent_id, "note", &cur.seal(&title)?, &cur.seal(&old_text)?, false, it.sort + 0.5)?;
            renumber(&i.conn, it.parent_id)?;
            return Ok(RestoredNote { id: nid, same: false, copy: true });
        }
        // Gone or in the Trash now: put it back where it was (or at the top).
        let parent = old
            .parent_id
            .filter(|p| get_item(&i.conn, *p).map(|x| x.kind == "folder").unwrap_or(false) && !in_trash(&i.conn, Some(*p)));
        let s = next_sort(&i.conn, parent);
        let cur = i.crypt_for(parent);
        cur.ready()?;
        let nid = insert_item(&i.conn, parent, "note", &cur.seal(&old.title)?, &cur.seal(&old_text)?, false, s)?;
        Ok(RestoredNote { id: nid, same: false, copy: false })
    })
}

/// Put every note and folder back the way it was at a checkpoint.
#[tauri::command]
fn goback_restore(state: State<AppState>, checkpoint: String) -> Res<()> {
    with(&state, |i| {
        let dir = goback_dir(&i.db_path);
        let src = checkpoint_path(&dir, &checkpoint)?;
        let _ = crate::checkpoint(&i.conn, &dir, "goback", None); // so you can slide forward again
        let tx = i.conn.transaction().map_err(err)?;
        tx.execute("ATTACH DATABASE ?1 AS bk", params![src.to_string_lossy()]).map_err(err)?;
        let bk_has = |col: &str| -> bool {
            tx.query_row(&format!("SELECT COUNT(*) FROM bk.pragma_table_info('items') WHERE name='{col}'"), [], |r| r.get::<_, i64>(0))
                .map(|n| n > 0)
                .unwrap_or(false)
        };
        let col = |c: &str, d: &str| if bk_has(c) { c.to_string() } else { d.to_string() };
        let sql = format!(
            "DELETE FROM items;
             INSERT INTO items(id,parent_id,kind,title,content,sort,pinned,expanded,auto_title,trashed,trashed_at,created,updated,view,enc,uid,share_id,owner,perm)
               SELECT id,parent_id,kind,title,content,sort,pinned,expanded,auto_title,trashed,trashed_at,created,updated,{},{},{},{},{},{} FROM bk.items;
             -- Synced: this version wins on the server too.
             UPDATE items SET base_rev = -1, dirty = 1 WHERE share_id IS NULL;
             -- Shared-with-me copies come back fresh from the server instead.
             UPDATE items SET dirty = 0 WHERE share_id IS NOT NULL;
             DELETE FROM settings WHERE key = 'sync_shares';
             DELETE FROM pending_deletes WHERE uid IN (SELECT uid FROM items);",
            col("view", "'edit'"),
            col("enc", "(title LIKE 'ENC1:%')"),
            col("uid", "NULL"),
            col("share_id", "NULL"),
            col("owner", "NULL"),
            col("perm", "NULL")
        );
        tx.execute_batch(&sql).map_err(err)?;
        tx.commit().map_err(err)?;
        i.conn.execute("DETACH DATABASE bk", []).map_err(err)?;
        put_setting(&i.conn, "goback_words", "0")?;
        Ok(())
    })
}

#[cfg(test)]
mod goback_tests {
    #[test]
    fn counts_changed_words() {
        assert_eq!(super::changed_words("one two three", "one two three four five"), (0, 2));
        assert_eq!(super::changed_words("a b c d e", "a e"), (3, 0));
        assert_eq!(super::changed_words("same", "same"), (0, 0));
    }
}

fn reopen(guard: &mut Option<Inner>, path: PathBuf, keep_key: Option<Key>) -> Res<()> {
    let conn = open_db(&path)?;
    let key = match keep_key {
        Some(k) if enc_enabled(&conn) && check_key(&conn, &k) => Some(k),
        _ => None,
    };
    let last = latest_backup_time(&path);
    *guard = Some(Inner { conn, db_path: path, key, last_backup: last });
    Ok(())
}

fn valid_backup_name(name: &str) -> bool {
    name.starts_with("atomic-notes_")
        && name.ends_with(".db")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        && !name.contains("..")
}

#[tauri::command]
fn restore_backup(state: State<AppState>, name: String) -> Res<()> {
    if !valid_backup_name(&name) {
        return Err("bad backup name".into());
    }
    let mut guard = state.inner.lock().map_err(|_| "state poisoned")?;
    let (db_path, key) = {
        let inner = guard.as_mut().ok_or("database is not open")?;
        let src = backups_dir(&inner.db_path).join(&name);
        if !src.is_file() {
            return Err("backup not found".into());
        }
        let _ = do_backup(inner); // safety copy of how things are now
        let _ = checkpoint(&inner.conn, &goback_dir(&inner.db_path), "restore", None);
        (inner.db_path.clone(), inner.key)
    };
    let src = backups_dir(&db_path).join(&name);
    // Settings that belong to this PC now, not to the backup.
    let keep_keys = ["vault", "vault_dirty", "server_url", "server_user", "server_token", "device_label", "device_id",
                     "sync_own_rev", "sync_first_done", "shared_uids"];
    let (kept, synced_uids): (Vec<(String, String)>, Vec<String>) = {
        let inner = guard.as_ref().ok_or("database is not open")?;
        let kept = keep_keys.iter().filter_map(|k| get_setting(&inner.conn, k).map(|v| (k.to_string(), v))).collect();
        let mut st = inner.conn.prepare("SELECT uid FROM items WHERE base_rev <> 0 AND share_id IS NULL").map_err(err)?;
        let uids = st.query_map([], |r| r.get(0)).map_err(err)?.filter_map(|x| x.ok()).collect();
        (kept, uids)
    };
    *guard = None; // closes the connection (and wipes the key copy it held)
    let tmp = db_path.with_extension("restoring");
    fs::copy(&src, &tmp).map_err(err)?;
    fs::rename(&tmp, &db_path).map_err(err)?;
    reopen(&mut guard, db_path, key)?;
    let inner = guard.as_mut().ok_or("database is not open")?;
    let c = &inner.conn;
    c.execute("UPDATE sync_ctl SET applying = 1", []).map_err(err)?;
    let res = (|| -> Res<()> {
        for (k, v) in &kept {
            put_setting(c, k, v)?;
        }
        if kept.iter().any(|(k, _)| k == "vault") {
            c.execute("DELETE FROM settings WHERE key IN ('enc_salt','enc_kdf','enc_check')", []).map_err(err)?;
        }
        // The restored notes win on the server; anything synced that isn't in
        // the backup is deleted there too. Shared copies come back fresh.
        c.execute_batch(
            "UPDATE items SET dirty = 1, lv = lv + 1, base_rev = -1 WHERE share_id IS NULL;
             DELETE FROM items WHERE share_id IS NOT NULL;
             DELETE FROM settings WHERE key = 'sync_shares';",
        )
        .map_err(err)?;
        for u in &synced_uids {
            c.execute(
                "INSERT OR IGNORE INTO pending_deletes(uid, base_rev, share_id) SELECT ?1, -1, NULL WHERE NOT EXISTS (SELECT 1 FROM items WHERE uid = ?1)",
                params![u],
            )
            .map_err(err)?;
        }
        Ok(())
    })();
    c.execute("UPDATE sync_ctl SET applying = 0", []).map_err(err)?;
    res
}

fn switch_db(state: &AppState, target: PathBuf, copy_current: bool) -> Res<String> {
    let mut guard = state.inner.lock().map_err(|_| "state poisoned")?;
    let key = {
        let inner = guard.as_mut().ok_or("database is not open")?;
        if target == inner.db_path {
            return Err("The database is already in that folder".into());
        }
        if copy_current {
            inner
                .conn
                .execute("VACUUM INTO ?1", params![target.to_string_lossy()])
                .map_err(err)?;
        }
        inner.key
    };
    *guard = None;
    reopen(&mut guard, target.clone(), key)?;
    write_config(&state.config_dir, &Config { db_path: Some(target.to_string_lossy().to_string()) })?;
    Ok(target.to_string_lossy().to_string())
}

/// Returns "cancelled", "moved", or "exists" (then call move_db_confirm).
#[tauri::command]
async fn move_db_dialog(window: tauri::Window, state: State<'_, AppState>) -> Res<String> {
    let Some(fp) = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose a folder for the database")
        .blocking_pick_folder()
    else {
        return Ok("cancelled".into());
    };
    let dir = picked_path(fp)?;
    let target = dir.join("atomic-notes.db");
    if target.exists() {
        if let Ok(mut p) = state.pending_move.lock() {
            *p = Some(target);
        }
        return Ok("exists".into());
    }
    switch_db(&state, target, true)?;
    Ok("moved".into())
}

#[tauri::command]
fn move_db_confirm(state: State<AppState>) -> Res<String> {
    let target = state
        .pending_move
        .lock()
        .ok()
        .and_then(|mut p| p.take())
        .ok_or("nothing to open")?;
    switch_db(&state, target, false)
}

#[tauri::command]
fn reset_db_location(state: State<AppState>) -> Res<String> {
    let default = state.config_dir.join("atomic-notes.db");
    let mut guard = state.inner.lock().map_err(|_| "state poisoned")?;
    let key = guard.as_ref().and_then(|i| i.key);
    *guard = None;
    reopen(&mut guard, default.clone(), key)?;
    write_config(&state.config_dir, &Config { db_path: None })?;
    Ok(default.to_string_lossy().to_string())
}

/// Called by the updater right before installing: a fresh backup of every note.
pub(crate) fn backup_for_update(app: &tauri::AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut g = st.inner.lock().unwrap();
    if let Some(inner) = g.as_mut() {
        if item_count(&inner.conn) > 0 {
            do_backup(inner).map_err(|e| format!("Couldn't back up your notes before updating, so the update was stopped: {e}"))?;
        }
    }
    Ok(())
}

#[tauri::command]
fn js_log(msg: String) {
    let m: String = msg.chars().take(2000).collect();
    eprintln!("[js] {m}");
}

// ---------------------------------------------------------------- setup

fn seed_welcome(conn: &Connection) -> Res<()> {
    if item_count(conn) > 0 {
        return Ok(());
    }
    let welcome = "# Welcome to Atomic Notepad\n\n\
Quick, light notes with a folder tree.\n\n\
## The basics\n\
- Click the ☰ button (or press Ctrl+B) to open or close the sidebar.\n\
- Ctrl+N makes a new note. Notes save automatically as you type.\n\
- The first line of a new note becomes its name until you rename it (F2).\n\
- Right-click anything in the sidebar for more options.\n\
- Drag notes and folders to reorganize them.\n\n\
## Finding things\n\
- Ctrl+P: open a note by name\n\
- Ctrl+Shift+F: search the text of every note\n\
- Ctrl+F / Ctrl+H: find and replace in this note\n\n\
## Markdown\n\
Press Ctrl+E to preview this note formatted. Checklists are clickable:\n\n\
- [x] Install Atomic Notepad\n\
- [ ] Make a folder for each project\n\
- [ ] Pick a color theme in Settings (Ctrl+,)\n\n\
Delete this note whenever you like; it goes to the Trash.\n";
    let f = insert_item(conn, None, "folder", "Getting started", "", false, 0.0)?;
    conn.execute("UPDATE items SET expanded=1 WHERE id=?1", params![f]).map_err(err)?;
    insert_item(conn, Some(f), "note", "Welcome", welcome, false, 0.0)?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second launch just brings the open window forward, so two
            // copies never write to the same notes at once. If it was started
            // by double-clicking a .an file, hand that file to this window.
            if let Some(path) = an_arg(&args) {
                if let (Ok((name, bytes)), Some(st)) = (read_an_file(&path), app.try_state::<AppState>()) {
                    if stage_an(&st, name, bytes).is_ok() {
                        let _ = app.emit("an-open", ());
                    }
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let base = app
                .path()
                .data_dir()
                .unwrap_or_else(|_| std::env::temp_dir())
                .join("AtomicNotepad");
            fs::create_dir_all(&base).ok();
            let cfg = read_config(&base);
            let db_path = cfg
                .db_path
                .map(PathBuf::from)
                .filter(|p| p.parent().map(|d| d.exists()).unwrap_or(false))
                .unwrap_or_else(|| base.join("atomic-notes.db"));
            let conn = open_db(&db_path).map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            seed_welcome(&conn).ok();
            let last = latest_backup_time(&db_path);
            let mut inner = Inner { conn, db_path, key: None, last_backup: last };
            if now_ms() - last > LAUNCH_BACKUP_MIN_GAP_MS && item_count(&inner.conn) > 0 {
                let _ = do_backup(&mut inner);
            }
            let args: Vec<String> = std::env::args().collect();
            let pending_an = an_arg(&args)
                .and_then(|p| read_an_file(&p).ok())
                .filter(|(n, b)| an_info(n, b).is_ok());
            app.manage(updater::UpdCtl::new(&base));
            app.manage(AppState {
                sync: sync::SyncCtl::new(),
                inner: Mutex::new(Some(inner)),
                config_dir: base,
                pending_move: Mutex::new(None),
                last_export: Mutex::new(None),
                pending_an: Mutex::new(pending_an),
            });
            sync::start(app.handle().clone());
            updater::start(app.handle().clone());
            #[cfg(feature = "testhooks")]
            if let Ok(path) = std::env::var("ATOMIC_TEST_JS") {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    if let (Ok(js), Some(w)) = (fs::read_to_string(&path), h.get_webview_window("main")) {
                        let _ = w.eval(&js);
                    }
                });
            }
            // Safety net: if the page fails to show the window, show it anyway.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                if let Some(w) = handle.get_webview_window("main") {
                    if !w.is_visible().unwrap_or(true) {
                        let _ = w.show();
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_tree,
            create_item,
            get_note,
            save_note,
            rename_item,
            move_items,
            set_pinned,
            set_expanded,
            set_view,
            collapse_all,
            trash_item,
            restore_item,
            delete_forever,
            empty_trash,
            duplicate_item,
            search,
            get_settings,
            set_setting,
            vault_status,
            vault_create,
            vault_change,
            vault_recover,
            vault_new_recovery,
            vault_remove,
            encrypt_item,
            decrypt_item,
            finish_migration,
            sync::server_status,
            sync::server_connect,
            sync::server_disconnect,
            sync::sync_now,
            sync::server_api,
            sync::vault_merge,
            sync::sync_requests,
            unlock,
            unlock_wait,
            password_strength,
            lock,
            import_texts,
            open_file_as_note,
            save_note_as_file,
            import_dialog,
            export_dialog,
            reveal_last_export,
            reveal_db,
            open_link,
            db_info,
            list_backups,
            backup_now,
            restore_backup,
            goback_list,
            goback_tree,
            goback_note,
            goback_restore_note,
            goback_restore,
            move_db_dialog,
            move_db_confirm,
            reset_db_location,
            an_pick,
            an_stage_bytes,
            an_pending,
            an_cancel,
            an_import,
            an_export,
            updater::update_status,
            updater::update_check,
            updater::update_set_auto,
            updater::update_install,
            js_log
        ])
        .run(tauri::generate_context!())
        .expect("error while running Atomic Notepad");
}

#[cfg(test)]
mod strength_tests {
    #[test]
    fn samples() {
        for p in ["password1", "Fiona2016!", "correct horse 8", "battery staple 9", "Tr0ub4dor&3", "kX9#mQ2v", "q8Lm#4vZ!w2R", "lantern copper meadow twelve", "sheet metal flashing coping"] {
            let s = super::strength_of(p);
            println!("{p:32} level={} ok={} crack={} warn={:?}", s.level, s.ok, s.crack_time, s.warning);
        }
    }
}

#[cfg(test)]
mod an_tests {
    use super::*;
    fn sample() -> AnPayload {
        AnPayload {
            format: "atomic-notes".into(), version: 1, kind: "folder".into(), name: "Work".into(), exported: 1,
            items: vec![
                AnItem { id: 10, parent: None, kind: "folder".into(), title: "Work".into(), content: String::new(), sort: 0.0, pinned: false, expanded: true, view: "edit".into(), created: 1, updated: 1 },
                AnItem { id: 11, parent: Some(10), kind: "note".into(), title: "Secret plan".into(), content: "zebra7 confidential".into(), sort: 0.0, pinned: true, expanded: false, view: "preview".into(), created: 1, updated: 2 },
            ],
        }
    }
    #[test]
    fn roundtrip_and_attacks() {
        let plain = an_encode(&sample(), None).unwrap();
        assert!(!an_is_encrypted(&plain).unwrap());
        assert_eq!(an_decode(&plain, None).unwrap().items.len(), 2);
        println!("plain .an size {} bytes; text visible: {}", plain.len(), plain.windows(6).any(|w| w == b"zebra7"));

        let enc = an_encode(&sample(), Some("lantern copper meadow twelve")).unwrap();
        assert!(an_is_encrypted(&enc).unwrap());
        assert!(!enc.windows(6).any(|w| w == b"zebra7"));
        assert_eq!(an_decode(&enc, None).err().unwrap(), "NEEDS_PASSWORD");
        assert!(an_decode(&enc, Some("wrong password here")).is_err());
        let ok = an_decode(&enc, Some("lantern copper meadow twelve")).unwrap();
        assert_eq!(ok.items[1].content, "zebra7 confidential");
        // tamper with ciphertext and with the header (kdf text)
        let mut t1 = enc.clone(); let n = t1.len(); t1[n - 5] ^= 1;
        assert!(an_decode(&t1, Some("lantern copper meadow twelve")).is_err());
        let mut t2 = enc.clone(); t2[AN_MAGIC.len() + 2 + 16 + 3] ^= 1;
        assert!(an_decode(&t2, Some("lantern copper meadow twelve")).is_err());
        // junk / truncated input
        assert!(an_decode(b"hello", None).is_err());
        assert!(an_decode(&enc[..30], Some("x")).is_err());
        println!("all .an checks passed");
    }
}
