//! Sync with an Atomic Notes server (optional).
//!
//! The desktop keeps working on its own. When connected, a background thread
//! pulls what changed on the server since last time, applies it, then pushes
//! what changed here. Items are matched by their permanent uid. Encrypted
//! items travel sealed: the server stores them but can't read them.
//! Things other people shared with this account are kept as copies under
//! "Shared with me" and sent back to their owner when edited.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use super::*;

// ---------------------------------------------------------------- shared state

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncInfo {
    /// off | syncing | ok | offline | signed_out | error
    pub state: String,
    pub message: String,
    pub last_ok: i64,
    /// Delete requests from people I shared with.
    pub requests: Value,
}

pub struct SyncCtl {
    pub info: Mutex<SyncInfo>,
    poke: Mutex<bool>,
    cv: Condvar,
    /// Only one sync at a time.
    running: Mutex<()>,
}

impl SyncCtl {
    pub fn new() -> Arc<SyncCtl> {
        Arc::new(SyncCtl {
            info: Mutex::new(SyncInfo { state: "off".into(), requests: json!([]), ..Default::default() }),
            poke: Mutex::new(false),
            cv: Condvar::new(),
            running: Mutex::new(()),
        })
    }
    pub fn poke(&self) {
        if let Ok(mut p) = self.poke.lock() {
            *p = true;
            self.cv.notify_all();
        }
    }
}

const EVERY: Duration = Duration::from_secs(30);

/// Start the background sync thread.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || loop {
        let ctl = app.state::<AppState>().sync.clone();
        {
            let guard = ctl.poke.lock().unwrap();
            let (mut g, _) = ctl.cv.wait_timeout_while(guard, EVERY, |p| !*p).unwrap();
            *g = false;
        }
        // Let a burst of edits settle into one sync.
        std::thread::sleep(Duration::from_millis(1200));
        run_once(&app);
    });
}

fn set_info(app: &AppHandle, f: impl FnOnce(&mut SyncInfo)) {
    let ctl = app.state::<AppState>().sync.clone();
    let snapshot = {
        let mut i = ctl.info.lock().unwrap();
        f(&mut i);
        i.clone()
    };
    let _ = app.emit("sync-state", snapshot);
}

pub fn run_once(app: &AppHandle) {
    let ctl = app.state::<AppState>().sync.clone();
    let _one = ctl.running.lock().unwrap();
    let state: State<AppState> = app.state();
    let cfg = match with(&state, |i| Ok(Cfg::load(&i.conn))) {
        Ok(c) => c,
        Err(_) => return,
    };
    let Some(cfg) = cfg else {
        set_info(app, |s| {
            s.state = "off".into();
            s.message.clear();
        });
        return;
    };
    set_info(app, |s| s.state = "syncing".into());
    match sync(app, &state, &cfg) {
        Ok(changed) => {
            set_info(app, |s| {
                s.state = "ok".into();
                s.message.clear();
                s.last_ok = now_ms();
            });
            if changed {
                let _ = app.emit("sync-changed", ());
            }
        }
        Err(HttpErr::Offline(m)) => set_info(app, |s| {
            s.state = "offline".into();
            s.message = m;
        }),
        Err(HttpErr::Auth(why)) => {
            let _ = with(&state, |i| {
                i.conn.execute("DELETE FROM settings WHERE key='server_token'", []).map_err(err)?;
                Ok(())
            });
            set_info(app, |s| {
                s.state = "signed_out".into();
                s.message = match why.as_str() {
                    "REMOVED" => "This PC was removed from your account. Connect again in Settings > Server.".into(),
                    "PASSWORD_CHANGED" => "Your account password was changed. Connect again in Settings > Server.".into(),
                    _ => "Signed out of the server. Connect again in Settings > Server.".into(),
                };
            });
            let _ = app.emit("sync-changed", ());
        }
        Err(HttpErr::Server(m)) => set_info(app, |s| {
            s.state = "error".into();
            s.message = m;
        }),
    }
}

// ---------------------------------------------------------------- settings

#[derive(Clone)]
pub struct Cfg {
    pub url: String,
    pub token: String,
}

impl Cfg {
    fn load(conn: &Connection) -> Option<Cfg> {
        let url = get_setting(conn, "server_url")?;
        let token = get_setting(conn, "server_token")?;
        if url.is_empty() || token.is_empty() {
            return None;
        }
        Some(Cfg { url, token })
    }
}

// ---------------------------------------------------------------- http

#[derive(Debug)]
pub enum HttpErr {
    /// Couldn't reach the server (off, asleep, not on the home network).
    Offline(String),
    /// The server says we're not signed in (with its reason).
    Auth(String),
    Server(String),
}

impl HttpErr {
    pub fn message(&self) -> String {
        match self {
            HttpErr::Offline(m) | HttpErr::Server(m) => m.clone(),
            HttpErr::Auth(_) => "Signed out of the server. Connect again in Settings > Server.".into(),
        }
    }
}

pub fn http(url: &str, token: Option<&str>, path: &str, body: &Value, timeout: Duration) -> Result<Value, HttpErr> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(6)).timeout(timeout).build();
    let mut req = agent.post(&format!("{url}{path}")).set("X-Atomic", "1").set("Content-Type", "application/json");
    if let Some(t) = token {
        req = req.set("Authorization", &format!("Bearer {t}"));
    }
    match req.send_string(&body.to_string()) {
        Ok(resp) => {
            let text = resp.into_string().map_err(|e| HttpErr::Offline(e.to_string()))?;
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            serde_json::from_str(&text).map_err(|_| HttpErr::Server("The server sent something unexpected.".into()))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let v: Value = resp.into_json().unwrap_or(Value::Null);
            let e = v.get("error").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if code == 401 {
                Err(HttpErr::Auth(if e.is_empty() { "LOGGED_OUT".into() } else { e }))
            } else {
                Err(HttpErr::Server(if e.is_empty() { format!("The server answered {code}.") } else { e }))
            }
        }
        Err(ureq::Error::Transport(t)) => Err(HttpErr::Offline(format!("Can't reach the server ({}).", t.kind()))),
    }
}

// ---------------------------------------------------------------- wire format (same as the server)

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WireItem {
    pub uid: String,
    #[serde(default)]
    pub parent_uid: Option<String>,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub sort: f64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub auto_title: bool,
    #[serde(default)]
    pub trashed: bool,
    #[serde(default)]
    pub trashed_at: Option<i64>,
    #[serde(default)]
    pub created: i64,
    #[serde(default)]
    pub updated: i64,
    #[serde(default = "edit")]
    pub view: String,
    #[serde(default)]
    pub enc: bool,
    #[serde(default)]
    pub rev: i64,
}

fn edit() -> String {
    "edit".into()
}

#[derive(Deserialize, Default)]
struct PullPart {
    #[serde(default)]
    items: Vec<WireItem>,
    #[serde(default)]
    removed: Vec<String>,
    #[serde(default)]
    rev: i64,
}

#[derive(Deserialize)]
struct SharePart {
    id: i64,
    owner: String,
    perm: String,
    #[serde(rename = "rootUid")]
    root_uid: String,
    #[serde(default)]
    items: Vec<WireItem>,
    #[serde(default)]
    removed: Vec<String>,
    #[serde(default)]
    rev: i64,
}

#[derive(Deserialize)]
struct PullResp {
    #[serde(default)]
    own: PullPart,
    #[serde(default)]
    shares: Vec<SharePart>,
    #[serde(default)]
    vault: Option<String>,
    #[serde(default, rename = "sharedUids")]
    shared_uids: Vec<String>,
    #[serde(default)]
    requests: Value,
}

// ---------------------------------------------------------------- one sync

fn sync(app: &AppHandle, state: &State<AppState>, cfg: &Cfg) -> Result<bool, HttpErr> {
    let srv = |e: String| HttpErr::Server(e);
    let first = with(state, |i| Ok(get_setting(&i.conn, "sync_first_done").is_none())).map_err(srv)?;
    // 1. What changed on the server.
    let cursors = with(state, |i| {
        let own = if first { 0 } else { get_setting(&i.conn, "sync_own_rev").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) };
        let shares: HashMap<String, i64> =
            get_setting(&i.conn, "sync_shares").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Ok(json!({ "own": own, "shares": shares }))
    })
    .map_err(srv)?;
    let pulled: PullResp = serde_json::from_value(http(&cfg.url, Some(&cfg.token), "/api/sync/pull", &cursors, Duration::from_secs(300))?)
        .map_err(|e| HttpErr::Server(format!("bad sync answer: {e}")))?;
    {
        let ctl = app.state::<AppState>().sync.clone();
        ctl.info.lock().unwrap().requests = if pulled.requests.is_null() { json!([]) } else { pulled.requests.clone() };
    }
    let mut changed = with(state, |i| {
        if first {
            merge_first(&i.conn, &pulled.own.items)?;
        }
        // Notes deleted elsewhere: keep a GoBack point from just before.
        if !pulled.own.removed.is_empty() {
            let _ = crate::checkpoint(&i.conn, &goback_dir(&i.db_path), "sync", Some(60_000));
        }
        apply_pull(&mut i.conn, &pulled)
    })
    .map_err(srv)?;
    // 2. What changed here.
    let (body, sent) = with(state, |i| gather(&i.conn, first)).map_err(srv)?;
    if !sent.is_empty() || body.get("vault").is_some() || first {
        let resp = http(&cfg.url, Some(&cfg.token), "/api/sync/push", &body, Duration::from_secs(300))?;
        changed |= with(state, |i| after_push(&mut i.conn, &resp, &sent, body.get("vault").is_some())).map_err(srv)?;
    }
    if first {
        with(state, |i| put_setting(&i.conn, "sync_first_done", "1")).map_err(srv)?;
    }
    Ok(changed)
}

/// Run SQL with the change-tracking triggers off (applying the server's changes).
fn applying<T>(conn: &mut Connection, f: impl FnOnce(&rusqlite::Transaction) -> Res<T>) -> Res<T> {
    let tx = conn.transaction().map_err(err)?;
    tx.execute("UPDATE sync_ctl SET applying = 1", []).map_err(err)?;
    let res = f(&tx);
    match res {
        Ok(v) => {
            tx.execute("UPDATE sync_ctl SET applying = 0", []).map_err(err)?;
            tx.commit().map_err(err)?;
            Ok(v)
        }
        Err(e) => {
            drop(tx); // rolls back, applying returns to 0
            Err(e)
        }
    }
}

/// First connection: pair up notes and folders that already exist on both
/// sides (same name in the same place, and for notes the same text), so they
/// aren't duplicated. Everything else is kept and synced as new.
fn merge_first(conn: &Connection, incoming: &[WireItem]) -> Res<()> {
    let by_uid: HashMap<&str, &WireItem> = incoming.iter().map(|w| (w.uid.as_str(), w)).collect();
    let depth = |w: &WireItem| -> usize {
        let mut d = 0;
        let mut cur = w.parent_uid.as_deref();
        while let Some(p) = cur {
            d += 1;
            if d > 1000 {
                break;
            }
            cur = by_uid.get(p).and_then(|x| x.parent_uid.as_deref());
        }
        d
    };
    let mut order: Vec<&WireItem> = incoming.iter().filter(|w| !w.enc && !w.trashed).collect();
    order.sort_by_key(|w| depth(w));
    #[derive(Clone)]
    struct Local {
        id: i64,
        parent: Option<i64>,
        kind: String,
        title: String,
        content: String,
    }
    let mut locals: Vec<Local> = {
        let mut st = conn
            .prepare("SELECT id, parent_id, kind, title, content FROM items WHERE base_rev = 0 AND share_id IS NULL AND enc = 0 AND trashed = 0")
            .map_err(err)?;
        let rows = st
            .query_map([], |r| Ok(Local { id: r.get(0)?, parent: r.get(1)?, kind: r.get(2)?, title: r.get(3)?, content: r.get(4)? }))
            .map_err(err)?;
        rows.filter_map(|x| x.ok()).collect()
    };
    let known: HashSet<String> = {
        let mut st = conn.prepare("SELECT uid FROM items WHERE uid IS NOT NULL").map_err(err)?;
        let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
        rows.filter_map(|x| x.ok()).collect()
    };
    let mut adopted: HashMap<String, i64> = HashMap::new();
    for w in order {
        if known.contains(&w.uid) {
            continue;
        }
        let want_parent: Option<i64> = match &w.parent_uid {
            None => None,
            Some(pu) => match adopted.get(pu) {
                Some(l) => Some(*l),
                None => continue, // its folder wasn't matched, so neither is it
            },
        };
        let pos = locals.iter().position(|l| {
            l.kind == w.kind && l.title == w.title && l.parent == want_parent && (w.kind == "folder" || l.content == w.content)
        });
        if let Some(pos) = pos {
            let l = locals.remove(pos);
            conn.execute("UPDATE sync_ctl SET applying = 1", []).map_err(err)?;
            let r = conn.execute("UPDATE items SET uid = ?1, base_rev = ?2, dirty = 0 WHERE id = ?3", params![w.uid, w.rev, l.id]);
            conn.execute("UPDATE sync_ctl SET applying = 0", []).map_err(err)?;
            r.map_err(err)?;
            adopted.insert(w.uid.clone(), l.id);
        }
    }
    Ok(())
}

fn upsert(tx: &rusqlite::Transaction, w: &WireItem, share: Option<(i64, &str, &str)>) -> Res<Option<i64>> {
    let (sid, owner, perm) = match share {
        Some((a, b, c)) => (Some(a), Some(b.to_string()), Some(c.to_string())),
        None => (None, None, None),
    };
    let local: Option<(i64, i64)> = tx
        .query_row("SELECT id, dirty FROM items WHERE uid = ?1 AND share_id IS ?2", params![w.uid, sid], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(err)?;
    let view = if w.view == "preview" { "preview" } else { "edit" };
    match local {
        // Changed here too: keep ours; the next push sorts it out (conflict copy if needed).
        Some((_, dirty)) if dirty != 0 => Ok(None),
        Some((id, _)) => {
            tx.execute(
                "UPDATE items SET kind=?1, title=?2, content=?3, sort=?4, pinned=?5, auto_title=?6, trashed=?7, trashed_at=?8,
                                  created=?9, updated=?10, view=?11, enc=?12, base_rev=?13, dirty=0, owner=?14, perm=?15
                 WHERE id=?16",
                params![w.kind, w.title, w.content, w.sort, w.pinned as i64, w.auto_title as i64, w.trashed as i64, w.trashed_at,
                        w.created, w.updated, view, w.enc as i64, w.rev, owner, perm, id],
            )
            .map_err(err)?;
            Ok(Some(id))
        }
        None => {
            tx.execute(
                "INSERT INTO items(uid, parent_id, kind, title, content, sort, pinned, expanded, auto_title, trashed, trashed_at,
                                   created, updated, view, enc, base_rev, dirty, lv, share_id, owner, perm)
                 VALUES(?1, NULL, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 0, 0, ?15, ?16, ?17)",
                params![w.uid, w.kind, w.title, w.content, w.sort, w.pinned as i64, w.auto_title as i64, w.trashed as i64,
                        w.trashed_at, w.created.max(1), w.updated.max(1), view, w.enc as i64, w.rev, sid, owner, perm],
            )
            .map_err(err)?;
            Ok(Some(tx.last_insert_rowid()))
        }
    }
}

fn fix_parents(tx: &rusqlite::Transaction, todo: &[(i64, Option<String>)], share: Option<i64>, root_uid: Option<&str>) -> Res<()> {
    for (id, puid) in todo {
        let mine: String = tx.query_row("SELECT uid FROM items WHERE id=?1", params![id], |r| r.get(0)).map_err(err)?;
        let pid: Option<i64> = if Some(mine.as_str()) == root_uid {
            None
        } else {
            match puid {
                Some(u) => tx
                    .query_row("SELECT id FROM items WHERE uid=?1 AND share_id IS ?2 AND kind='folder'", params![u, share], |r| r.get(0))
                    .optional()
                    .map_err(err)?,
                None => None,
            }
        };
        // Never inside itself.
        let mut cur = pid;
        let mut bad = false;
        let mut n = 0;
        while let Some(c) = cur {
            if c == *id || n > 10_000 {
                bad = true;
                break;
            }
            n += 1;
            cur = tx.query_row("SELECT parent_id FROM items WHERE id=?1", params![c], |r| r.get(0)).optional().map_err(err)?.flatten();
        }
        tx.execute("UPDATE items SET parent_id=?1 WHERE id=?2", params![if bad { None } else { pid }, id]).map_err(err)?;
    }
    Ok(())
}

/// Apply what the server sent. Returns true if anything changed here.
fn apply_pull(conn: &mut Connection, p: &PullResp) -> Res<bool> {
    let vault_changed = apply_vault(conn, p.vault.as_deref())?;
    let changed = applying(conn, |tx| {
        let mut changed = false;
        // My own notes.
        let mut todo = Vec::new();
        for w in &p.own.items {
            if let Some(id) = upsert(tx, w, None)? {
                todo.push((id, w.parent_uid.clone()));
                changed = true;
            }
        }
        fix_parents(tx, &todo, None, None)?;
        for u in &p.own.removed {
            let n = tx.execute("DELETE FROM items WHERE uid=?1 AND share_id IS NULL AND dirty=0", params![u]).map_err(err)?;
            changed |= n > 0;
        }
        tx.execute_batch(
            "UPDATE items SET parent_id = NULL
             WHERE share_id IS NULL AND parent_id IS NOT NULL AND parent_id NOT IN (SELECT id FROM items);",
        )
        .map_err(err)?;
        put_setting(tx, "sync_own_rev", &p.own.rev.to_string())?;
        // Shared with me.
        let mut cursors: HashMap<String, i64> = HashMap::new();
        let active: Vec<i64> = p.shares.iter().map(|s| s.id).collect();
        for s in &p.shares {
            let mut todo = Vec::new();
            for w in &s.items {
                if let Some(id) = upsert(tx, w, Some((s.id, &s.owner, &s.perm)))? {
                    todo.push((id, w.parent_uid.clone()));
                    changed = true;
                }
            }
            fix_parents(tx, &todo, Some(s.id), Some(&s.root_uid))?;
            for u in &s.removed {
                let n = tx.execute("DELETE FROM items WHERE uid=?1 AND share_id=?2", params![u, s.id]).map_err(err)?;
                changed |= n > 0;
            }
            let n = tx
                .execute("UPDATE items SET owner=?1, perm=?2 WHERE share_id=?3 AND (owner IS NOT ?1 OR perm IS NOT ?2)", params![s.owner, s.perm, s.id])
                .map_err(err)?;
            changed |= n > 0;
            cursors.insert(s.id.to_string(), s.rev);
        }
        // Shares that ended: their copies go.
        let ids = active.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let sql = if ids.is_empty() {
            "DELETE FROM items WHERE share_id IS NOT NULL".to_string()
        } else {
            format!("DELETE FROM items WHERE share_id IS NOT NULL AND share_id NOT IN ({ids})")
        };
        changed |= tx.execute(&sql, []).map_err(err)? > 0;
        put_setting(tx, "sync_shares", &serde_json::to_string(&cursors).map_err(err)?)?;
        put_setting(tx, "shared_uids", &serde_json::to_string(&p.shared_uids).map_err(err)?)?;
        Ok(changed)
    })?;
    Ok(changed || vault_changed)
}

/// Keep this PC's master password in step with the account's.
fn apply_vault(conn: &Connection, server: Option<&str>) -> Res<bool> {
    let srv: Option<Vault> = server.filter(|s| !s.is_empty()).and_then(|s| serde_json::from_str(s).ok());
    let local = vault_get(conn);
    let dirty = get_setting(conn, "vault_dirty").is_some();
    let enc_items: i64 = conn.query_row("SELECT COUNT(*) FROM items WHERE enc=1 AND share_id IS NULL", [], |r| r.get(0)).unwrap_or(0);
    match (srv, local) {
        (None, Some(_)) => {
            put_setting(conn, "vault_dirty", "1")?; // the server should have it
            Ok(false)
        }
        (None, None) => Ok(false),
        (Some(s), None) => {
            if get_setting(conn, "vault").as_deref() == Some("") && dirty {
                return Ok(false); // I removed it here; the push clears it there
            }
            put_setting(conn, "vault", &serde_json::to_string(&s).map_err(err)?)?;
            conn.execute("DELETE FROM settings WHERE key IN ('enc_salt','enc_kdf','enc_check','vault_conflict')", []).map_err(err)?;
            Ok(true)
        }
        (Some(s), Some(l)) => {
            if s == l {
                conn.execute("DELETE FROM settings WHERE key='vault_conflict'", []).map_err(err)?;
                return Ok(false);
            }
            if s.check == l.check {
                // Same key; the password (or recovery key) changed on one side.
                if !dirty {
                    put_setting(conn, "vault", &serde_json::to_string(&s).map_err(err)?)?;
                }
                return Ok(false);
            }
            if enc_items == 0 {
                // Nothing encrypted here yet: just use the account's.
                put_setting(conn, "vault", &serde_json::to_string(&s).map_err(err)?)?;
                conn.execute("DELETE FROM settings WHERE key IN ('vault_dirty','vault_conflict')", []).map_err(err)?;
                return Ok(true);
            }
            // Two different master passwords with encrypted folders on this PC:
            // ask the person to combine them (vault_merge).
            put_setting(conn, "vault_conflict", &serde_json::to_string(&s).map_err(err)?)?;
            conn.execute("DELETE FROM settings WHERE key='vault_dirty'", []).map_err(err)?;
            Ok(true)
        }
    }
}

/// (item id, local version, uid, share id) of what's being sent.
type Sent = Vec<(i64, i64, String, Option<i64>)>;

/// Everything changed here since the last sync.
fn gather(conn: &Connection, first: bool) -> Res<(Value, Sent)> {
    let conflict = get_setting(conn, "vault_conflict").is_some();
    let uids: HashMap<i64, String> = {
        let mut st = conn.prepare("SELECT id, uid FROM items").map_err(err)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        rows.filter_map(|x| x.ok()).collect()
    };
    let mut own = Vec::new();
    let mut shares: HashMap<String, Vec<WireItem>> = HashMap::new();
    let mut sent: Sent = Vec::new();
    let mut view_only: Vec<i64> = Vec::new();
    {
        let mut st = conn
            .prepare(
                "SELECT id, uid, parent_id, kind, title, content, sort, pinned, auto_title, trashed, trashed_at, created, updated,
                        view, enc, base_rev, lv, share_id, perm
                 FROM items WHERE dirty = 1",
            )
            .map_err(err)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    WireItem {
                        uid: r.get(1)?,
                        parent_uid: r.get::<_, Option<i64>>(2)?.map(|p| p.to_string()),
                        kind: r.get(3)?,
                        title: r.get(4)?,
                        content: r.get(5)?,
                        sort: r.get(6)?,
                        pinned: r.get::<_, i64>(7)? != 0,
                        auto_title: r.get::<_, i64>(8)? != 0,
                        trashed: r.get::<_, i64>(9)? != 0,
                        trashed_at: r.get(10)?,
                        created: r.get(11)?,
                        updated: r.get(12)?,
                        view: r.get(13)?,
                        enc: r.get::<_, i64>(14)? != 0,
                        rev: r.get(15)?,
                    },
                    r.get::<_, i64>(16)?,
                    r.get::<_, Option<i64>>(17)?,
                    r.get::<_, Option<String>>(18)?,
                ))
            })
            .map_err(err)?;
        for row in rows {
            let (id, mut w, lv, share, perm) = row.map_err(err)?;
            let pid: Option<i64> = w.parent_uid.as_deref().and_then(|s| s.parse().ok());
            w.parent_uid = pid.and_then(|p| uids.get(&p).cloned());
            if w.enc && conflict {
                continue; // wait until the master passwords are combined
            }
            match share {
                None => own.push(w.clone()),
                Some(s) => {
                    if perm.as_deref() != Some("edit") {
                        view_only.push(id);
                        continue;
                    }
                    shares.entry(s.to_string()).or_default().push(w.clone());
                }
            }
            sent.push((id, lv, w.uid, share));
        }
    }
    for id in view_only {
        conn.execute("UPDATE items SET dirty = 0 WHERE id = ?1", params![id]).map_err(err)?;
    }
    let removed: Vec<Value> = {
        let mut st = conn.prepare("SELECT uid, base_rev FROM pending_deletes WHERE share_id IS NULL").map_err(err)?;
        let rows = st.query_map([], |r| Ok(json!({ "uid": r.get::<_, String>(0)?, "base_rev": r.get::<_, i64>(1)? }))).map_err(err)?;
        rows.filter_map(|x| x.ok()).collect()
    };
    conn.execute("DELETE FROM pending_deletes WHERE share_id IS NOT NULL", []).map_err(err)?;
    for r in &removed {
        sent.push((0, 0, r["uid"].as_str().unwrap_or("").to_string(), Some(-1)));
    }
    let shares_body: serde_json::Map<String, Value> = shares.into_iter().map(|(k, v)| (k, json!({ "items": v }))).collect();
    let mut body = json!({ "own": { "items": own, "removed": removed }, "shares": shares_body, "first": first });
    if get_setting(conn, "vault_dirty").is_some() && !conflict {
        body["vault"] = json!(get_setting(conn, "vault").unwrap_or_default());
        body["vaultReplace"] = json!(true);
    }
    Ok((body, sent))
}

/// Record what the server took: new change numbers, conflicts (the server's
/// version wins here; ours was saved there as a "(conflict copy)").
fn after_push(conn: &mut Connection, resp: &Value, sent: &Sent, sent_vault: bool) -> Res<bool> {
    let mut changed = false;
    let parts: Vec<(Option<i64>, &Value)> = {
        let mut v = vec![(None, &resp["own"])];
        if let Some(m) = resp["shares"].as_object() {
            for (k, x) in m {
                if let Ok(id) = k.parse::<i64>() {
                    v.push((Some(id), x));
                }
            }
        }
        v
    };
    let removed: Vec<String> = sent.iter().filter(|s| s.3 == Some(-1)).map(|s| s.2.clone()).collect();
    applying(conn, |tx| {
        for (share, part) in &parts {
            if part.get("error").is_some() {
                continue;
            }
            if let Some(revs) = part["revs"].as_object() {
                for (uid, rev) in revs {
                    let rev = rev.as_i64().unwrap_or(0);
                    if let Some((id, lv, _, _)) = sent.iter().find(|s| &s.2 == uid && s.3 == *share) {
                        // Clean only if not edited again while we were sending.
                        tx.execute("UPDATE items SET base_rev=?1, dirty = CASE WHEN lv=?2 THEN 0 ELSE dirty END WHERE id=?3", params![rev, lv, id])
                            .map_err(err)?;
                    }
                }
            }
            if let Some(conf) = part["conflicts"].as_array() {
                for c in conf {
                    let uid = c["uid"].as_str().unwrap_or("");
                    if let Some(item) = c.get("item") {
                        if let Ok(w) = serde_json::from_value::<WireItem>(item.clone()) {
                            tx.execute("UPDATE items SET dirty = 0 WHERE uid=?1 AND share_id IS ?2", params![uid, share]).map_err(err)?;
                            let owner_perm: Option<(String, String)> = match share {
                                Some(s) => tx
                                    .query_row("SELECT owner, perm FROM items WHERE share_id=?1 LIMIT 1", params![s], |r| Ok((r.get(0)?, r.get(1)?)))
                                    .optional()
                                    .map_err(err)?,
                                None => None,
                            };
                            let sh = match (share, &owner_perm) {
                                (Some(s), Some((o, p))) => Some((*s, o.as_str(), p.as_str())),
                                _ => None,
                            };
                            upsert(tx, &w, sh)?;
                            changed = true;
                        }
                    }
                }
            }
        }
        for u in &removed {
            tx.execute("DELETE FROM pending_deletes WHERE uid=?1", params![u]).map_err(err)?;
        }
        if sent_vault && resp["own"].get("error").is_none() {
            tx.execute("DELETE FROM settings WHERE key='vault_dirty'", []).map_err(err)?;
        }
        Ok(())
    })?;
    Ok(changed)
}

// ---------------------------------------------------------------- commands

fn device_label() -> String {
    let name = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default();
    if name.is_empty() {
        "Desktop app".into()
    } else {
        format!("Desktop ({name})")
    }
}

fn norm_url(url: &str) -> Res<String> {
    let mut u = url.trim().trim_end_matches('/').to_string();
    if u.is_empty() {
        return Err("Type the server's address, like 192.168.1.50:8085".into());
    }
    if u.starts_with("https://") {
        return Err("Use the server's http:// address on your home network (like http://192.168.1.50:8085).".into());
    }
    if !u.starts_with("http://") {
        u = format!("http://{u}");
    }
    Ok(u)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    connected: bool,
    url: String,
    user: String,
    label: String,
    device_id: String,
    info: SyncInfo,
}

fn status_of(state: &State<AppState>) -> Res<ServerStatus> {
    let info = state.sync.info.lock().unwrap().clone();
    with(state, |i| {
        let device_id = match get_setting(&i.conn, "device_id") {
            Some(d) => d,
            None => {
                let mut b = [0u8; 12];
                OsRng.fill_bytes(&mut b);
                let d: String = b.iter().map(|x| format!("{x:02x}")).collect();
                put_setting(&i.conn, "device_id", &d)?;
                d
            }
        };
        Ok(ServerStatus {
            connected: get_setting(&i.conn, "server_token").map(|t| !t.is_empty()).unwrap_or(false),
            url: get_setting(&i.conn, "server_url").unwrap_or_default(),
            user: get_setting(&i.conn, "server_user").unwrap_or_default(),
            label: get_setting(&i.conn, "device_label").unwrap_or_else(device_label),
            device_id,
            info,
        })
    })
}

#[tauri::command]
pub fn server_status(state: State<AppState>) -> Res<ServerStatus> {
    status_of(&state)
}

/// Sign in to (or create an account on) a server and start syncing.
#[tauri::command]
pub async fn server_connect(app: AppHandle, url: String, username: String, password: String, create: bool) -> Res<ServerStatus> {
    let url = norm_url(&url)?;
    let label = device_label();
    let (u2, n2, p2, l2) = (url.clone(), username.trim().to_string(), password.clone(), label.clone());
    let token: Res<(String, String)> = tauri::async_runtime::spawn_blocking(move || {
        let t = Duration::from_secs(20);
        if create {
            http(&u2, None, "/api/auth/register", &json!({ "username": n2, "password": p2 }), t).map_err(|e| e.message())?;
        }
        let v = http(&u2, None, "/api/auth/device_login", &json!({ "username": n2, "password": p2, "label": l2 }), t).map_err(|e| match e {
            HttpErr::Offline(_) => format!("Can't reach a server at {u2}. Check the address and that you're on the home network."),
            other => other.message(),
        })?;
        Ok((v["token"].as_str().unwrap_or("").to_string(), v["username"].as_str().unwrap_or(&n2).to_string()))
    })
    .await
    .map_err(err)?;
    let (token, user) = token?;
    if token.is_empty() {
        return Err("The server didn't accept the sign-in.".into());
    }
    let state: State<AppState> = app.state();
    with(&state, |i| {
        let same = get_setting(&i.conn, "server_url").as_deref() == Some(url.as_str())
            && get_setting(&i.conn, "server_user").map(|x| x.to_lowercase()) == Some(user.to_lowercase());
        if !same {
            // A different server or account: start over (nothing local is lost).
            let _ = do_backup(i);
            i.conn.execute("UPDATE sync_ctl SET applying = 1", []).map_err(err)?;
            let r = i.conn.execute_batch(
                "UPDATE items SET base_rev = 0, dirty = 1 WHERE share_id IS NULL;
                 DELETE FROM items WHERE share_id IS NOT NULL;
                 DELETE FROM pending_deletes;
                 DELETE FROM settings WHERE key IN ('sync_own_rev','sync_shares','sync_first_done','shared_uids','vault_conflict');",
            );
            i.conn.execute("UPDATE sync_ctl SET applying = 0", []).map_err(err)?;
            r.map_err(err)?;
            if vault_get(&i.conn).is_some() {
                put_setting(&i.conn, "vault_dirty", "1")?;
            }
        }
        put_setting(&i.conn, "server_url", &url)?;
        put_setting(&i.conn, "server_user", &user)?;
        put_setting(&i.conn, "server_token", &token)?;
        put_setting(&i.conn, "device_label", &label)?;
        Ok(())
    })?;
    state.sync.poke();
    status_of(&state)
}

/// Stop syncing. Your notes stay on this PC; copies of things shared with
/// you are removed (they live in their owner's notes).
#[tauri::command]
pub fn server_disconnect(state: State<AppState>) -> Res<ServerStatus> {
    with(&state, |i| {
        i.conn.execute("UPDATE sync_ctl SET applying = 1", []).map_err(err)?;
        let r = i.conn.execute_batch(
            "DELETE FROM items WHERE share_id IS NOT NULL;
             DELETE FROM settings WHERE key IN ('server_token','sync_shares');",
        );
        i.conn.execute("UPDATE sync_ctl SET applying = 0", []).map_err(err)?;
        r.map_err(err)
    })?;
    {
        let mut s = state.sync.info.lock().unwrap();
        s.state = "off".into();
        s.message.clear();
        s.requests = json!([]);
    }
    status_of(&state)
}

#[tauri::command]
pub fn sync_now(state: State<AppState>) {
    state.sync.poke();
}

/// Talk to the server for sharing, delete requests, edit locks and devices.
#[tauri::command]
pub async fn server_api(app: AppHandle, path: String, body: Value) -> Res<Value> {
    let allowed = ["/api/lock/", "/api/share/", "/api/users", "/api/auth/devices", "/api/printer/"];
    if !allowed.iter().any(|a| path.starts_with(a)) || path.contains("..") {
        return Err("not allowed".into());
    }
    let state: State<AppState> = app.state();
    let cfg = with(&state, |i| Ok(Cfg::load(&i.conn)))?.ok_or("NOT_CONNECTED")?;
    let r = tauri::async_runtime::spawn_blocking(move || http(&cfg.url, Some(&cfg.token), &path, &body, Duration::from_secs(20)))
        .await
        .map_err(err)?;
    match r {
        Ok(v) => Ok(v),
        Err(HttpErr::Offline(_)) => Err("OFFLINE".into()),
        Err(e) => Err(e.message()),
    }
}

/// Combine this PC's master password with the account's: everything
/// encrypted here is re-sealed with the account's key.
#[tauri::command]
pub fn vault_merge(state: State<AppState>, local_password: String, account_password: String) -> Res<()> {
    let res = with(&state, |i| {
        let acct: Vault = get_setting(&i.conn, "vault_conflict")
            .and_then(|s| serde_json::from_str(&s).ok())
            .ok_or("Nothing to combine.")?;
        let local_key = guarded_verify(&i.conn, &local_password)?;
        let salt = B64.decode(&acct.salt).map_err(err)?;
        let mut pk = derive_key(&account_password, &salt, &acct.kdf)?;
        let k = unwrap_key(&pk, &acct.wrap);
        pk.zeroize();
        let acct_key = match k {
            Ok(k) if vault_check(&acct, &k) => k,
            _ => return Err("The account's master password isn't right.".into()),
        };
        let _ = do_backup(i);
        rekey_values(&mut i.conn, &local_key, &acct_key)?;
        rekey_files(&i.db_path, &local_key, &acct_key);
        put_setting(&i.conn, "vault", &serde_json::to_string(&acct).map_err(err)?)?;
        i.conn.execute("DELETE FROM settings WHERE key IN ('vault_conflict','vault_dirty')", []).map_err(err)?;
        i.forget_key();
        i.key = Some(acct_key);
        Ok(())
    });
    state.sync.poke();
    res
}

#[tauri::command]
pub fn sync_requests(state: State<AppState>) -> Value {
    state.sync.info.lock().unwrap().requests.clone()
}
