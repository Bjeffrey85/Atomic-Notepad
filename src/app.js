/* Atomic Notepad — front end */
(() => {
'use strict';

const T = window.__TAURI__;
const rawInvoke = T.core.invoke;
// Commands that change notes: tell the sync thread (if connected) soon after.
const CHANGES = new Set(['save_note', 'create_item', 'rename_item', 'move_items', 'set_pinned', 'set_view', 'trash_item', 'restore_item',
  'delete_forever', 'empty_trash', 'duplicate_item', 'import_texts', 'import_dialog', 'open_file_as_note', 'an_import', 'encrypt_item',
  'decrypt_item', 'goback_restore', 'goback_restore_note', 'restore_backup', 'finish_migration', 'vault_create', 'vault_change',
  'vault_recover', 'vault_new_recovery', 'vault_remove']);
let syncTimer = null;
function syncSoon() { clearTimeout(syncTimer); syncTimer = setTimeout(() => rawInvoke('sync_now').catch(() => {}), 1500); }
async function invoke(cmd, args) {
  try {
    const r = await rawInvoke(cmd, args);
    if (CHANGES.has(cmd)) syncSoon();
    return r;
  } catch (e) {
    // Something encrypted and the master password hasn't been entered: ask, then retry.
    if (e === 'LOCKED' && cmd !== 'unlock' && !S.unlocking) {
      if (await ensureUnlocked()) return invoke(cmd, args);
      throw 'Encrypted folders are locked.';
    }
    throw e;
  }
}
window.addEventListener('error', (e) => { invoke('js_log', { msg: `${e.message} @ ${e.filename}:${e.lineno}:${e.colno}` }).catch(() => {}); });
window.addEventListener('unhandledrejection', (e) => { invoke('js_log', { msg: `unhandled: ${e.reason && (e.reason.stack || e.reason)}` }).catch(() => {}); });
const appWin = T.window.getCurrentWindow();

// ---------------------------------------------------------------- icons
const I = {
  lock: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4.5" y="10.5" width="15" height="10" rx="2"/><path d="M8 10.5V7.5a4 4 0 0 1 8 0v3"/></svg>',
  share: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="8" r="3.2"/><path d="M3.5 19c.6-3 2.8-4.8 5.5-4.8s4.9 1.8 5.5 4.8"/><circle cx="17" cy="9.5" r="2.4"/><path d="M15.8 14.4c2.3.1 4 1.6 4.6 4.1"/></svg>',
  menu: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h16"/></svg>',
  plus: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>',
  search: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/></svg>',
  goback: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7"/><path d="M3 4v4.5h4.5"/><path d="M12 7.5V12l3 2"/></svg>',
  eye: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/></svg>',
  dots: '<svg viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>',
  noteNew: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M12 11v6M9 14h6"/></svg>',
  folderNew: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M12 10.5v5M9.5 13h5"/></svg>',
  collapse: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m7 15 5-5 5 5"/><path d="M5 19h14M5 5h14"/></svg>',
  chev: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>',
  folder: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M3 7a2 2 0 0 1 2-2h4.2a1 1 0 0 1 .7.3L12 7.4h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" opacity=".9"/></svg>',
  note: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M8.5 13h7M8.5 16.5h5"/></svg>',
  star: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="m12 3 2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z"/></svg>',
  trash: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3"/></svg>',
  x: '<svg class="x" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>',
  up: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 15 6-6 6 6"/></svg>',
  down: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>',
};

const THEMES = [
  { id: 'atomic-light', name: 'Atomic Light', c: ['#F2F4F0', '#FBFBF9', '#14181F', '#0B7A70'] },
  { id: 'atomic-dark', name: 'Atomic Dark', c: ['#181D25', '#14181F', '#E6EAF0', '#2EC4B6'] },
  { id: 'midnight', name: 'Midnight', c: ['#122038', '#0F1A2E', '#D8E1F0', '#6CA8FF'] },
  { id: 'ember', name: 'Ember', c: ['#241F1B', '#1E1A17', '#EDE3D6', '#F2A541'] },
  { id: 'paper', name: 'Paper', c: ['#F0E7D6', '#F8F2E6', '#3B3024', '#A3542A'] },
];

const TEXT_EXTS = ['txt', 'md', 'markdown', 'text', 'log', 'csv', 'json', 'ini', 'cfg', 'conf', 'yaml', 'yml', 'xml', 'html', 'htm', 'css', 'js', 'ts', 'py', 'rs', 'sh', 'bat', 'ps1', 'c', 'h', 'cpp', 'java', 'toml', 'srt', 'nfo'];

// ---------------------------------------------------------------- state
const S = {
  items: new Map(),
  kids: new Map(),          // parentKey -> [ids] sorted for display (excludes trashed)
  tabs: [],                 // see openTab
  active: null,             // active note id
  selected: null,           // tree selection
  closedStack: [],
  trashOpen: false,
  ui: {
    theme: 'atomic-light', sidebarOpen: true, sidebarWidth: 280, font: 'mono',
    fontSize: 15, wrap: true, sort: 'manual', spellcheck: false, autoLock: 0,
  },
  find: { open: false, rep: false, cse: false },
  dragId: null,
  locked: false,
  encEnabled: false,
  vault: { exists: false, unlocked: false, encItems: 0 },
  srv: { connected: false, info: { state: 'off', requests: [] } },
  lk: { tab: null, timer: null, typed: false, busy: false },
  lastActive: Date.now(),
};

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const pkey = (p) => (p == null ? 'root' : String(p));
const debounce = (fn, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };
const errMsg = (e) => (typeof e === 'string' ? e : (e && e.message) || String(e));
function fmtWait(secs) {
  if (secs < 60) return `${secs} second${secs === 1 ? '' : 's'}`;
  const m = Math.floor(secs / 60), r = secs % 60;
  return r ? `${m}:${String(r).padStart(2, '0')}` : `${m} minute${m === 1 ? '' : 's'}`;
}
// Password errors from the engine: "WAIT:<secs>" (locked out) or "WRONG:<tries left>".
function pwError(e) {
  const m = errMsg(e);
  if (m.startsWith('WAIT:')) return { wait: +m.slice(5) || 1 };
  if (m.startsWith('WRONG:')) {
    const n = +m.slice(6);
    return { msg: `Wrong password. ${n} more ${n === 1 ? 'try' : 'tries'} before you have to wait.` };
  }
  return { msg: m };
}

// ---------------------------------------------------------------- toast
let toastTimer;
function toast(msg, action) {
  const el = $('#toast');
  el.innerHTML = `<span>${esc(msg)}</span>`;
  if (action) {
    const b = document.createElement('button');
    b.textContent = action.label;
    b.onclick = () => { el.classList.remove('show'); action.run(); };
    el.appendChild(b);
  }
  el.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), action ? 6000 : 2600);
}
function fail(e) {
  console.error(e);
  const m = errMsg(e);
  if (m === 'LOCKED') return toast('Encrypted folders are locked.');
  if (m === 'NEED_VAULT') return toast('Set a master password first (Settings > Password).');
  const pe = pwError(e);
  toast(pe.wait ? `Too many wrong passwords. Try again in ${fmtWait(pe.wait)}.` : pe.msg);
}

// ---------------------------------------------------------------- settings
async function loadSettings() {
  const s = await invoke('get_settings');
  if (s.ui) { try { Object.assign(S.ui, JSON.parse(s.ui)); } catch {} }
  return s;
}
const saveUi = debounce(() => invoke('set_setting', { key: 'ui', value: JSON.stringify(S.ui) }).catch(fail), 300);
const saveSession = debounce(() => {
  if (S.locked) return;
  const session = { tabs: S.tabs.filter((t) => !t.preview).map((t) => t.id), active: S.active, trashOpen: S.trashOpen };
  invoke('set_setting', { key: 'session', value: JSON.stringify(session) }).catch(() => {});
}, 400);

function applyUi() {
  const b = document.body;
  b.dataset.theme = S.ui.theme;
  b.classList.toggle('wrap', !!S.ui.wrap);
  b.classList.toggle('sidebar-closed', !S.ui.sidebarOpen);
  $('#btn-sidebar').classList.toggle('on', !!S.ui.sidebarOpen);
  const r = document.documentElement.style;
  r.setProperty('--sidebar-w', `${S.ui.sidebarWidth}px`);
  r.setProperty('--editor-size', `${S.ui.fontSize}px`);
  r.setProperty('--editor-font', S.ui.font === 'sans' ? 'var(--ui-font)' : S.ui.font === 'serif' ? 'var(--serif)' : 'var(--mono)');
  for (const t of S.tabs) {
    t.ta.spellcheck = !!S.ui.spellcheck;
    t.ta.wrap = S.ui.wrap ? 'soft' : 'off';
  }
}
function setUi(k, v) { S.ui[k] = v; applyUi(); saveUi(); }

// ---------------------------------------------------------------- tree data
async function loadTree() {
  const list = await invoke('get_tree');
  S.items = new Map(list.map((it) => [it.id, it]));
  rebuildKids();
}
function rebuildKids() {
  S.kids = new Map();
  for (const it of S.items.values()) {
    if (it.trashed) continue;
    const k = pkey(it.parent_id);
    if (!S.kids.has(k)) S.kids.set(k, []);
    S.kids.get(k).push(it.id);
  }
  const mode = S.ui.sort;
  const coll = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  for (const arr of S.kids.values()) {
    arr.sort((a, b) => {
      const A = S.items.get(a), B = S.items.get(b);
      if (A.kind !== B.kind) return A.kind === 'folder' ? -1 : 1;
      if (mode === 'alpha') return coll.compare(A.title, B.title);
      if (mode === 'updated') return B.updated - A.updated;
      return A.sort - B.sort || A.id - B.id;
    });
  }
}
function isHidden(id) {
  let cur = S.items.get(id), n = 0;
  while (cur && n++ < 10000) {
    if (cur.trashed) return true;
    cur = cur.parent_id == null ? null : S.items.get(cur.parent_id);
  }
  return !S.items.has(id);
}
function ancestors(id) {
  const out = [];
  let cur = S.items.get(id);
  let n = 0;
  while (cur && cur.parent_id != null && n++ < 10000) {
    cur = S.items.get(cur.parent_id);
    if (cur) out.unshift(cur);
  }
  return out;
}
function pathOf(id) { return ancestors(id).map((a) => a.title).join(' › '); }
function descendantIds(id) {
  const out = [id];
  for (let i = 0; i < out.length; i++) for (const it of S.items.values()) if (it.parent_id === out[i]) out.push(it.id);
  return out;
}
function contextFolder() {
  const pick = (id) => {
    const it = id != null && S.items.get(id);
    if (!it || isHidden(id)) return null;
    const f = it.kind === 'folder' ? it.id : it.parent_id;
    const fi = f != null && S.items.get(f);
    if (!fi || fi.virtual || fi.locked || fi.perm === 'view') return null;
    return f;
  };
  if (S.selected != null && S.ui.sidebarOpen) return pick(S.selected);
  if (S.active != null) return pick(S.active);
  return null;
}

// ---------------------------------------------------------------- tree render
// Top of an encrypted folder (the one to unlock / remove encryption from).
function encTop(it) { if (!it || !it.enc) return false; const p = it.parent_id != null && S.items.get(it.parent_id); return !(p && p.enc); }
function rowHtml(it, depth, opts = {}) {
  const folder = it.kind === 'folder';
  const open = folder && it.expanded && !opts.flat && !it.locked;
  const cls = ['row', folder ? 'folder' : 'note'];
  if (it.enc) cls.push('enc');
  if (it.locked) cls.push('locked');
  if (it.virtual) cls.push('virtual');
  if (it.share_id != null) cls.push('shared-in');
  if (open) cls.push('expanded');
  if (S.selected === it.id && !opts.pinned) cls.push('sel');
  if (!folder && S.tabs.some((t) => t.id === it.id)) cls.push('open-note');
  const kidsN = folder ? (S.kids.get(pkey(it.id)) || []).length : 0;
  const pad = 6 + depth * 16;
  let meta = opts.trash ? `<span class="meta">${folder ? 'folder' : ''}</span>`
    : (folder && !open && kidsN && !it.locked ? `<span class="meta">${kidsN}</span>` : '');
  if (it.parent_id === -1) meta = `<span class="meta">${esc(it.owner || '')}${it.perm === 'view' ? ' · view only' : ''}</span>`;
  const drag = !opts.trash && !it.virtual && it.parent_id !== -1 && !it.locked;
  const ico = it.virtual ? I.share : (it.locked || encTop(it)) ? I.lock : folder ? I.folder : I.note;
  const tip = it.locked ? 'Encrypted: click to unlock' : encTop(it) ? 'Encrypted folder' : it.parent_id === -1 ? `Shared by ${it.owner}${it.perm === 'view' ? ' (view only)' : ''}` : '';
  return `<div class="${cls.join(' ')}" data-id="${it.id}" ${opts.pinned ? 'data-pinned="1"' : ''} ${opts.trash ? 'data-trash="1"' : ''} draggable="${drag}" style="padding-left:${pad}px"${tip ? ` title="${esc(tip)}"` : ''}>`
    + `<span class="twisty">${folder && !opts.flat && !it.locked ? I.chev : ''}</span>`
    + `<span class="ico">${ico}</span>`
    + `<span class="name">${esc(it.title)}</span>`
    + (it.shared ? `<span class="share-mark" title="Shared">${I.share}</span>` : '')
    + (it.pinned && !opts.pinned ? `<span class="pin-mark" title="Pinned">${I.star}</span>` : '')
    + meta + '</div>';
}
function renderTree() {
  const tree = $('#tree');
  const scroll = tree.scrollTop;
  const parts = [];
  const pinned = [...S.items.values()].filter((it) => it.pinned && !isHidden(it.id))
    .sort((a, b) => a.title.localeCompare(b.title));
  if (pinned.length) {
    parts.push(`<div class="sec">${''}<span>Pinned</span></div>`);
    for (const it of pinned) parts.push(rowHtml(it, 0, { pinned: true, flat: true }));
  }
  parts.push('<div class="sec" data-sec="root"><span>Notes</span></div>');
  const walk = (parent, depth) => {
    for (const id of S.kids.get(pkey(parent)) || []) {
      const it = S.items.get(id);
      parts.push(rowHtml(it, depth));
      if (it.kind === 'folder' && it.expanded && !it.locked) walk(id, depth + 1);
    }
  };
  const rootKids = S.kids.get('root') || [];
  if (!rootKids.length) parts.push('<div class="tree-empty">No notes yet. Press Ctrl+N to start one.</div>');
  walk(null, 0);
  const trashed = [...S.items.values()].filter((it) => it.trashed).sort((a, b) => (b.trashed_at || 0) - (a.trashed_at || 0));
  parts.push(`<div class="sec clickable" data-sec="trash"><span class="twisty" style="transform:rotate(${S.trashOpen ? 90 : 0}deg)">${I.chev}</span><span>Trash${trashed.length ? ` (${trashed.length})` : ''}</span></div>`);
  if (S.trashOpen) {
    if (!trashed.length) parts.push('<div class="tree-empty">Trash is empty.</div>');
    for (const it of trashed) parts.push(rowHtml(it, 0, { trash: true, flat: true }));
  }
  tree.innerHTML = parts.join('');
  tree.scrollTop = scroll;
}
const renderTreeSoon = debounce(renderTree, 60);

function revealInTree(id) {
  for (const a of ancestors(id)) if (!a.expanded) { a.expanded = true; invoke('set_expanded', { id: a.id, expanded: true }).catch(() => {}); }
  if (!S.ui.sidebarOpen) setUi('sidebarOpen', true);
  S.selected = id;
  renderTree();
  const row = $(`#tree .row[data-id="${id}"]:not([data-pinned])`);
  if (row) row.scrollIntoView({ block: 'nearest' });
}

// ---------------------------------------------------------------- tabs & editors
function tabById(id) { return S.tabs.find((t) => t.id === id); }
function activeTab() { return tabById(S.active); }

async function openNote(id, { preview = false, focus = true } = {}) {
  const it = S.items.get(id);
  if (!it || it.kind !== 'note') return;
  let tab = tabById(id);
  if (!tab) {
    const prev = S.tabs.find((t) => t.preview);
    if (preview && prev && !prev.dirty) closeTab(prev.id, { silent: true });
    tab = createTab(id, preview);
    const ai = S.tabs.findIndex((t) => t.id === S.active);
    if (ai >= 0) S.tabs.splice(ai + 1, 0, tab); else S.tabs.push(tab);
  } else if (!preview && tab.preview) {
    tab.preview = false;
  }
  await activate(id, focus);
}

function createTab(id, preview) {
  const ta = document.createElement('textarea');
  ta.className = 'editor';
  ta.spellcheck = !!S.ui.spellcheck;
  ta.wrap = S.ui.wrap ? 'soft' : 'off';
  ta.placeholder = 'Start typing…';
  ta.hidden = true;
  const pv = document.createElement('div');
  pv.className = 'preview';
  pv.tabIndex = 0;
  pv.hidden = true;
  $('#editors').append(ta, pv);
  const it = S.items.get(id);
  const mode = it && it.view === 'preview' ? 'preview' : 'edit';
  const tab = { id, ta, pv, preview, loaded: false, dirty: false, saving: null, timer: null, mode, error: false };
  ta.addEventListener('input', () => onEdit(tab));
  ta.addEventListener('keydown', (e) => editorKeys(e, tab));
  ta.addEventListener('keyup', updateStatusSoon);
  ta.addEventListener('click', updateStatusSoon);
  ta.addEventListener('select', updateStatusSoon);
  ta.addEventListener('blur', () => { if (tab.dirty) saveTab(tab); });
  pv.addEventListener('click', (e) => previewClick(e, tab));
  return tab;
}

async function loadTab(tab) {
  if (tab.loaded) return;
  try {
    tab.ta.value = await invoke('get_note', { id: tab.id });
    tab.ta.setSelectionRange(0, 0);
    tab.loaded = true;
    const it = S.items.get(tab.id);
    tab.updated = it ? it.updated : 0;
    if (it && it.share_id != null) { tab.perm = it.perm; tab.owner = it.owner; tab.mode = it.view === 'preview' ? 'preview' : 'edit'; }
    applyReadOnly(tab);
  } catch (e) { fail(e); }
}

async function activate(id, focus = true) {
  const tab = tabById(id);
  if (!tab) return;
  const cur = activeTab();
  if (cur && cur !== tab && cur.dirty) saveTab(cur);
  await loadTab(tab);
  S.active = id;
  for (const t of S.tabs) {
    const on = t === tab;
    t.ta.hidden = !on || t.mode !== 'edit';
    t.pv.hidden = !on || t.mode !== 'preview';
  }
  if (tab.mode === 'preview') renderPreview(tab);
  $('#empty').hidden = true;
  if (S.selected !== id && S.items.has(id)) S.selected = id;
  renderTabs();
  renderTree();
  updateTitle();
  updateStatus();
  if (S.find.open) runFind(false);
  if (focus) (tab.mode === 'edit' ? tab.ta : tab.pv).focus({ preventScroll: true });
  lockOpen(tab);
  const el = $(`.tab[data-id="${id}"]`);
  if (el) el.scrollIntoView({ inline: 'nearest', block: 'nearest' });
  saveSession();
}

function closeTab(id, { silent = false } = {}) {
  const i = S.tabs.findIndex((t) => t.id === id);
  if (i < 0) return;
  const tab = S.tabs[i];
  if (tab.dirty) saveTab(tab).then(() => lockRelease(tab)); else lockRelease(tab);
  tab.ta.remove();
  tab.pv.remove();
  S.tabs.splice(i, 1);
  if (!silent && !tab.preview) { S.closedStack.push(id); if (S.closedStack.length > 30) S.closedStack.shift(); }
  if (S.active === id) {
    S.active = null;
    const next = S.tabs[i] || S.tabs[i - 1];
    if (next && !silent) activate(next.id);
  }
  if (!S.tabs.length) showEmpty();
  renderTabs();
  if (!silent) renderTree();
  saveSession();
}
function showEmpty() {
  S.active = null;
  $('#empty').hidden = false;
  updateTitle();
  updateStatus();
}

function renderTabs() {
  $('#tabs').innerHTML = S.tabs.map((t) => {
    const it = S.items.get(t.id);
    const cls = ['tab'];
    if (t.id === S.active) cls.push('active');
    if (t.preview) cls.push('is-preview');
    if (t.dirty) cls.push('dirty');
    return `<div class="${cls.join(' ')}" data-id="${t.id}" draggable="true" title="${esc(pathOf(t.id) ? pathOf(t.id) + ' › ' : '')}${esc(it ? it.title : '')}">`
      + `<span class="t-name">${esc(it ? it.title : '…')}</span>`
      + `<button class="t-close" title="Close (Ctrl+W)">${I.x}</button></div>`;
  }).join('');
}

function updateTitle() {
  const it = S.active != null && S.items.get(S.active);
  const t = it ? `${it.title} — Atomic Notepad` : 'Atomic Notepad';
  document.title = t;
  appWin.setTitle(t).catch(() => {});
}

// ---------------------------------------------------------------- saving
function onEdit(tab) {
  if (tab.ta.readOnly) return;
  S.lk.typed = true;
  if (tab.preview) { tab.preview = false; saveSession(); }
  if (!tab.dirty) { tab.dirty = true; renderTabs(); }
  setSaveStatus('Editing…', '');
  clearTimeout(tab.timer);
  tab.timer = setTimeout(() => saveTab(tab), 700);
  updateStatusSoon();
  if (S.find.open) runFindSoon();
}

async function saveTab(tab) {
  clearTimeout(tab.timer);
  if (!tab.loaded) return;
  if (tab.saving) { await tab.saving; if (!tab.dirty) return; }
  const content = tab.ta.value;
  tab.dirty = false;
  if (tab.id === S.active) setSaveStatus('Saving…', 'saving');
  tab.saving = invoke('save_note', { id: tab.id, content }).then((res) => {
    tab.error = false;
    const it = S.items.get(tab.id);
    tab.updated = res.updated;
    if (it) {
      const renamed = it.title !== res.title;
      it.title = res.title;
      it.updated = res.updated;
      if (renamed || S.ui.sort !== 'manual') { rebuildKids(); renderTreeSoon(); if (renamed) updateTitle(); }
    }
    if (tab.ta.value !== content) tab.dirty = true;
    renderTabs();
    if (tab.id === S.active) setSaveStatus(tab.dirty ? 'Editing…' : 'Saved', '');
  }).catch((e) => {
    tab.dirty = true;
    tab.error = true;
    renderTabs();
    if (tab.id === S.active) setSaveStatus('Not saved', 'error');
    fail(e);
  }).finally(() => { tab.saving = null; });
  await tab.saving;
}
async function saveAll() {
  for (const t of S.tabs) if (t.dirty || t.saving) await saveTab(t);
}
function setSaveStatus(text, cls) {
  const el = $('#st-save');
  el.textContent = text;
  el.className = cls;
}

// ---------------------------------------------------------------- status bar
function updateStatus() {
  const tab = activeTab();
  if (!tab) {
    setSaveStatus('', '');
    $('#st-crumb').textContent = '';
    $('#st-pos').textContent = '';
    const nn = [...S.items.values()].filter((i) => i.kind === 'note' && !isHidden(i.id)).length;
    $('#st-count').textContent = `${nn.toLocaleString()} note${nn === 1 ? '' : 's'}`;
    $('#st-mode').textContent = '';
    $('#btn-preview').classList.remove('on');
    return;
  }
  const v = tab.ta.value;
  const pos = tab.ta.selectionStart;
  const before = v.slice(0, pos);
  const ln = (before.match(/\n/g) || []).length + 1;
  const col = pos - before.lastIndexOf('\n');
  const selLen = Math.abs(tab.ta.selectionEnd - tab.ta.selectionStart);
  $('#st-pos').textContent = tab.mode === 'edit' ? `Ln ${ln}, Col ${col}${selLen ? ` (${selLen} selected)` : ''}` : '';
  const words = v.length > 2_000_000 ? '—' : (v.match(/\S+/g) || []).length.toLocaleString();
  $('#st-count').textContent = `${words} words · ${v.length.toLocaleString()} chars`;
  $('#st-mode').textContent = tab.mode === 'preview' ? 'Preview' : (S.ui.wrap ? 'Wrap' : 'No wrap');
  const p = pathOf(tab.id);
  $('#st-crumb').textContent = p;
  if (!tab.saving) setSaveStatus(tab.error ? 'Not saved' : tab.dirty ? 'Editing…' : 'Saved', tab.error ? 'error' : '');
  $('#btn-preview').classList.toggle('on', tab.mode === 'preview');
}
const updateStatusSoon = debounce(updateStatus, 80);

// ---------------------------------------------------------------- editor keys
function insertText(ta, text) {
  ta.focus();
  if (!document.execCommand('insertText', false, text)) {
    ta.setRangeText(text, ta.selectionStart, ta.selectionEnd, 'end');
    ta.dispatchEvent(new Event('input'));
  }
}
function editorKeys(e, tab) {
  const ta = tab.ta;
  if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && !e.metaKey) {
    e.preventDefault();
    const { selectionStart: s, selectionEnd: en, value } = ta;
    if (s !== en && value.slice(s, en).includes('\n')) {
      // indent / outdent selected lines
      const ls = value.lastIndexOf('\n', s - 1) + 1;
      const block = value.slice(ls, en);
      const out = e.shiftKey ? block.replace(/^(\t| {1,4})/gm, '') : block.replace(/^/gm, '\t');
      ta.setSelectionRange(ls, en);
      insertText(ta, out);
      ta.setSelectionRange(ls, ls + out.length);
    } else if (!e.shiftKey) insertText(ta, '\t');
    return;
  }
  if (e.key === 'Enter' && !e.ctrlKey && !e.shiftKey && !e.altKey) {
    // continue lists: "- ", "* ", "1. ", "- [ ] "
    const { selectionStart: s, value } = ta;
    const ls = value.lastIndexOf('\n', s - 1) + 1;
    const line = value.slice(ls, s);
    const m = line.match(/^(\s*)([-*+]|\d+[.)])(\s+)(\[[ xX]\]\s+)?(.*)$/);
    if (m && s === ta.selectionEnd) {
      e.preventDefault();
      if (!m[5].trim() ) { // empty item: end the list
        ta.setSelectionRange(ls, s);
        insertText(ta, '');
        return;
      }
      let bullet = m[2];
      if (/^\d/.test(bullet)) bullet = `${parseInt(bullet, 10) + 1}${bullet.slice(-1)}`;
      insertText(ta, `\n${m[1]}${bullet}${m[3]}${m[4] ? '[ ] ' : ''}`);
    }
  }
}

// ---------------------------------------------------------------- markdown preview
marked.setOptions({ gfm: true, breaks: true });
function renderPreview(tab) {
  const html = DOMPurify.sanitize(marked.parse(tab.ta.value || ''), { ADD_ATTR: ['target'] });
  tab.pv.innerHTML = html || '<p style="color:var(--faint)">Nothing to preview yet.</p>';
  $$('input[type=checkbox]', tab.pv).forEach((cb, i) => { cb.disabled = false; cb.dataset.idx = i; });
}
function taskPositions(text) {
  const out = [];
  let inFence = false;
  let off = 0;
  for (const line of text.split('\n')) {
    if (/^\s*(```|~~~)/.test(line)) inFence = !inFence;
    else if (!inFence) {
      const m = line.match(/^(\s*(?:[-*+]|\d+[.)])\s+)\[([ xX])\]/);
      if (m) out.push(off + m[1].length + 1);
    }
    off += line.length + 1;
  }
  return out;
}
function previewClick(e, tab) {
  const a = e.target.closest('a');
  if (a) {
    e.preventDefault();
    const href = a.getAttribute('href') || '';
    if (/^(https?:|mailto:)/i.test(href)) invoke('open_link', { url: href }).catch(fail);
    return;
  }
  const cb = e.target.closest('input[type=checkbox]');
  if (cb) {
    const pos = taskPositions(tab.ta.value)[+cb.dataset.idx];
    if (pos == null) return;
    const v = tab.ta.value;
    tab.ta.value = v.slice(0, pos) + (v[pos] === ' ' ? 'x' : ' ') + v.slice(pos + 1);
    onEdit(tab);
  }
}
function togglePreview() {
  const tab = activeTab();
  if (!tab) return;
  if (tab.perm) return toast(`Only ${tab.owner} can change how this note is shown.`);
  tab.mode = tab.mode === 'edit' ? 'preview' : 'edit';
  // remember this note's view for next time
  const it = S.items.get(tab.id);
  if (it) it.view = tab.mode;
  invoke('set_view', { id: tab.id, view: tab.mode }).catch(() => {});
  if (tab.mode === 'preview') { renderPreview(tab); closeFind(); }
  tab.ta.hidden = tab.mode !== 'edit';
  tab.pv.hidden = tab.mode !== 'preview';
  (tab.mode === 'edit' ? tab.ta : tab.pv).focus();
  updateStatus();
}

// ---------------------------------------------------------------- find / replace
function openFind(withReplace) {
  const tab = activeTab();
  if (!tab) return;
  if (tab.mode !== 'edit') togglePreview();
  S.find.open = true;
  S.find.rep = withReplace || S.find.rep && withReplace !== false;
  $('#findbar').hidden = false;
  $('#f-rep-row').hidden = !S.find.rep;
  $('#f-toggle-rep').innerHTML = S.find.rep ? I.down : I.chev;
  const sel = tab.ta.value.slice(tab.ta.selectionStart, tab.ta.selectionEnd);
  if (sel && !sel.includes('\n') && sel.length < 200) $('#f-find').value = sel;
  const inp = withReplace && $('#f-find').value ? $('#f-rep') : $('#f-find');
  inp.focus();
  inp.select();
  runFind(false);
}
function closeFind() {
  if (!S.find.open) return;
  S.find.open = false;
  $('#findbar').hidden = true;
  const t = activeTab();
  if (t && t.mode === 'edit') t.ta.focus();
}
function findMatches() {
  const tab = activeTab();
  const q = $('#f-find').value;
  if (!tab || !q) return [];
  const hay = S.find.cse ? tab.ta.value : tab.ta.value.toLowerCase();
  const needle = S.find.cse ? q : q.toLowerCase();
  const out = [];
  let i = 0;
  while ((i = hay.indexOf(needle, i)) !== -1 && out.length < 100000) { out.push(i); i += needle.length || 1; }
  return out;
}
function scrollToOffset(ta, offset) {
  // Measure where the offset falls using a mirror element with the same layout.
  const m = document.createElement('div');
  const cs = getComputedStyle(ta);
  for (const p of ['fontFamily', 'fontSize', 'lineHeight', 'paddingLeft', 'paddingRight', 'paddingTop', 'letterSpacing', 'tabSize', 'whiteSpace', 'overflowWrap', 'wordBreak'])
    m.style[p] = cs[p];
  m.style.position = 'absolute';
  m.style.visibility = 'hidden';
  m.style.width = `${ta.clientWidth}px`;
  m.style.boxSizing = 'border-box';
  m.textContent = ta.value.slice(0, offset);
  const mark = document.createElement('span');
  mark.textContent = '​';
  m.appendChild(mark);
  document.body.appendChild(m);
  const top = mark.offsetTop;
  const left = mark.offsetLeft;
  m.remove();
  if (top < ta.scrollTop + 20 || top > ta.scrollTop + ta.clientHeight - 60) ta.scrollTop = Math.max(0, top - ta.clientHeight / 3);
  if (!S.ui.wrap) {
    if (left < ta.scrollLeft || left > ta.scrollLeft + ta.clientWidth - 80) ta.scrollLeft = Math.max(0, left - ta.clientWidth / 2);
  }
}
function selectRange(ta, s, e) {
  ta.setSelectionRange(s, e);
  scrollToOffset(ta, s);
  updateStatusSoon();
}
function runFind(move, back = false) {
  const tab = activeTab();
  const q = $('#f-find').value;
  const ms = findMatches();
  const inp = $('#f-find');
  inp.classList.toggle('nomatch', !!q && !ms.length);
  if (!tab || !q || !ms.length) { $('#f-count').textContent = q ? 'No results' : ''; return; }
  const ta = tab.ta;
  const cur = ta.selectionStart;
  let idx;
  if (!move) idx = ms.findIndex((p) => p >= Math.min(cur, ta.selectionEnd));
  else if (back) { idx = -1; for (let k = ms.length - 1; k >= 0; k--) if (ms[k] < cur) { idx = k; break; } if (idx < 0) idx = ms.length - 1; }
  else { idx = ms.findIndex((p) => p > cur || (p === cur && ta.selectionEnd === cur)); }
  if (idx < 0) idx = 0;
  selectRange(ta, ms[idx], ms[idx] + q.length);
  $('#f-count').textContent = `${idx + 1} of ${ms.length.toLocaleString()}`;
}
const runFindSoon = debounce(() => { if (S.find.open) { const ms = findMatches(); $('#f-count').textContent = $('#f-find').value ? (ms.length ? `${ms.length.toLocaleString()} found` : 'No results') : ''; } }, 200);
function replaceOne() {
  const tab = activeTab();
  if (!tab) return;
  const q = $('#f-find').value;
  if (!q) return;
  const ta = tab.ta;
  const sel = ta.value.slice(ta.selectionStart, ta.selectionEnd);
  const same = S.find.cse ? sel === q : sel.toLowerCase() === q.toLowerCase();
  if (same) insertText(ta, $('#f-rep').value);
  runFind(true);
  $('#f-rep').focus();
}
function replaceAll() {
  const tab = activeTab();
  const q = $('#f-find').value;
  if (!tab || !q) return;
  const ms = findMatches();
  if (!ms.length) return toast('No matches');
  const r = $('#f-rep').value;
  let out = '';
  let last = 0;
  const v = tab.ta.value;
  for (const p of ms) { out += v.slice(last, p) + r; last = p + q.length; }
  out += v.slice(last);
  tab.ta.setSelectionRange(0, v.length);
  insertText(tab.ta, out);
  tab.ta.setSelectionRange(0, 0);
  toast(`Replaced ${ms.length.toLocaleString()} ${ms.length === 1 ? 'match' : 'matches'}`);
  runFind(false);
}

// ---------------------------------------------------------------- item actions
async function newNote(parent = contextFolder()) {
  try {
    const it = await invoke('create_item', { parentId: parent, kind: 'note', title: null });
    S.items.set(it.id, it);
    if (parent != null && S.items.get(parent)) S.items.get(parent).expanded = true;
    rebuildKids();
    S.selected = it.id;
    await openNote(it.id);
  } catch (e) { fail(e); }
}
async function newFolder(parent = contextFolder()) {
  const pit = parent != null && S.items.get(parent);
  const inEnc = !!(pit && pit.enc);
  const inShare = !!(pit && pit.share_id != null);
  const m = openModal(`<div class="m-head"><h2>New folder</h2></div>
    <div class="m-body"><label class="fld-lbl">Name</label><input class="field" id="nf-name" value="New folder" spellcheck="false">
      ${inEnc ? `<div class="hint" style="padding-top:10px">${I.lock} It goes inside an encrypted folder, so it’s encrypted too.</div>`
        : inShare ? '' : `<label class="chk" style="margin-top:12px"><input type="checkbox" id="nf-enc"> Encrypt this folder
          <span class="sub">Only this app can open it, with your master password. On the server it’s stored locked.</span></label>`}</div>
    <div class="m-foot"><button class="btn" data-close>Cancel</button><button class="btn primary" data-a="ok">Create</button></div>`, 'narrow');
  const name = $('#nf-name', m);
  setTimeout(() => { name.focus(); name.select(); }, 30);
  $$('[data-close]', m).forEach((b) => { b.onclick = closeModal; });
  const go = async () => {
    const title = name.value.trim() || 'New folder';
    const enc = $('#nf-enc', m) && $('#nf-enc', m).checked;
    closeModal();
    try {
      if (enc && !(await ensureVault())) return;
      const it = await invoke('create_item', { parentId: parent, kind: 'folder', title });
      if (enc) await invoke('encrypt_item', { id: it.id });
      await loadTree();
      revealInTree(it.id);
      if (enc) toast(`“${title}” is encrypted.`);
    } catch (e) { fail(e); }
  };
  $('[data-a="ok"]', m).onclick = go;
  name.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); go(); } });
}
function startRename(id) {
  const it = S.items.get(id);
  if (!it) return;
  if (!S.ui.sidebarOpen) setUi('sidebarOpen', true);
  revealInTree(id);
  const row = $(`#tree .row[data-id="${id}"]:not([data-pinned]):not([data-trash])`);
  if (!row) return;
  const name = $('.name', row);
  const inp = document.createElement('input');
  inp.className = 'rename';
  inp.value = it.title;
  inp.spellcheck = false;
  name.replaceWith(inp);
  row.draggable = false;
  inp.focus();
  const dot = it.kind === 'note' ? it.title.lastIndexOf('.') : -1;
  inp.setSelectionRange(0, dot > 0 ? dot : it.title.length);
  let done = false;
  const finish = async (commit) => {
    if (done) return;
    done = true;
    const v = inp.value.trim();
    if (commit && v && v !== it.title) {
      try {
        const up = await invoke('rename_item', { id, title: v });
        Object.assign(it, up);
        rebuildKids();
        renderTabs();
        updateTitle();
      } catch (e) { fail(e); }
    }
    renderTree();
    $('#tree').focus();
  };
  inp.addEventListener('keydown', (e) => {
    e.stopPropagation();
    if (e.key === 'Enter') finish(true);
    if (e.key === 'Escape') finish(false);
  });
  inp.addEventListener('blur', () => finish(true));
  inp.addEventListener('mousedown', (e) => e.stopPropagation());
  inp.addEventListener('click', (e) => e.stopPropagation());
}
async function trashItem(id) {
  const it = S.items.get(id);
  if (!it) return;
  const ids = new Set(descendantIds(id));
  for (const t of [...S.tabs]) if (ids.has(t.id)) { await saveTab(t); closeTab(t.id, { silent: true }); }
  if (!S.tabs.length) showEmpty(); else if (S.active == null) activate(S.tabs[0].id, false);
  try {
    await invoke('trash_item', { id });
    it.trashed = true; it.trashed_at = Date.now(); it.pinned = false;
    if (ids.has(S.selected)) S.selected = it.parent_id;
    rebuildKids();
    renderTree();
    renderTabs();
    toast(`“${it.title}” moved to Trash`, { label: 'Undo', run: () => restoreItem(id) });
  } catch (e) { fail(e); }
}
async function restoreItem(id) {
  try {
    await invoke('restore_item', { id });
    await loadTree();
    revealInTree(id);
  } catch (e) { fail(e); }
}
async function deleteForever(id) {
  const it = S.items.get(id);
  if (!it) return;
  if (!(await confirmBox('Delete forever?', `“${it.title}”${it.kind === 'folder' ? ' and everything in it' : ''} will be permanently deleted. This can’t be undone.`, 'Delete forever', true))) return;
  try { await invoke('delete_forever', { id }); await loadTree(); renderTree(); } catch (e) { fail(e); }
}
async function emptyTrash() {
  const n = [...S.items.values()].filter((i) => i.trashed).length;
  if (!n) return toast('Trash is already empty');
  if (!(await confirmBox('Empty Trash?', `${n} item${n === 1 ? '' : 's'} in the Trash will be permanently deleted. This can’t be undone.`, 'Empty Trash', true))) return;
  try { await invoke('empty_trash'); await loadTree(); renderTree(); toast('Trash emptied'); } catch (e) { fail(e); }
}
async function togglePin(id) {
  const it = S.items.get(id);
  if (!it) return;
  try { await invoke('set_pinned', { id, pinned: !it.pinned }); it.pinned = !it.pinned; renderTree(); } catch (e) { fail(e); }
}
async function duplicate(id) {
  const tab = tabById(id);
  if (tab) await saveTab(tab);
  try { const it = await invoke('duplicate_item', { id }); await loadTree(); revealInTree(it.id); } catch (e) { fail(e); }
}
async function toggleFolder(id, force) {
  const it = S.items.get(id);
  if (it && it.locked) { if (await ensureUnlocked()) { const u = S.items.get(id); if (u && !u.expanded) toggleFolder(id, true); } return; }
  if (!it || it.kind !== 'folder') return;
  it.expanded = force ?? !it.expanded;
  renderTree();
  invoke('set_expanded', { id, expanded: it.expanded }).catch(() => {});
}
async function collapseAll() {
  for (const it of S.items.values()) it.expanded = false;
  renderTree();
  invoke('collapse_all').catch(fail);
}

// ---------------------------------------------------------------- file actions
async function openTextFile() {
  try {
    const it = await invoke('open_file_as_note', { parentId: contextFolder() });
    if (!it) return;
    S.items.set(it.id, it);
    rebuildKids();
    await openNote(it.id);
    revealInTreeQuiet(it.id);
  } catch (e) { fail(e); }
}
const GB_REASONS = {
  words: 'after about 500 words of changes',
  delete: 'safety snapshot, right before a big deletion',
  trash: 'safety snapshot, right before emptying the Trash',
  restore: 'safety snapshot, right before restoring a backup',
  goback: 'your notes just before you used GoBack',
  sync: 'safety snapshot, right before syncing deletions from the server',
};
function fmtWhen(ms) {
  const d = new Date(ms);
  const today = new Date();
  const sameDay = d.toDateString() === today.toDateString();
  const t = d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  return sameDay ? `Today ${t}` : `${d.toLocaleDateString([], { weekday: 'short', month: 'short', day: 'numeric' })} ${t}`;
}
async function goBack() {
  await saveAll();
  let cps;
  try { cps = await invoke('goback_list'); } catch (e) { return fail(e); }
  const points = cps.slice().reverse(); // oldest first; the last slider stop is Now
  const N = points.length;
  const m = openModal(`<div class="m-head"><h2>GoBack</h2><button class="icon-btn" data-close>${I.x}</button></div>
    <div class="gb-top">${N ? `
      <input type="range" id="gb-range" min="0" max="${N}" step="1" value="${N}">
      <div class="gb-ticks">${points.map((p) => `<span>${esc(new Date(p.time).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }))}</span>`).join('')}<span>Now</span></div>
      <div class="gb-when" id="gb-when"></div>` : `<div class="hint" style="padding:8px 0 4px">No checkpoints yet. GoBack saves one after about every 500 words you change, and a safety snapshot right before big deletions. The last 5 are kept.</div>`}
    </div>
    <div class="gb-body"><div class="gb-tree" id="gb-tree"></div>
      <div class="gb-note"><div class="gb-note-head" id="gb-note-head"></div><pre id="gb-text" class="gb-text"></pre></div></div>
    <div class="m-foot"><span class="hint" id="gb-hint" style="margin-right:auto"></span>
      <button class="btn" data-a="note" disabled>Bring back this note</button>
      <button class="btn primary" data-a="all" disabled>Go back to this point</button></div>`, 'goback');
  $('[data-close]', m).onclick = closeModal;
  const treeCache = new Map();
  const noteCache = new Map();
  let pos = N;
  let sel = null;
  const cp = () => (pos < N ? points[pos] : null);
  const nowTree = () => [...S.items.values()];
  const loadPointTree = async () => {
    const c = cp();
    if (!c) return nowTree();
    if (!treeCache.has(c.name)) treeCache.set(c.name, await invoke('goback_tree', { checkpoint: c.name }));
    return treeCache.get(c.name);
  };
  const statusOf = (it) => {
    if (!cp() || it.kind !== 'note') return '';
    const now = S.items.get(it.id);
    if (!now || isHidden(it.id)) return 'gone';
    return now.updated !== it.updated ? 'changed' : '';
  };
  const drawTree = (items) => {
    const live = items.filter((x) => !x.trashed);
    const ids = new Set(live.map((x) => x.id));
    const kids = new Map();
    for (const it of live) {
      const k = it.parent_id != null && ids.has(it.parent_id) ? it.parent_id : 'root';
      if (!kids.has(k)) kids.set(k, []);
      kids.get(k).push(it);
    }
    for (const arr of kids.values()) arr.sort((a, b) => (a.kind !== b.kind ? (a.kind === 'folder' ? -1 : 1) : a.sort - b.sort || a.id - b.id));
    const out = [];
    const walk = (k, depth) => {
      for (const it of kids.get(k) || []) {
        const st = statusOf(it);
        out.push(`<div class="row ${it.kind}${it.id === sel ? ' sel' : ''}" data-id="${it.id}" data-kind="${it.kind}" style="padding-left:${6 + depth * 16}px">
          <span class="ico">${it.kind === 'folder' ? I.folder : I.note}</span><span class="name">${esc(it.title)}</span>
          ${st ? `<span class="gb-badge ${st}">${st === 'gone' ? 'gone now' : 'changed since'}</span>` : ''}</div>`);
        if (it.kind === 'folder') walk(it.id, depth + 1);
      }
    };
    walk('root', 0);
    $('#gb-tree', m).innerHTML = out.join('') || '<div class="tree-empty">No notes at this point.</div>';
  };
  const showNote = async () => {
    const head = $('#gb-note-head', m);
    const pre = $('#gb-text', m);
    const btnNote = $('[data-a="note"]', m);
    if (sel == null) { head.textContent = ''; pre.textContent = 'Pick a note on the left to see how it looked.'; pre.classList.add('dim'); btnNote.disabled = true; return; }
    const items = await loadPointTree();
    const it = items.find((x) => x.id === sel);
    if (!it) { sel = null; return showNote(); }
    const c = cp();
    const key = `${c ? c.name : 'now'}:${sel}`;
    if (!noteCache.has(key)) noteCache.set(key, c ? (await invoke('goback_note', { checkpoint: c.name, id: sel })).content : await invoke('get_note', { id: sel }));
    const st = statusOf(it);
    head.innerHTML = `<b>${esc(it.title)}</b>${st ? ` <span class="gb-badge ${st}">${st === 'gone' ? 'gone now' : 'changed since'}</span>` : ''}`;
    pre.classList.remove('dim');
    pre.textContent = noteCache.get(key) || '(empty)';
    btnNote.disabled = !c;
  };
  const update = async () => {
    const c = cp();
    if (N) {
      $('#gb-when', m).innerHTML = c
        ? `<b>${esc(fmtWhen(c.time))}</b> · ${esc(GB_REASONS[c.reason] || 'checkpoint')} · ${c.notes.toLocaleString()} notes, ${c.words.toLocaleString()} words`
        : '<b>Now</b> · your notes as they are right now';
    }
    $('[data-a="all"]', m).disabled = !c;
    $('#gb-hint', m).textContent = c ? 'Read-only view. Nothing changes until you choose a button.' : (N ? 'Drag the slider back to see earlier points.' : '');
    try { drawTree(await loadPointTree()); await showNote(); } catch (e) { fail(e); }
  };
  if (N) $('#gb-range', m).addEventListener('input', (e) => { pos = +e.target.value; update(); });
  $('#gb-tree', m).addEventListener('click', (e) => {
    const r = e.target.closest('.row');
    if (!r || r.dataset.kind !== 'note') return;
    sel = +r.dataset.id;
    $$('#gb-tree .row', m).forEach((x) => x.classList.toggle('sel', x === r));
    showNote().catch(fail);
  });
  m.addEventListener('click', async (e) => {
    const a = e.target.closest('[data-a]');
    if (!a || a.disabled) return;
    const c = cp();
    if (!c) return;
    if (a.dataset.a === 'note') {
      try {
        const r = await invoke('goback_restore_note', { checkpoint: c.name, id: sel });
        if (r.same) return toast('That note is already the same as at this point.');
        await loadTree(); renderTree();
        closeModal();
        await openNote(r.id); revealInTreeQuiet(r.id);
        toast(r.copy ? 'Brought back as a copy next to the current note.' : 'Note brought back.');
      } catch (err) { fail(err); }
    } else {
      if (!(await confirmBox(`Go back to ${fmtWhen(c.time)}?`, 'All your notes and folders will be put back the way they were at that point. Your notes right now are saved as a checkpoint first, so you can slide forward to them again.', 'Go back'))) return;
      try { await invoke('goback_restore', { checkpoint: c.name }); await reloadAll(`Went back to ${fmtWhen(c.time)}`); } catch (err) { fail(err); }
    }
  });
  update();
}

// Print the open note with Windows' print dialog (any printer Windows knows,
// plus Save as PDF). Prints what you see: the rendered page in Markdown view,
// plain text otherwise.
async function printNote() {
  const tab = activeTab();
  if (!tab) return toast('Open a note first');
  // Connected to a server with a home printer: offer it.
  if (S.srv.connected) {
    try { const st = await srvApi('/api/printer/status'); if (st && st.configured) return printPanel(tab, st); } catch {}
  }
  browserPrint(tab);
}
// The home printer, through the server.
function printPanel(tab, first) {
  const it = S.items.get(tab.id);
  const name = it ? it.title : 'Note';
  const m = openModal(`<div class="m-head"><h2>Print</h2><button class="icon-btn" data-close>${I.x}</button></div>
    <div class="m-body pr-body">
      <div class="pr-row"><div class="pr-lbl">Note</div><div class="pr-val pr-note">${esc(name)}</div></div>
      <div class="pr-row"><div class="pr-lbl">Printer</div><div class="pr-val pr-printer"><span class="pr-dot" id="pr-dot"></span><div><div class="pr-name">Home printer</div><div class="pr-state" id="pr-state">Checking…</div></div></div></div>
      <div class="pr-row"><label class="pr-lbl" for="pr-copies">Copies</label><div class="pr-val"><input id="pr-copies" type="number" min="1" max="50" value="1"></div></div>
      ${tab.mode === 'preview' ? '<div class="pr-hint">The home printer prints the note as plain text. For the formatted page, use this PC’s printers.</div>' : ''}
    </div>
    <div class="m-foot"><button class="btn ghost" data-a="device">Use this PC’s printers…</button><span style="flex:1"></span><button class="btn" data-close>Cancel</button><button class="btn primary" data-a="print" id="pr-go" disabled>Print</button></div>`, 'narrow');
  $$('[data-close]', m).forEach((b) => { b.onclick = closeModal; });
  let open = true, timer = null, state = null;
  const show = (st) => {
    if (!open || !$('#pr-dot')) return;
    state = st.state;
    $('#pr-dot').className = 'pr-dot ' + st.state;
    let label = st.message || 'Ready';
    if (st.state === 'off') label = 'Printer off. Turn it on to print.';
    else if (st.state === 'busy') label = 'Ready (printing something else; yours will be next)';
    else if (st.state === 'problem') label = `${st.message}. It will print once that’s fixed.`;
    else if (st.warning) label = `Ready (${st.warning.toLowerCase()})`;
    $('#pr-state').textContent = label;
    $('#pr-go').disabled = st.state === 'off';
  };
  const poll = async () => {
    if (!open || !$('#pr-dot')) return;
    try { show(await srvApi('/api/printer/status')); } catch { show({ state: 'off', message: 'Can’t reach the server' }); }
    timer = setTimeout(poll, 3000);
  };
  show(first); timer = setTimeout(poll, 3000);
  const stop = () => { open = false; clearTimeout(timer); };
  m.addEventListener('click', async (e) => {
    if (e.target.closest('[data-close]')) return stop();
    const a = e.target.closest('[data-a]');
    if (!a) return;
    if (a.dataset.a === 'device') { stop(); closeModal(); browserPrint(tab); return; }
    if (a.dataset.a !== 'print' || state === 'off') return;
    const copies = Math.max(1, Math.min(50, parseInt($('#pr-copies').value, 10) || 1));
    a.disabled = true; a.textContent = 'Sending…';
    try {
      const r = await srvApi('/api/printer/print', { title: name, content: tab.ta.value, copies });
      stop(); closeModal();
      toast(`Sent to the printer: ${r.pages} page${r.pages === 1 ? '' : 's'}${copies > 1 ? `, ${copies} copies` : ''}.`);
    } catch (err) { a.disabled = false; a.textContent = 'Print'; toast(err === 'OFFLINE' ? 'Can’t reach the server right now.' : errMsg(err)); }
  });
}
function browserPrint(tab) {
  const it = S.items.get(tab.id);
  let area = $('#print-area');
  if (!area) { area = document.createElement('div'); area.id = 'print-area'; document.body.appendChild(area); }
  if (tab.mode === 'preview') {
    renderPreview(tab);
    area.className = 'print-md';
    area.innerHTML = tab.pv.innerHTML;
  } else {
    area.className = 'print-text';
    area.textContent = tab.ta.value;
  }
  const oldTitle = document.title;
  document.title = (it && it.title) || 'Note'; // shows in the page header and names a saved PDF
  const done = () => {
    window.removeEventListener('afterprint', done);
    area.textContent = '';
    document.title = oldTitle;
  };
  window.addEventListener('afterprint', done);
  setTimeout(() => window.print(), 30);
}

async function saveNoteAs(id = S.active) {
  const it = S.items.get(id);
  if (!it || it.kind !== 'note') return toast('Open a note first');
  try {
    const tab = tabById(id);
    if (tab) await saveTab(tab);
    const name = await invoke('save_note_as_file', { id });
    if (name) toast(`Saved to ${name}`);
  } catch (e) { fail(e); }
}
async function importDialog(parent, folder) {
  try {
    const n = await invoke('import_dialog', { parentId: parent, folder });
    if (n == null) return;
    await loadTree(); renderTree();
    toast(`Imported ${n} note${n === 1 ? '' : 's'}`);
  } catch (e) { fail(e); }
}
function importFiles(parent = contextFolder()) { return importDialog(parent, false); }
function importFolder(parent = contextFolder()) { return importDialog(parent, true); }
async function exportNotes(rootId = null) {
  try {
    await saveAll();
    if (S.encEnabled && !(await confirmBox('Export as plain text?', 'Your notes are protected by a password, but exported files are ordinary text files that anyone with access to that folder can read.', 'Export'))) return;
    const r = await invoke('export_dialog', { rootId });
    if (!r) return;
    toast(`Exported ${r.notes} note${r.notes === 1 ? '' : 's'}`, { label: 'Show', run: () => invoke('reveal_last_export').catch(fail) });
  } catch (e) { fail(e); }
}

// ---------------------------------------------------------------- .an files
function anScopeLabel(rootId) {
  if (rootId == null) return 'All your notes (Trash not included)';
  const it = S.items.get(rootId);
  if (!it) return '';
  if (it.kind === 'folder') {
    const n = descendantIds(rootId).filter((id) => { const x = S.items.get(id); return x && x.kind === 'note' && !isHidden(id); }).length;
    return `The folder “${it.title}” and everything in it (${n} note${n === 1 ? '' : 's'})`;
  }
  return `The note “${it.title}”`;
}
async function anExport(rootId = null) {
  await saveAll();
  const m = openModal(`<div class="m-head"><h2>Export as .an file</h2></div>
    <form class="m-body form-col" autocomplete="off">
      <div style="color:var(--dim)">${esc(anScopeLabel(rootId))}</div>
      <label>Password for this file <span style="color:var(--faint)">(optional)</span></label>
      <input class="field" name="pw" type="password" autocomplete="new-password">
      <div class="meter"><div class="bars">${'<i></i>'.repeat(5)}</div><div class="m-text"></div></div>
      <label>Type it again</label>
      <input class="field" name="pw2" type="password" autocomplete="new-password">
      <div class="hint" id="an-note"></div>
      <div class="err-text"></div><button type="submit" hidden></button>
    </form>
    <div class="m-foot"><button class="btn" data-a="no">Cancel</button><button class="btn primary" data-a="yes">Export…</button></div>`, 'narrow');
  const form = $('form', m);
  const okBtn = $('[data-a="yes"]', m);
  const meterEl = $('.meter', m);
  const note = $('#an-note', m);
  const errEl = $('.err-text', m);
  let strong = false;
  let seq = 0;
  const update = debounce(async () => {
    const pw = form.pw.value;
    errEl.textContent = '';
    if (!pw) {
      strong = false; meterEl.dataset.level = ''; $('.m-text', meterEl).textContent = '';
      note.textContent = 'No password: the file isn’t encrypted. Only Atomic Notepad opens it normally, but a determined person could read it.';
      okBtn.disabled = !!form.pw2.value;
      return;
    }
    note.textContent = 'Anyone importing this file will need this password. Store it somewhere safe; it can’t be recovered.';
    const my = ++seq;
    const st = await invoke('password_strength', { password: pw }).catch(() => null);
    if (!st || my !== seq) return;
    strong = st.ok;
    meterEl.dataset.level = String(st.level);
    const label = ['Very weak', 'Weak', 'Fair', 'Almost there', 'Strong', 'Very strong'][st.level];
    const tip = st.ok ? '' : (st.warning || (pw.length < 8 ? 'Use at least 8 characters.' : 'Add another random word or two.'));
    $('.m-text', meterEl).innerHTML = `<b>${esc(label)}</b> · offline crack time ${esc(st.crack_time)}${tip ? `<br>${esc(tip)}` : ''}`;
    okBtn.disabled = !st.ok || form.pw2.value !== pw;
  }, 120);
  form.pw.addEventListener('input', update);
  form.pw2.addEventListener('input', update);
  update();
  setTimeout(() => form.pw.focus(), 0);
  const go = async () => {
    const pw = form.pw.value;
    if (pw && (!strong || form.pw2.value !== pw)) { errEl.textContent = form.pw2.value !== pw ? 'The passwords don’t match.' : 'That password is too easy to guess.'; return; }
    if (!pw && form.pw2.value) { errEl.textContent = 'The passwords don’t match.'; return; }
    okBtn.disabled = true;
    okBtn.textContent = 'Exporting…';
    try {
      const name = await invoke('an_export', { rootId, password: pw || null });
      form.pw.value = ''; form.pw2.value = '';
      closeModal();
      if (name) toast(`Exported to ${name}`);
    } catch (e) {
      okBtn.disabled = false; okBtn.textContent = 'Export…';
      errEl.textContent = errMsg(e);
    }
  };
  form.addEventListener('submit', (e) => { e.preventDefault(); go(); });
  m.addEventListener('click', (e) => { const a = e.target.closest('[data-a]'); if (!a) return; if (a.dataset.a === 'yes') go(); else closeModal(); });
}
async function anImportPick() {
  try { const info = await invoke('an_pick'); if (info) anImport(info); } catch (e) { fail(e); }
}
async function anCheckPending() {
  if (S.locked) return;
  try { const info = await invoke('an_pending'); if (info) anImport(info); } catch (e) { invoke('an_cancel').catch(() => {}); fail(e); }
}
function anImport(info) {
  const ctx = contextFolder();
  const ctxIt = ctx != null && S.items.get(ctx);
  const kindText = { all: 'a full notes collection', folder: 'a folder', note: 'a single note' }[info.kind] || '';
  const details = info.encrypted
    ? 'This file is password-protected. Enter the password it was exported with.'
    : `${kindText ? `Contains ${kindText}: ` : ''}${info.folders} folder${info.folders === 1 ? '' : 's'}, ${info.notes} note${info.notes === 1 ? '' : 's'}${info.exported ? ` · exported ${new Date(info.exported).toLocaleString()}` : ''}`;
  const m = openModal(`<div class="m-head"><h2>Import “${esc(info.file_name)}”</h2></div>
    <form class="m-body form-col" autocomplete="off">
      <div style="color:var(--dim)">${esc(details)}</div>
      ${info.encrypted ? '<label>Password</label><input class="field" name="pw" type="password" autocomplete="off">' : ''}
      <label>Put it in</label>
      <div class="seg" id="an-dest"><button type="button" data-v="top" class="on">Top level</button>${ctxIt ? `<button type="button" data-v="ctx">${esc(ctxIt.title.length > 28 ? ctxIt.title.slice(0, 27) + '…' : ctxIt.title)}</button>` : ''}</div>
      <div class="err-text"></div><button type="submit" hidden></button>
    </form>
    <div class="m-foot"><button class="btn" data-a="no">Cancel</button><button class="btn primary" data-a="yes">Import</button></div>`, 'narrow');
  const form = $('form', m);
  const errEl = $('.err-text', m);
  const okBtn = $('[data-a="yes"]', m);
  let dest = 'top';
  let imported = false;
  $('#overlay')._onClose = () => { if (!imported) invoke('an_cancel').catch(() => {}); };
  $('#an-dest', m).addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; dest = b.dataset.v; $$('#an-dest button', m).forEach((x) => x.classList.toggle('on', x === b)); });
  setTimeout(() => (form.pw || okBtn).focus(), 0);
  const go = async () => {
    const password = form.pw ? form.pw.value : null;
    if (form.pw && !password) { errEl.textContent = 'Enter the file’s password.'; return; }
    okBtn.disabled = true;
    errEl.textContent = info.encrypted ? 'Unlocking and importing…' : 'Importing…';
    try {
      const r = await invoke('an_import', { password, parentId: dest === 'ctx' ? ctx : null });
      imported = true;
      if (form.pw) form.pw.value = '';
      closeModal();
      await loadTree();
      if (dest === 'ctx' && S.items.get(ctx)) S.items.get(ctx).expanded = true;
      renderTree();
      toast(`Imported ${r.notes} note${r.notes === 1 ? '' : 's'}${r.folders ? ` and ${r.folders} folder${r.folders === 1 ? '' : 's'}` : ''}`);
    } catch (e) {
      okBtn.disabled = false;
      const msg = errMsg(e);
      errEl.textContent = msg === 'NEEDS_PASSWORD' ? 'Enter the file’s password.' : msg;
      if (form.pw) form.pw.select();
    }
  };
  form.addEventListener('submit', (e) => { e.preventDefault(); go(); });
  m.addEventListener('click', (e) => { const a = e.target.closest('[data-a]'); if (!a) return; if (a.dataset.a === 'yes') go(); else closeModal(); });
}
async function anStageDropped(file) {
  if (file.size > 2 * 1024 * 1024 * 1024) return toast('That .an file is too large to import.');
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const info = await invoke('an_stage_bytes', bytes, { headers: { 'x-file-name': encodeURIComponent(file.name).slice(0, 600) } });
    anImport({ ...info, file_name: file.name });
  } catch (e) { fail(e); }
}

// ---------------------------------------------------------------- drag & drop
function dropTarget(e) {
  const row = e.target.closest('#tree .row');
  if (row && !row.dataset.trash && !row.dataset.pinned) {
    const id = +row.dataset.id;
    const it = S.items.get(id);
    const r = row.getBoundingClientRect();
    const y = (e.clientY - r.top) / r.height;
    if (it.kind === 'folder') {
      if (y < 0.28) return { row, mode: 'before', id };
      if (y > 0.72 && !it.expanded) return { row, mode: 'after', id };
      return { row, mode: 'into', id };
    }
    return { row, mode: y < 0.5 ? 'before' : 'after', id };
  }
  const sec = e.target.closest('#tree .sec[data-sec="root"]');
  if (sec) return { row: sec, mode: 'into', id: null };
  if (e.target.closest('#tree')) return { row: null, mode: 'end', id: null };
  return null;
}
function clearDropMarks() { $$('.drop-before,.drop-after,.drop-into').forEach((el) => el.classList.remove('drop-before', 'drop-after', 'drop-into')); }
async function performMove(dragId, t) {
  const drag = S.items.get(dragId);
  if (!drag) return;
  let parent, index;
  if (t.mode === 'into') { parent = t.id; index = Infinity; }
  else if (t.mode === 'end') { parent = null; index = Infinity; }
  else {
    const target = S.items.get(t.id);
    parent = target.parent_id;
    const sib = (S.kids.get(pkey(parent)) || []).filter((x) => x !== dragId);
    index = sib.indexOf(t.id) + (t.mode === 'after' ? 1 : 0);
  }
  if (drag.kind === 'folder' && parent != null && descendantIds(dragId).includes(parent)) return toast('Can’t move a folder inside itself');
  if (parent === dragId) return;
  if (parent === -1) return toast('Choose a shared folder.');
  // Moving something out of an encrypted folder makes it readable on the server.
  const into = parent != null && S.items.get(parent);
  if (drag.enc && !encTop(drag) && !(into && into.enc)
    && !(await confirmBox(`Take “${drag.title}” out of the encrypted folder?`, 'It won’t be encrypted anymore: the server (and your browser) will be able to read it.', 'Move it'))) return;
  const sib = (S.kids.get(pkey(parent)) || []).filter((x) => x !== dragId);
  sib.splice(Math.min(index, sib.length), 0, dragId);
  try {
    await invoke('move_items', { parentId: parent, orderedIds: sib });
    await loadTree();
    if (parent != null) S.items.get(parent).expanded = true;
    S.selected = dragId;
    renderTree();
    renderTabs();
    updateStatus();
    if (S.ui.sort !== 'manual' && t.mode !== 'into' && t.mode !== 'end' && drag.parent_id === parent) toast('Sorting is set to automatic — change it in Settings to reorder by hand');
  } catch (e) { fail(e); }
}
async function readDroppedEntries(dt) {
  const out = [];
  const readFile = (file, path) => file.text().then((content) => {
    if (content.slice(0, 8192).includes('\u0000')) return;
    out.push({ path, content });
  });
  const walk = async (entry, prefix) => {
    if (entry.isFile) {
      const ext = (entry.name.split('.').pop() || '').toLowerCase();
      if (entry.name.includes('.') && !TEXT_EXTS.includes(ext)) return;
      const file = await new Promise((res, rej) => entry.file(res, rej));
      await readFile(file, prefix + entry.name);
    } else if (entry.isDirectory) {
      if (entry.name.startsWith('.')) return;
      const reader = entry.createReader();
      let batch;
      do {
        batch = await new Promise((res, rej) => reader.readEntries(res, rej));
        for (const ch of batch) await walk(ch, `${prefix}${entry.name}/`);
      } while (batch.length);
    }
  };
  const entries = [...dt.items].map((i) => (i.webkitGetAsEntry ? i.webkitGetAsEntry() : null)).filter(Boolean);
  if (entries.length) for (const en of entries) await walk(en, '');
  else for (const f of dt.files) await readFile(f, f.name);
  return out;
}
function initDnD() {
  const tree = $('#tree');
  tree.addEventListener('dragstart', (e) => {
    const row = e.target.closest('.row');
    if (!row || row.dataset.trash) return e.preventDefault();
    S.dragId = +row.dataset.id;
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/x-atomic', String(S.dragId));
    setTimeout(() => row.classList.add('dragging'), 0);
  });
  tree.addEventListener('dragend', () => { S.dragId = null; clearDropMarks(); $$('.dragging').forEach((r) => r.classList.remove('dragging')); });
  document.addEventListener('dragover', (e) => {
    e.preventDefault();
    const files = e.dataTransfer.types.includes('Files');
    if (!S.dragId && !files) { e.dataTransfer.dropEffect = 'none'; return; }
    clearDropMarks();
    const t = dropTarget(e);
    if (S.dragId) {
      if (!t) { e.dataTransfer.dropEffect = 'none'; return; }
      e.dataTransfer.dropEffect = 'move';
    } else e.dataTransfer.dropEffect = 'copy';
    if (t && t.row) t.row.classList.add(files && t.mode !== 'into' ? 'drop-into' : `drop-${t.mode}`);
  });
  document.addEventListener('dragleave', (e) => { if (!e.relatedTarget) clearDropMarks(); });
  document.addEventListener('drop', async (e) => {
    e.preventDefault();
    clearDropMarks();
    const t = dropTarget(e);
    if (S.dragId) {
      const id = S.dragId;
      S.dragId = null;
      if (t) await performMove(id, t);
      return;
    }
    if (!e.dataTransfer.types.includes('Files')) return;
    const anFile = [...e.dataTransfer.files].find((f) => /\.an$/i.test(f.name));
    if (anFile) { if (!S.locked) anStageDropped(anFile); return; }
    let parent = contextFolder();
    if (t && t.id != null) { const it = S.items.get(t.id); parent = it.kind === 'folder' && t.mode === 'into' ? it.id : it.parent_id; }
    else if (t) parent = null;
    try {
      const entries = await readDroppedEntries(e.dataTransfer);
      if (!entries.length) return toast('No text files found in what you dropped');
      const n = await invoke('import_texts', { parentId: parent, entries });
      await loadTree();
      renderTree();
      toast(`Imported ${n} note${n === 1 ? '' : 's'}`);
    } catch (err) { fail(err); }
  });

  // tab reordering
  const tabs = $('#tabs');
  let dragTab = null;
  tabs.addEventListener('dragstart', (e) => { const el = e.target.closest('.tab'); if (!el) return; dragTab = +el.dataset.id; e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/x-atomic-tab', '1'); });
  tabs.addEventListener('dragover', (e) => { if (dragTab == null) return; e.preventDefault(); e.stopPropagation(); $$('.tab.drop-left').forEach((x) => x.classList.remove('drop-left')); const el = e.target.closest('.tab'); if (el) el.classList.add('drop-left'); });
  tabs.addEventListener('drop', (e) => {
    if (dragTab == null) return;
    e.preventDefault(); e.stopPropagation();
    $$('.tab.drop-left').forEach((x) => x.classList.remove('drop-left'));
    const el = e.target.closest('.tab');
    const from = S.tabs.findIndex((t) => t.id === dragTab);
    const [tab] = S.tabs.splice(from, 1);
    let to = el ? S.tabs.findIndex((t) => t.id === +el.dataset.id) : S.tabs.length;
    if (to < 0) to = S.tabs.length;
    S.tabs.splice(to, 0, tab);
    dragTab = null;
    renderTabs();
    saveSession();
  });
  tabs.addEventListener('dragend', () => { dragTab = null; $$('.tab.drop-left').forEach((x) => x.classList.remove('drop-left')); });
}

// ---------------------------------------------------------------- context menus
let menuEl = null;
function closeMenu() { if (menuEl) { menuEl.remove(); menuEl = null; } }
function showMenu(x, y, items) {
  closeMenu();
  const m = document.createElement('div');
  m.className = 'menu';
  m.innerHTML = items.map((it, i) => {
    if (it === '-') return '<div class="sep"></div>';
    return `<div class="mi${it.danger ? ' danger' : ''}${it.disabled ? ' disabled' : ''}" data-i="${i}">`
      + (it.check !== undefined ? `<span class="chk">${it.check ? '✓' : ''}</span>` : '')
      + `<span>${esc(it.label)}</span>${it.key ? `<span class="k">${esc(it.key)}</span>` : ''}</div>`;
  }).join('');
  document.body.appendChild(m);
  const r = m.getBoundingClientRect();
  m.style.left = `${Math.max(4, Math.min(x, innerWidth - r.width - 6))}px`;
  m.style.top = `${Math.max(4, Math.min(y, innerHeight - r.height - 6))}px`;
  m.addEventListener('click', (e) => {
    const mi = e.target.closest('.mi');
    if (!mi) return;
    const it = items[+mi.dataset.i];
    closeMenu();
    it.run && it.run();
  });
  m.addEventListener('contextmenu', (e) => e.preventDefault());
  menuEl = m;
}
function itemMenu(id) {
  const it = S.items.get(id);
  if (!it) return [];
  if (it.virtual) return [];
  if (it.locked) return [{ label: 'Unlock…', run: () => ensureUnlocked() }];
  if (it.share_id != null) { // shared with me
    const edit = it.perm === 'edit';
    const root = it.parent_id === -1;
    const tail = ['-', { label: 'Request delete…', run: () => requestDelete(id) }];
    if (root) tail.push({ label: 'Remove from my list…', run: () => leaveShare(id) });
    if (it.kind === 'folder') return [
      ...(edit ? [{ label: 'New note here', key: 'Ctrl+N', run: () => newNote(id) }, { label: 'New folder here', key: 'Ctrl+Shift+N', run: () => newFolder(id) }, '-',
        { label: 'Rename', key: 'F2', run: () => startRename(id) }] : []),
      { label: 'Make my own copy', run: () => duplicate(id) },
      ...tail,
    ];
    return [
      { label: 'Open', run: () => openNote(id) },
      '-',
      ...(edit ? [{ label: 'Rename', key: 'F2', run: () => startRename(id) }] : []),
      { label: 'Make my own copy', run: () => duplicate(id) },
      { label: 'Save as text file…', run: () => saveNoteAs(id) },
      ...tail,
    ];
  }
  const extra = [];
  if (!it.trashed) {
    if (encTop(it)) extra.push({ label: 'Remove encryption…', run: () => decryptItem(id) });
    else if (!it.enc) extra.push({ label: 'Encrypt…', run: () => encryptItem(id) });
    if (!it.enc && S.srv.connected) extra.push({ label: it.shared ? 'Sharing…' : 'Share…', run: () => shareDialog(id) });
  }
  if (it.trashed) return [
    { label: 'Restore', run: () => restoreItem(id) },
    '-',
    { label: 'Delete forever…', danger: true, run: () => deleteForever(id) },
  ];
  if (it.kind === 'folder') return [
    { label: 'New note here', key: 'Ctrl+N', run: () => newNote(id) },
    { label: 'New folder here', key: 'Ctrl+Shift+N', run: () => newFolder(id) },
    '-',
    { label: 'Rename', key: 'F2', run: () => startRename(id) },
    { label: it.pinned ? 'Unpin' : 'Pin to top', run: () => togglePin(id) },
    { label: 'Duplicate', run: () => duplicate(id) },
    ...extra,
    '-',
    { label: 'Import files here…', run: () => importFiles(id) },
    { label: 'Import a folder here…', run: () => importFolder(id) },
    { label: 'Export folder as .an file…', run: () => anExport(id) },
    { label: 'Export folder as text files…', run: () => exportNotes(id) },
    '-',
    { label: 'Move to Trash', key: 'Del', danger: true, run: () => trashItem(id) },
  ];
  return [
    { label: 'Open', run: () => openNote(id) },
    '-',
    { label: 'Rename', key: 'F2', run: () => startRename(id) },
    { label: it.pinned ? 'Unpin' : 'Pin to top', run: () => togglePin(id) },
    { label: 'Duplicate', run: () => duplicate(id) },
    ...extra,
    { label: 'Save as text file…', run: () => saveNoteAs(id) },
    { label: 'Export note as .an file…', run: () => anExport(id) },
    '-',
    { label: 'Move to Trash', key: 'Del', danger: true, run: () => trashItem(id) },
  ];
}
function appMenu() {
  return [
    { label: 'New note', key: 'Ctrl+N', run: () => newNote() },
    { label: 'New folder', key: 'Ctrl+Shift+N', run: () => newFolder() },
    { label: 'Open text file…', key: 'Ctrl+O', run: openTextFile },
    { label: 'Save note as file…', key: 'Ctrl+Shift+S', run: () => saveNoteAs(), disabled: S.active == null },
    { label: 'Print…', key: 'Ctrl+Shift+P', run: printNote, disabled: S.active == null },
    '-',
    { label: 'GoBack…', run: goBack },
    { label: 'Quick open', key: 'Ctrl+P', run: quickOpen },
    { label: 'Search all notes', key: 'Ctrl+Shift+F', run: searchAll },
    { label: 'Find / replace', key: 'Ctrl+H', run: () => openFind(true), disabled: S.active == null },
    { label: 'Go to line', key: 'Ctrl+G', run: goToLine, disabled: S.active == null },
    '-',
    { label: 'Word wrap', check: !!S.ui.wrap, run: () => { setUi('wrap', !S.ui.wrap); updateStatus(); } },
    { label: 'Zoom in', key: 'Ctrl+=', run: () => zoom(1) },
    { label: 'Zoom out', key: 'Ctrl+-', run: () => zoom(-1) },
    { label: 'Reset zoom', key: 'Ctrl+0', run: () => zoom(0) },
    { label: 'Next color theme', key: 'Ctrl+Shift+L', run: cycleTheme },
    '-',
    { label: 'Import .an file…', run: anImportPick },
    { label: 'Import text files…', run: () => importFiles() },
    { label: 'Import a folder…', run: () => importFolder() },
    { label: 'Export all as .an file…', run: () => anExport(null) },
    { label: 'Export all as text files…', run: () => exportNotes(null) },
    '-',
    { label: 'Settings', key: 'Ctrl+,', run: () => openSettings() },
    { label: 'Keyboard shortcuts', key: 'F1', run: showShortcuts },
  ];
}

// ---------------------------------------------------------------- modals
function openModal(html, cls = '') {
  const ov = $('#overlay');
  ov.innerHTML = `<div class="modal ${cls}" role="dialog">${html}</div>`;
  ov.hidden = false;
  return ov.firstElementChild;
}
function closeModal() {
  const ov = $('#overlay');
  if (ov.hidden) return;
  ov.hidden = true;
  ov.innerHTML = '';
  if (ov._onClose) { const f = ov._onClose; ov._onClose = null; f(); }
  const t = activeTab();
  if (t) (t.mode === 'edit' ? t.ta : t.pv).focus();
}
function confirmBox(title, body, okLabel = 'OK', danger = false) {
  return new Promise((resolve) => {
    const m = openModal(`<div class="m-head"><h2>${esc(title)}</h2></div><div class="m-body">${esc(body)}</div>
      <div class="m-foot"><button class="btn" data-a="no">Cancel</button><button class="btn ${danger ? 'primary' : 'primary'}" data-a="yes">${esc(okLabel)}</button></div>`, 'narrow');
    let answered = false;
    $('#overlay')._onClose = () => { if (!answered) resolve(false); };
    m.addEventListener('click', (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      answered = true;
      closeModal();
      resolve(a.dataset.a === 'yes');
    });
    setTimeout(() => $('[data-a="yes"]', m).focus(), 0);
  });
}
function promptBox(title, label, { type = 'text', value = '', ok = 'OK', fields, meter = -1, intro = '' } = {}) {
  return new Promise((resolve) => {
    const fs = fields || [{ label, type, value }];
    const m = openModal(`<div class="m-head"><h2>${esc(title)}</h2></div><form class="m-body form-col">
      ${intro ? `<div class="sub" style="color:var(--dim);font-size:12.5px">${esc(intro)}</div>` : ''}
      ${fs.map((f, i) => `<label>${esc(f.label)}</label><input class="field" name="f${i}" type="${f.type || 'text'}" value="${esc(f.value || '')}" ${f.type === 'password' ? 'autocomplete="new-password"' : ''}>${i === meter ? '<div class="meter"><div class="bars">' + '<i></i>'.repeat(5) + '</div><div class="m-text"></div></div>' : ''}`).join('')}
      <div class="err-text"></div><button type="submit" hidden></button></form>
      <div class="m-foot"><button class="btn" data-a="no">Cancel</button><button class="btn primary" data-a="yes">${esc(ok)}</button></div>`, 'narrow');
    const form = $('form', m);
    const okBtn = $('[data-a="yes"]', m);
    let strongEnough = meter < 0;
    if (meter >= 0) {
      okBtn.disabled = true;
      const inp = form[`f${meter}`];
      const meterEl = $('.meter', m);
      let seq = 0;
      const check = debounce(async () => {
        const my = ++seq;
        const pw = inp.value;
        if (!pw) { meterEl.dataset.level = ''; $('.m-text', meterEl).textContent = ''; strongEnough = false; okBtn.disabled = true; return; }
        const st = await invoke('password_strength', { password: pw }).catch(() => null);
        if (!st || my !== seq) return;
        strongEnough = st.ok;
        okBtn.disabled = !st.ok;
        meterEl.dataset.level = String(st.level);
        const label = ['Very weak', 'Weak', 'Fair', 'Almost there', 'Strong', 'Very strong'][st.level];
        const tip = st.ok ? '' : (st.warning || (pw.length < 8 ? 'Use at least 8 characters.' : 'Add another random word or two.'));
        $('.m-text', meterEl).innerHTML = `<b>${esc(label)}</b> · offline crack time ${esc(st.crack_time)}${tip ? `<br>${esc(tip)}` : ''}`;
      }, 120);
      inp.addEventListener('input', check);
    }
    let answered = false;
    $('#overlay')._onClose = () => { if (!answered) resolve(null); };
    const submit = () => {
      if (!strongEnough) return;
      const vals = fs.map((_, i) => form[`f${i}`].value);
      answered = true;
      resolve({ values: vals, setError: (t) => { $('.err-text', m).textContent = t; }, close: closeModal });
    };
    form.addEventListener('submit', (e) => { e.preventDefault(); submit(); });
    m.addEventListener('click', (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      if (a.dataset.a === 'yes') submit(); else closeModal();
    });
    setTimeout(() => { const f = form.f0; f.focus(); f.select(); }, 0);
  });
}

// ---------- quick open
function fuzzyScore(q, s) {
  q = q.toLowerCase(); s = s.toLowerCase();
  if (!q) return 1;
  const direct = s.indexOf(q);
  if (direct >= 0) return 1000 - direct - s.length * 0.01;
  let si = 0, score = 0, streak = 0;
  for (const ch of q) {
    const f = s.indexOf(ch, si);
    if (f < 0) return -1;
    streak = f === si ? streak + 1 : 0;
    score += 1 + streak * 2;
    si = f + 1;
  }
  return score - s.length * 0.01;
}
function listPicker({ title, placeholder, source, render, onPick, debounceMs = 0, emptyText }) {
  const m = openModal(`<div class="m-body" style="padding-top:14px"><input class="field palette-input" placeholder="${esc(placeholder)}" spellcheck="false"><div class="results"></div></div>`, 'wide');
  const inp = $('input', m);
  const res = $('.results', m);
  let items = [];
  let hot = 0;
  let seq = 0;
  const draw = () => {
    res.innerHTML = items.length ? items.map((it, i) => `<div class="res${i === hot ? ' hot' : ''}" data-i="${i}">${render(it, inp.value)}</div>`).join('')
      : `<div class="hint">${esc(inp.value ? 'No matches.' : (emptyText || ''))}</div>`;
    const h = $('.res.hot', res);
    if (h) h.scrollIntoView({ block: 'nearest' });
  };
  const refresh = async () => {
    const my = ++seq;
    const r = await source(inp.value);
    if (my !== seq) return;
    items = r; hot = 0; draw();
  };
  const refreshSoon = debounceMs ? debounce(refresh, debounceMs) : refresh;
  inp.addEventListener('input', refreshSoon);
  inp.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); hot = Math.min(items.length - 1, hot + 1); draw(); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); hot = Math.max(0, hot - 1); draw(); }
    else if (e.key === 'Enter') { e.preventDefault(); if (items[hot]) { const it = items[hot]; closeModal(); onPick(it, inp.value); } }
  });
  res.addEventListener('click', (e) => { const r = e.target.closest('.res'); if (!r) return; const it = items[+r.dataset.i]; closeModal(); onPick(it, inp.value); });
  setTimeout(() => inp.focus(), 0);
  refresh();
  return inp;
}
function quickOpen() {
  const notes = [...S.items.values()].filter((i) => i.kind === 'note' && !isHidden(i.id));
  listPicker({
    placeholder: 'Type a note name…',
    emptyText: 'Recently edited notes',
    source: async (q) => {
      if (!q.trim()) return notes.slice().sort((a, b) => b.updated - a.updated).slice(0, 30);
      return notes.map((n) => ({ n, s: Math.max(fuzzyScore(q, n.title), fuzzyScore(q, `${pathOf(n.id)} ${n.title}`) - 50) }))
        .filter((x) => x.s > 0).sort((a, b) => b.s - a.s).slice(0, 50).map((x) => x.n);
    },
    render: (n) => `<div class="r-title">${esc(n.title)}</div><div class="r-path">${esc(pathOf(n.id) || 'Top level')}</div>`,
    onPick: (n) => { openNote(n.id); revealInTreeQuiet(n.id); },
  });
}
function revealInTreeQuiet(id) {
  let changed = false;
  for (const a of ancestors(id)) if (!a.expanded) { a.expanded = true; changed = true; invoke('set_expanded', { id: a.id, expanded: true }).catch(() => {}); }
  S.selected = id;
  if (changed) renderTree();
  const row = $(`#tree .row[data-id="${id}"]:not([data-pinned])`);
  if (row) row.scrollIntoView({ block: 'nearest' });
}
function highlight(text, q) {
  // Split the raw text on the search terms first, then escape each piece,
  // so highlighting can never break or inject markup.
  const terms = q.toLowerCase().split(/\s+/).filter(Boolean).map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  if (!terms.length) return esc(text);
  return String(text).split(new RegExp(`(${terms.join('|')})`, 'gi'))
    .map((part, i) => (i % 2 ? `<mark>${esc(part)}</mark>` : esc(part))).join('');
}
async function searchAll() {
  await saveAll();
  listPicker({
    placeholder: 'Search the text of every note…',
    emptyText: 'Type to search titles and contents of all notes.',
    debounceMs: 160,
    source: async (q) => (q.trim() ? invoke('search', { query: q }).catch((e) => { fail(e); return []; }) : []),
    render: (h, q) => `<div class="r-title">${highlight(h.title, q)}</div><div class="r-path">${esc(pathOf(h.id) || 'Top level')}</div>${h.snippet ? `<div class="r-snip">${highlight(h.snippet, q)}</div>` : ''}`,
    onPick: async (h, q) => {
      await openNote(h.id);
      revealInTreeQuiet(h.id);
      const first = q.trim().split(/\s+/)[0];
      const tab = activeTab();
      if (first && tab && tab.mode === 'edit' && tab.ta.value.toLowerCase().includes(first.toLowerCase())) {
        $('#f-find').value = first;
        S.find.rep = false;
        openFind(false);
        tab.ta.setSelectionRange(0, 0);
        runFind(true);
        tab.ta.focus();
      }
    },
  });
}
async function goToLine() {
  const tab = activeTab();
  if (!tab) return;
  if (tab.mode !== 'edit') togglePreview();
  const total = tab.ta.value.split('\n').length;
  const r = await promptBox('Go to line', `Line number (1–${total.toLocaleString()})`, { ok: 'Go' });
  if (!r) return;
  r.close();
  const n = Math.max(1, Math.min(total, parseInt(r.values[0], 10) || 1));
  const lines = tab.ta.value.split('\n');
  let off = 0;
  for (let i = 0; i < n - 1; i++) off += lines[i].length + 1;
  tab.ta.focus();
  selectRange(tab.ta, off, off);
}
function showShortcuts() {
  const rows = [
    ['Ctrl+B', 'Show or hide the sidebar'], ['Ctrl+N', 'New note'], ['Ctrl+Shift+N', 'New folder'],
    ['Ctrl+O', 'Open a text file as a new note'], ['Ctrl+S', 'Save now (notes also save automatically)'],
    ['Ctrl+Shift+S', 'Save note as a file'], ['Ctrl+Shift+P', 'Print this note'], ['Ctrl+P', 'Quick open a note by name'],
    ['Ctrl+Shift+F', 'Search all notes'], ['Ctrl+F / Ctrl+H', 'Find / replace in this note'],
    ['F3 / Shift+F3', 'Next / previous match'], ['Ctrl+G', 'Go to line'], ['Ctrl+E', 'Toggle Markdown preview'],
    ['Ctrl+W', 'Close tab'], ['Ctrl+Shift+T', 'Reopen closed tab'], ['Ctrl+Tab / Ctrl+Shift+Tab', 'Next / previous tab'],
    ['Ctrl+1 … Ctrl+9', 'Go to tab'], ['Ctrl+= / Ctrl+- / Ctrl+0', 'Zoom in / out / reset'],
    ['Ctrl+Shift+L', 'Next color theme'], ['Ctrl+,', 'Settings'], ['F2', 'Rename selected item'],
    ['Delete', 'Move selected item to Trash (in sidebar)'], ['Arrow keys', 'Move around the sidebar tree'],
  ];
  openModal(`<div class="m-head"><h2>Keyboard shortcuts</h2><button class="icon-btn" data-close>${I.x}</button></div>
    <div class="m-body"><table class="keys-table">${rows.map(([k, v]) => `<tr><td>${esc(k)}</td><td>${esc(v)}</td></tr>`).join('')}</table></div>`);
  $('#overlay [data-close]').onclick = closeModal;
}

// ---------- settings
function fmtSize(b) { return b < 1024 ? `${b} B` : b < 1048576 ? `${(b / 1024).toFixed(1)} KB` : `${(b / 1048576).toFixed(1)} MB`; }
async function openSettings(section = 'look') {
  const m = openModal(`<div class="m-head"><h2>Settings</h2><button class="icon-btn" data-close>${I.x}</button></div>
    <div class="set-nav">${[['look', 'Appearance'], ['side', 'Sidebar'], ['data', 'Storage & backups'], ['pw', 'Password'], ['srv', 'Server'], ['about', 'About']]
      .map(([k, v]) => `<button data-sec="${k}" class="${k === section ? 'on' : ''}">${v}</button>`).join('')}</div>
    <div class="m-body" id="set-body"></div>`, 'wide');
  $('[data-close]', m).onclick = closeModal;
  $('.set-nav', m).addEventListener('click', (e) => { const b = e.target.closest('[data-sec]'); if (b) { $$('.set-nav button', m).forEach((x) => x.classList.toggle('on', x === b)); drawSettings(b.dataset.sec); } });
  drawSettings(section);
}
async function drawSettings(sec) {
  const body = $('#set-body');
  if (!body) return;
  if (sec === 'look') {
    body.innerHTML = `<div class="set-sec"><h3>Color theme</h3><div class="themes">${THEMES.map((t) => `
      <button class="theme-card${S.ui.theme === t.id ? ' on' : ''}" data-theme="${t.id}">
        <div class="sw"><div class="s1" style="background:${t.c[0]}"></div><div class="s2" style="background:${t.c[1]}">
          <div class="ln" style="background:${t.c[3]};width:55%"></div><div class="ln" style="background:${t.c[2]};opacity:.7;width:85%"></div>
          <div class="ln" style="background:${t.c[2]};opacity:.7;width:65%"></div><div class="ln" style="background:${t.c[2]};opacity:.7;width:75%"></div></div></div>
        <div class="nm">${t.name}</div></button>`).join('')}</div>
      <h3>Editor</h3>
      <div class="set-row"><div class="lbl">Font</div><div class="seg" data-k="font">${[['mono', 'Monospace'], ['sans', 'Sans'], ['serif', 'Serif']].map(([k, v]) => `<button data-v="${k}" class="${S.ui.font === k ? 'on' : ''}">${v}</button>`).join('')}</div></div>
      <div class="set-row"><div class="lbl">Text size <span class="sub" id="fs-val">${S.ui.fontSize}px</span></div><input type="range" min="10" max="32" value="${S.ui.fontSize}" id="fs-range" style="width:220px;accent-color:var(--accent)"></div>
      <div class="set-row"><div class="lbl">Word wrap<div class="sub">Wrap long lines to the window width</div></div><label class="switch"><input type="checkbox" data-k="wrap" ${S.ui.wrap ? 'checked' : ''}><span></span></label></div>
      <div class="set-row"><div class="lbl">Spell check<div class="sub">Underline misspelled words while typing</div></div><label class="switch"><input type="checkbox" data-k="spellcheck" ${S.ui.spellcheck ? 'checked' : ''}><span></span></label></div></div>`;
    body.onclick = (e) => {
      const tc = e.target.closest('.theme-card');
      if (tc) { setUi('theme', tc.dataset.theme); $$('.theme-card', body).forEach((x) => x.classList.toggle('on', x === tc)); }
      const sb = e.target.closest('.seg button');
      if (sb) { const k = sb.parentElement.dataset.k; setUi(k, sb.dataset.v); $$('button', sb.parentElement).forEach((x) => x.classList.toggle('on', x === sb)); }
    };
    body.onchange = (e) => { const k = e.target.dataset.k; if (k) { setUi(k, e.target.checked); updateStatus(); } };
    $('#fs-range').oninput = (e) => { setUi('fontSize', +e.target.value); $('#fs-val').textContent = `${S.ui.fontSize}px`; };
  } else if (sec === 'side') {
    body.innerHTML = `<div class="set-sec"><h3>Sidebar</h3>
      <div class="set-row"><div class="lbl">Sort notes and folders<div class="sub">Folders always come first. “By hand” keeps the order you drag them into.</div></div>
        <div class="seg" data-k="sort">${[['manual', 'By hand'], ['alpha', 'A–Z'], ['updated', 'Last edited']].map(([k, v]) => `<button data-v="${k}" class="${S.ui.sort === k ? 'on' : ''}">${v}</button>`).join('')}</div></div>
      <div class="set-row"><div class="lbl">Show sidebar when the app opens</div><label class="switch"><input type="checkbox" data-k="sidebarOpen" ${S.ui.sidebarOpen ? 'checked' : ''}><span></span></label></div></div>`;
    body.onclick = (e) => {
      const sb = e.target.closest('.seg button');
      if (sb) { setUi('sort', sb.dataset.v); $$('button', sb.parentElement).forEach((x) => x.classList.toggle('on', x === sb)); rebuildKids(); renderTree(); }
    };
    body.onchange = (e) => { if (e.target.dataset.k) setUi(e.target.dataset.k, e.target.checked); };
  } else if (sec === 'data') {
    body.innerHTML = '<div class="hint">Loading…</div>';
    let info, backups;
    try { [info, backups] = await Promise.all([invoke('db_info'), invoke('list_backups')]); } catch (e) { body.innerHTML = `<div class="warn">${esc(errMsg(e))}</div>`; return; }
    body.innerHTML = `<div class="set-sec"><h3>Database</h3>
      <div class="set-row"><div class="lbl">All your notes live in one file<div class="path">${esc(info.db_path)}</div>
        <div class="sub">${info.notes.toLocaleString()} notes · ${info.folders.toLocaleString()} folders · ${fmtSize(info.size_bytes)}</div></div></div>
      <div class="set-row"><div class="lbl">Move the database<div class="sub">Put it in another folder, such as a Syncthing or OneDrive folder. Only open it on one computer at a time.</div></div>
        <button class="btn" data-a="move">Move…</button><button class="btn" data-a="default">Use default</button></div>
      <div class="set-row"><div class="lbl">Show the database file</div><button class="btn" data-a="reveal">Show in folder</button></div>
      <h3>Backups</h3>
      <div class="set-row"><div class="lbl">Automatic backups<div class="sub">A copy is made when the app opens and every hour while you edit. The last 10 are kept.</div></div><button class="btn" data-a="backup">Back up now</button></div>
      <div class="backup-list">${backups.length ? backups.map((b) => `<div class="b"><span class="when">${esc(new Date(b.modified).toLocaleString())}</span><span class="size">${fmtSize(b.size_bytes)}</span><button class="small-btn" data-restore="${esc(b.name)}">Restore</button></div>`).join('') : '<div class="b"><span class="when" style="color:var(--faint)">No backups yet.</span></div>'}</div>
      <h3>Export and import</h3>
      <div class="set-row"><div class="lbl">Export everything as one .an file<div class="sub">An Atomic Notes file only this app opens, with an optional password. Great for moving to another PC.</div></div><button class="btn" data-a="an-export">Export .an…</button><button class="btn" data-a="an-import">Import .an…</button></div>
      <div class="set-row"><div class="lbl">Export every note as .md / .txt files in folders that mirror your tree</div><button class="btn" data-a="export">Export all…</button></div>
      <div class="set-row"><div class="lbl">Bring in existing text files. You can also drag files or folders onto the sidebar.</div><button class="btn" data-a="impf">Import files…</button><button class="btn" data-a="impd">Import folder…</button></div></div>`;
    body.onchange = null;
    body.onclick = async (e) => {
      const rs = e.target.closest('[data-restore]');
      if (rs) {
        if (!(await confirmBox('Restore this backup?', 'Your notes will be replaced with this backup. A copy of how things are right now is saved as a backup first, so you can undo this.', 'Restore'))) return;
        try { await saveAll(); await invoke('restore_backup', { name: rs.dataset.restore }); await reloadAll('Backup restored'); } catch (err) { fail(err); }
        return;
      }
      const a = e.target.closest('[data-a]');
      if (!a) return;
      const act = a.dataset.a;
      try {
        if (act === 'backup') { await saveAll(); await invoke('backup_now'); toast('Backup made'); drawSettings('data'); }
        if (act === 'export') { closeModal(); exportNotes(null); }
        if (act === 'an-export') { closeModal(); anExport(null); }
        if (act === 'an-import') { closeModal(); anImportPick(); }
        if (act === 'impf') { closeModal(); importFiles(null); }
        if (act === 'impd') { closeModal(); importFolder(null); }
        if (act === 'reveal') await invoke('reveal_db');
        if (act === 'move') {
          await saveAll();
          const st = await invoke('move_db_dialog');
          if (st === 'cancelled') return;
          if (st === 'exists') {
            if (!(await confirmBox('A database is already there', 'That folder already has an Atomic Notepad database. Open it instead? Your current notes stay where they are.', 'Open it'))) return;
            await invoke('move_db_confirm');
          }
          await reloadAll('Database location changed');
        }
        if (act === 'default') {
          if (!(await confirmBox('Use the default location?', 'Atomic Notepad will open the database in its default folder. The database in the current folder is left where it is.', 'Switch'))) return;
          await saveAll();
          await invoke('reset_db_location');
          await reloadAll('Using the default database location');
        }
      } catch (err) { fail(err); }
    };
  } else if (sec === 'pw') {
    const st = await rawInvoke('vault_status');
    S.vault = st; S.encEnabled = st.exists;
    const seg = `<div class="seg" data-k="autoLock">${[[0, 'Off'], [5, '5 min'], [15, '15 min'], [30, '30 min'], [60, '1 hour']].map(([k, v]) => `<button data-v="${k}" class="${+S.ui.autoLock === k ? 'on' : ''}">${v}</button>`).join('')}</div>`;
    body.innerHTML = `<div class="set-sec"><h3>Encrypted folders</h3>
      ${st.exists ? `
      <div class="set-row"><div class="lbl">Master password is set · <b>${st.unlocked ? 'unlocked' : 'locked'}</b>
        <div class="sub">${st.encItems} encrypted note${st.encItems === 1 ? '' : 's'} and folder${st.encItems === 1 ? '' : 's'}. Right-click a folder → Encrypt… or Remove encryption…</div></div>
        ${st.unlocked ? '<button class="btn" data-a="lock">Lock now</button>' : '<button class="btn" data-a="unlock">Unlock…</button>'}</div>
      ${st.conflict ? '<div class="set-row"><div class="lbl">This PC’s master password is different from your account’s<div class="sub">Combine them so every desktop opens every encrypted folder.</div></div><button class="btn primary" data-a="merge">Combine…</button></div>' : ''}
      <div class="set-row"><div class="lbl">Change master password<div class="sub">Nothing is re-encrypted; it just takes a moment. Your other desktops pick it up when they sync.</div></div><button class="btn" data-a="change">Change…</button></div>
      <div class="set-row"><div class="lbl">Recovery key<div class="sub">Opens your encrypted folders if you forget the password.</div></div><button class="btn" data-a="recover">Forgot password…</button><button class="btn" data-a="newrec">New recovery key…</button></div>
      <div class="set-row"><div class="lbl">Remove master password<div class="sub">Every encrypted folder becomes a normal folder first.</div></div><button class="btn danger" data-a="remove">Remove…</button></div>`
      : `<div class="set-row"><div class="lbl">No master password yet<div class="sub">Set one to encrypt the folders you choose. Everything else stays normal.</div></div><button class="btn primary" data-a="create">Set a master password…</button></div>`}
      <div class="set-row"><div class="lbl">Lock again automatically<div class="sub">After this long with no typing or clicking. Off: stays unlocked until you close the app.</div></div>${seg}</div>
      <div class="warn" style="margin-top:12px">Encrypted with AES-256-GCM; the master password goes through Argon2id (64 MB, 3 passes per guess). If you forget the master password <b>and</b> lose the recovery key, nobody can open encrypted folders. After 3 wrong passwords the app makes you wait (30 seconds, then 1, 5, 15 and 60 minutes).</div></div>`;
    body.onchange = null;
    body.onclick = async (e) => {
      const sb = e.target.closest('.seg button');
      if (sb) { setUi('autoLock', +sb.dataset.v); $$('button', sb.parentElement).forEach((x) => x.classList.toggle('on', x === sb)); S.lastActive = Date.now(); return; }
      const a = e.target.closest('[data-a]');
      if (!a) return;
      const act = a.dataset.a;
      if (act === 'lock') { closeModal(); lockNow(); return; }
      if (act === 'unlock') { closeModal(); if (await ensureUnlocked()) openSettings('pw'); return; }
      if (act === 'create') { closeModal(); if (await setMasterPassword()) openSettings('pw'); return; }
      if (act === 'recover') { closeModal(); await recoverFlow(); openSettings('pw'); return; }
      if (act === 'merge') { closeModal(); vaultAsked = false; await maybeVaultConflict(); return; }
      await saveAll();
      const spec = {
        change: { title: 'Change master password', fields: [{ label: 'Current password', type: 'password' }, { label: 'New password', type: 'password' }, { label: 'Type the new one again', type: 'password' }], ok: 'Save', meter: 1 },
        newrec: { title: 'New recovery key', fields: [{ label: 'Master password', type: 'password' }], ok: 'Make a new key', intro: 'Your old recovery key will stop working.' },
        remove: { title: 'Remove master password', fields: [{ label: 'Master password', type: 'password' }], ok: 'Remove', intro: 'Every encrypted folder is decrypted first, and becomes readable on the server if you sync.' },
      }[act];
      if (!spec) return;
      for (;;) {
        const r = await promptBox(spec.title, '', { fields: spec.fields, ok: spec.ok, meter: spec.meter ?? -1, intro: spec.intro || '' });
        if (!r) return;
        const v = r.values;
        try {
          if (act === 'change') {
            if (v[1] !== v[2]) throw new Error('The new passwords don’t match');
            await invoke('vault_change', { oldPassword: v[0], newPassword: v[1] });
            r.close(); toast('Master password changed.');
          } else if (act === 'newrec') {
            const code = await invoke('vault_new_recovery', { password: v[0] });
            r.close(); await recoveryKeyBox(code);
          } else if (act === 'remove') {
            await invoke('vault_remove', { password: v[0] });
            r.close(); await loadTree(); renderTree(); toast('Master password removed. Nothing is encrypted now.');
          }
          openSettings('pw');
          return;
        } catch (err) {
          const pe = pwError(err);
          if (pe.wait) { r.close(); toast(`Too many wrong passwords. Try again in ${fmtWait(pe.wait)}.`); return; }
          toast(pe.msg);
        }
      }
    };
  } else if (sec === 'srv') {
    let st = S.srv;
    try { st = await rawInvoke('server_status'); S.srv = st; } catch {}
    if (!st.connected) {
      body.innerHTML = `<div class="set-sec"><h3>Atomic Notes server</h3>
        <div class="sub" style="color:var(--dim);margin-bottom:10px">Connect to your Atomic Notes server to keep the notes on this PC and the server the same, use them in the browser, and share with others. This PC keeps working offline and catches up when it can reach the server.</div>
        ${st.info && st.info.state === 'signed_out' ? `<div class="warn" style="margin-bottom:10px">${esc(st.info.message)}</div>` : ''}
        <label class="fld-lbl">Server address</label><input class="field" id="sv-url" placeholder="192.168.1.50:8085" value="${esc((st.url || '').replace(/^http:\/\//, ''))}" spellcheck="false">
        <label class="fld-lbl">Username</label><input class="field" id="sv-user" value="${esc(st.user || '')}" spellcheck="false" autocomplete="username">
        <label class="fld-lbl">Password</label><input class="field" id="sv-pw" type="password" autocomplete="current-password">
        <div class="err-text" id="sv-err" style="min-height:18px"></div>
        <div style="display:flex;gap:8px"><button class="btn primary" data-a="login">Log in</button><button class="btn" data-a="create">Create account</button></div>
        <div class="hint" style="margin-top:12px">The first time, notes on both sides are combined: nothing is deleted, matching notes aren’t duplicated, and a backup is made on each side first.</div></div>`;
      body.onclick = async (e) => {
        const a = e.target.closest('[data-a]');
        if (!a) return;
        const url = $('#sv-url').value.trim(), username = $('#sv-user').value.trim(), password = $('#sv-pw').value;
        if (!url || !username || !password) { $('#sv-err').textContent = 'Fill in all three.'; return; }
        $('#sv-err').textContent = 'Connecting…';
        $$('button', body).forEach((b) => { b.disabled = true; });
        try {
          S.srv = await rawInvoke('server_connect', { url, username, password, create: a.dataset.a === 'create' });
          toast(`Connected as ${S.srv.user}. Syncing…`);
          drawSyncState();
          openSettings('srv');
        } catch (err) {
          $('#sv-err').textContent = pwError(err).wait ? `Too many wrong passwords. Try again in ${fmtWait(pwError(err).wait)}.` : errMsg(err);
          $$('button', body).forEach((b) => { b.disabled = false; });
        }
      };
      return;
    }
    body.innerHTML = `<div class="set-sec"><h3>Atomic Notes server</h3>
      <div class="set-row"><div class="lbl">Connected to <b>${esc(st.url.replace(/^http:\/\//, ''))}</b> as <b>${esc(st.user)}</b>
        <div class="sub" id="sv-state">${esc(syncText(st.info) || 'Waiting to sync')}${st.info.message ? ` · ${esc(st.info.message)}` : ''}</div></div>
        <button class="btn" data-a="sync">Sync now</button><button class="btn" data-a="disc">Disconnect…</button></div>
      <div class="set-row"><div class="lbl">This PC<div class="sub">${esc(st.label)}</div></div></div></div>
      <div class="set-sec"><h3>Devices signed in to ${esc(st.user)}</h3><div id="dev-list"><div class="hint">Loading…</div></div></div>`;
    const drawDevices = async () => {
      let list = [];
      try { list = await srvApi('/api/auth/devices'); } catch { const el = $('#dev-list'); if (el) el.innerHTML = '<div class="hint">Can’t reach the server right now.</div>'; return; }
      const el = $('#dev-list');
      if (!el) return;
      el.innerHTML = list.map((d) => `<div class="set-row"><div class="lbl">${esc(d.label)}${d.kind === 'desktop' ? ' <span class="dim">· desktop app</span>' : ''}
        <div class="sub">${d.current ? 'This PC' : `Last used ${esc(new Date(d.lastSeen || d.created).toLocaleString([], { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' }))}`}</div></div>
        ${d.current ? '' : `<button class="btn" data-a="rmdev" data-id="${esc(d.id)}">Remove</button>`}</div>`).join('');
    };
    drawDevices();
    body.onclick = async (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      if (a.dataset.a === 'sync') { rawInvoke('sync_now'); toast('Syncing…'); return; }
      if (a.dataset.a === 'rmdev') { try { await srvApi('/api/auth/devices/remove', { id: a.dataset.id }); toast('Device removed.'); drawDevices(); } catch (err) { toast(errMsg(err)); } return; }
      if (a.dataset.a === 'disc') {
        if (!(await confirmBox('Disconnect from the server?', 'Your notes stay on this PC; they just stop syncing. Things other people shared with you are removed from this PC (they stay in their owner’s notes).', 'Disconnect'))) return;
        S.srv = await rawInvoke('server_disconnect');
        await loadTree(); renderTree(); drawSyncState(); drawRequests();
        openSettings('srv');
      }
    };
  } else if (sec === 'about') {
    const info = await invoke('db_info').catch(() => null);
    body.innerHTML = `<div class="set-sec" style="display:flex;gap:18px;align-items:center;padding:12px 0">
      <img src="icon.png" width="72" height="72" alt=""><div><div style="font-size:18px;font-weight:700">Atomic Notepad</div>
      <div style="color:var(--dim)">Version ${esc(S.upd?.current || '')} · quick, light notes with a folder tree</div>
      <div class="sub" style="color:var(--faint);margin-top:6px">${info ? `${info.notes.toLocaleString()} notes in ${info.folders.toLocaleString()} folders` : ''}</div>
      <div style="margin-top:10px"><button class="btn" id="ab-keys">Keyboard shortcuts</button></div></div></div>
      <div class="set-sec"><h3>Updates</h3>
        <label class="chk" style="display:flex;gap:8px;align-items:center"><input type="checkbox" id="up-auto"> Check for updates automatically</label>
        <div class="sub" style="color:var(--faint);margin:6px 0 10px">Asks updates.thejeffreyfamily.com whether a newer version exists. Nothing about you or your notes is sent. Updates download in the background and install when you close Atomic Notepad.</div>
        <div style="display:flex;gap:10px;align-items:center;flex-wrap:wrap"><button class="btn" id="up-check">Check now</button><button class="btn primary hidden" id="up-now">Install update</button><span id="up-line" style="color:var(--dim)"></span></div>
      </div>`;
    $('#ab-keys').onclick = showShortcuts;
    drawUpdate();
    $('#up-auto').onchange = async (e) => { try { S.upd = await invoke('update_set_auto', { on: e.target.checked }); drawUpdate(); } catch (er) { fail(er); } };
    $('#up-check').onclick = async () => { $('#up-line').textContent = 'Checking…'; S.upd = await invoke('update_check').catch(() => S.upd); drawUpdate(); if (S.upd.state === 'available') updateDialog(); };
    $('#up-now').onclick = () => updateDialog();
  }
}

// ---------------------------------------------------------------- updates
// When the app opens it asks the update server whether there's a newer
// version, and if so, this window asks before anything is downloaded.
function updateLine(u) {
  if (!u) return '';
  switch (u.state) {
    case 'checking': return 'Checking…';
    case 'up_to_date': return `You have the latest version (${u.current}).`;
    case 'available': return `Version ${u.latest} is available.`;
    case 'downloading': return `Downloading version ${u.latest}… ${Math.round((u.progress || 0) * 100)}%`;
    case 'installing': return 'Installing…';
    case 'error': return u.message || "Couldn't check for updates.";
    case 'off': return 'Automatic checks are off.';
    default: return '';
  }
}
function drawUpdate() {
  const u = S.upd;
  if (!u) return;
  if ($('#up-line')) {
    $('#up-auto').checked = u.auto;
    $('#up-line').textContent = updateLine(u);
    $('#up-now').classList.toggle('hidden', u.state !== 'available');
  }
  const dlg = $('#upd-dlg');
  if (dlg) {
    const busy = u.state === 'downloading' || u.state === 'installing';
    $('#upd-prog').hidden = !busy;
    $('#upd-bar').style.width = `${Math.round((u.state === 'installing' ? 1 : u.progress || 0) * 100)}%`;
    $('#upd-state').textContent = busy ? updateLine(u) : (u.message || '');
    $('#upd-state').style.color = busy ? '' : 'var(--danger, #e55)';
    for (const b of dlg.querySelectorAll('button[data-a]')) b.disabled = busy;
  }
}
const askedUpdate = new Set();
function updateDialog() {
  const u = S.upd;
  if (!u || u.state !== 'available') return;
  askedUpdate.add(u.latest);
  const notes = (u.notes || '').trim();
  const m = openModal(`<div class="m-head"><h2>Update available</h2></div>
    <div class="m-body" id="upd-dlg">
      <p style="margin:0 0 10px"><b>Atomic Notepad ${esc(u.latest)}</b> is ready to install. You have ${esc(u.current)}.</p>
      ${notes ? `<div style="white-space:pre-wrap;max-height:180px;overflow:auto;padding:10px 12px;border:1px solid var(--border);border-radius:8px;margin-bottom:10px;font-size:13px">${esc(notes)}</div>` : ''}
      <p style="margin:0;color:var(--dim);font-size:13px">Your notes stay exactly as they are. A backup is made first, then Atomic Notepad closes, updates and opens again.</p>
      <div id="upd-prog" hidden style="margin-top:14px"><div style="height:6px;border-radius:3px;background:var(--border);overflow:hidden"><div id="upd-bar" style="height:100%;width:0;background:var(--accent);transition:width .2s"></div></div></div>
      <div id="upd-state" style="margin-top:8px;font-size:13px;min-height:18px"></div>
    </div>
    <div class="m-foot"><button class="btn" data-a="no">Not now</button><button class="btn primary" data-a="yes">Install update</button></div>`, 'narrow');
  m.addEventListener('click', async (e) => {
    const a = e.target.closest('[data-a]');
    if (!a || a.disabled) return;
    if (a.dataset.a === 'no') { closeModal(); return; }
    await saveAll().catch(() => {});
    S.upd = { ...S.upd, state: 'downloading', progress: 0, message: '' };
    drawUpdate();
    try { await invoke('update_install'); }
    catch (er) { S.upd = await invoke('update_status').catch(() => S.upd); drawUpdate(); }
  });
  drawUpdate();
}
function onUpdate(u) {
  S.upd = u;
  drawUpdate();
  if (u.state === 'available' && !askedUpdate.has(u.latest)) {
    // Wait until any other window (like unlocking) is closed.
    const tryAsk = () => { if ($('#overlay').hidden) updateDialog(); else setTimeout(tryAsk, 1500); };
    tryAsk();
  }
}

async function reloadAll(msg) {
  closeModal();
  for (const t of [...S.tabs]) { t.dirty = false; closeTab(t.id, { silent: true }); }
  S.tabs = [];
  S.closedStack = [];
  showEmpty();
  await boot(true);
  saveUi();
  if (msg) toast(msg);
}

// ---------------------------------------------------------------- encrypted folders
// Lock again: encrypted notes close, everything else stays open.
async function lockNow() {
  await saveAll();
  for (const t of [...S.tabs]) { const it = S.items.get(t.id); if (it && it.enc) { t.dirty = false; t.ta.value = ''; closeTab(t.id, { silent: true }); } }
  await rawInvoke('lock').catch(fail);
  S.vault = await rawInvoke('vault_status');
  await loadTree(); renderTree(); renderTabs();
  if (!S.tabs.length) showEmpty();
  toast('Encrypted folders are locked.');
}
let unlockWaiters = null;
// Ask for the master password if something encrypted needs it. Resolves true once unlocked.
async function ensureUnlocked() {
  S.vault = await rawInvoke('vault_status');
  if (S.vault.unlocked) return true;
  if (!S.vault.exists) { toast('No master password is set.'); return false; }
  if (unlockWaiters) return new Promise((res) => unlockWaiters.push(res));
  unlockWaiters = [];
  return new Promise((resolve) => {
    unlockWaiters.push(resolve);
    S.unlocking = true;
    $('#lock').hidden = false;
    $('#lock-err').textContent = '';
    $('#lock-pw').value = '';
    setTimeout(() => $('#lock-pw').focus(), 30);
    rawInvoke('unlock_wait').then((w) => { if (w > 0) lockCountdown(w); }).catch(() => {});
  });
}
function finishUnlock(ok) {
  const w = unlockWaiters || [];
  unlockWaiters = null;
  S.unlocking = false;
  $('#lock').hidden = true;
  $('#lock-pw').value = '';
  w.forEach((f) => f(ok));
}
// Make sure a master password exists (offer to set one) and is unlocked.
async function ensureVault() {
  S.vault = await rawInvoke('vault_status');
  if (S.vault.exists) return ensureUnlocked();
  return setMasterPassword();
}
async function setMasterPassword() {
  for (;;) {
    const r = await promptBox('Set a master password', '', {
      fields: [{ label: 'Master password', type: 'password' }, { label: 'Type it again', type: 'password' }], ok: 'Set password', meter: 0,
      intro: 'It opens your encrypted folders, on this PC and any other desktop connected to your account. It needs to be strong enough to take decades to guess: 4 or 5 random words works well.',
    });
    if (!r) return false;
    try {
      if (r.values[0] !== r.values[1]) throw new Error('The passwords don’t match');
      const code = await invoke('vault_create', { password: r.values[0] });
      r.close();
      S.vault = await rawInvoke('vault_status');
      S.encEnabled = true;
      await recoveryKeyBox(code);
      return true;
    } catch (e) { toast(pwError(e).msg); }
  }
}
// Show a recovery key once, to write down or print.
function recoveryKeyBox(code, { converted = false } = {}) {
  return new Promise((resolve) => {
    const m = openModal(`<div class="m-head"><h2>Your recovery key</h2></div>
      <div class="m-body">${converted ? '<p style="margin-top:0">Your password now protects <b>encrypted folders</b>, and you get a recovery key with it.</p>' : ''}
        <p style="margin-top:0">If you ever forget your master password, this key opens your encrypted folders. <b>Write it down or print it</b> and keep it somewhere safe. It won’t be shown again.</p>
        <div class="rec-code">${esc(code)}</div></div>
      <div class="m-foot"><button class="btn" data-a="copy">Copy</button><button class="btn" data-a="print">Print</button><span style="flex:1"></span><button class="btn primary" data-a="done">I saved it</button></div>`, 'narrow');
    m.onclick = async (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      if (a.dataset.a === 'copy') { try { await navigator.clipboard.writeText(code); toast('Copied'); } catch { toast('Couldn’t copy: write it down instead.'); } }
      if (a.dataset.a === 'print') {
        let area = $('#print-area');
        if (!area) { area = document.createElement('div'); area.id = 'print-area'; document.body.appendChild(area); }
        area.className = 'print-text';
        area.textContent = `Atomic Notepad: recovery key\n\n${code}\n\nThis opens your encrypted folders if you forget your master password.\nKeep it somewhere safe. Made ${new Date().toLocaleString()}.`;
        const done = () => { window.removeEventListener('afterprint', done); area.textContent = ''; };
        window.addEventListener('afterprint', done);
        setTimeout(() => window.print(), 30);
      }
      if (a.dataset.a === 'done') { closeModal(); resolve(); }
    };
  });
}
// After converting a password from before 1.1: everything is still encrypted;
// choose what should stay that way.
async function migrationChooser() {
  await loadTree();
  const tops = (S.kids.get('root') || []).map((id) => S.items.get(id)).filter((it) => it && !it.virtual);
  if (!tops.length) { await invoke('finish_migration', { keep: [] }); return; }
  const rows = tops.map((it) => `<label class="chk mig-row"><input type="checkbox" data-id="${it.id}" checked> <span class="ico">${it.kind === 'folder' ? I.folder : I.note}</span> ${esc(it.title)}</label>`).join('');
  const m = openModal(`<div class="m-head"><h2>Which folders should stay encrypted?</h2></div>
    <div class="m-body"><p style="margin-top:0">Atomic Notepad now encrypts <b>chosen folders</b> instead of everything. Right now all of your notes are still encrypted.
      Untick the ones that don’t need it: they become normal notes you can open anywhere, including in the browser if you connect a server.</p>
      <div class="mig-list">${rows}</div><div class="hint">You can change this any time: right-click a folder → Encrypt… or Remove encryption…</div></div>
    <div class="m-foot"><button class="btn" data-a="later">Decide later</button><button class="btn primary" data-a="save">Save</button></div>`);
  return new Promise((resolve) => {
    m.onclick = async (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      if (a.dataset.a === 'later') { closeModal(); resolve(); return; }
      const keep = $$('input[data-id]', m).filter((x) => x.checked).map((x) => +x.dataset.id);
      try {
        await invoke('finish_migration', { keep });
        closeModal();
        S.vault = await rawInvoke('vault_status');
        await loadTree(); renderTree();
        toast(keep.length ? `${keep.length} kept encrypted.` : 'Nothing is encrypted now.');
      } catch (err) { fail(err); }
      resolve();
    };
  });
}
async function encryptItem(id) {
  const it = S.items.get(id);
  if (!it) return;
  if (!(await confirmBox(`Encrypt “${it.title}”?`, `Everything in it will only open in this app with your master password.${S.srv.connected ? ' On the server it’s stored locked: it can’t be opened in the browser or shared.' : ''}`, 'Encrypt'))) return;
  if (!(await ensureVault())) return;
  await saveAll();
  try { await invoke('encrypt_item', { id }); await loadTree(); renderTree(); renderTabs(); toast(`“${it.title}” is encrypted.`); } catch (e) { fail(e); }
}
async function decryptItem(id) {
  const it = S.items.get(id);
  if (!it) return;
  if (!(await confirmBox(`Remove encryption from “${it.title}”?`, `It becomes a normal ${it.kind}.${S.srv.connected ? ' The server (and your browser) will be able to read it.' : ''}`, 'Remove encryption'))) return;
  await saveAll();
  try { await invoke('decrypt_item', { id }); await loadTree(); renderTree(); renderTabs(); toast(`“${it.title}” isn’t encrypted anymore.`); } catch (e) { fail(e); }
}
let vaultAsked = false;
async function maybeVaultConflict() {
  if (vaultAsked) return;
  vaultAsked = true;
  for (;;) {
    const r = await promptBox('Combine master passwords', '', {
      fields: [{ label: 'This PC’s master password', type: 'password' }, { label: 'Your account’s master password (from your other desktop)', type: 'password' }], ok: 'Combine',
      intro: 'This PC has encrypted folders under a different master password than your account. Enter both: this PC switches to the account’s master password, so every desktop can open every encrypted folder.',
    });
    if (!r) return;
    try { await rawInvoke('vault_merge', { localPassword: r.values[0], accountPassword: r.values[1] }); r.close(); toast('Combined. This PC now uses your account’s master password.'); refreshLocal(); return; }
    catch (e) { const pe = pwError(e); if (pe.wait) { r.close(); toast(`Too many wrong passwords. Try again in ${fmtWait(pe.wait)}.`); return; } toast(pe.msg); }
  }
}

// ---------------------------------------------------------------- server: sync, sharing, edit locks
const srvApi = (path, body = {}) => rawInvoke('server_api', { path, body });
function syncText(info) {
  switch (info && info.state) {
    case 'syncing': return 'Syncing…';
    case 'ok': return info.lastOk ? `Synced ${new Date(info.lastOk).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}` : 'Synced';
    case 'offline': return 'Offline: will sync later';
    case 'signed_out': return 'Signed out of server';
    case 'error': return 'Sync problem';
    default: return '';
  }
}
function drawSyncState() {
  const el = $('#st-sync');
  if (!el) return;
  const info = S.srv.info || {};
  el.textContent = S.srv.connected || info.state === 'signed_out' ? syncText(info) : '';
  el.title = info.message || 'Settings > Server';
  el.className = info.state === 'error' || info.state === 'signed_out' ? 'bad' : info.state === 'offline' ? 'dim' : '';
}
// Pull the latest from the local database after a sync brought changes.
let refreshingLocal = false;
async function refreshLocal() {
  if (refreshingLocal) return;
  refreshingLocal = true;
  try {
    S.vault = await rawInvoke('vault_status');
    await loadTree();
    for (const t of [...S.tabs]) {
      const it = S.items.get(t.id);
      if (!it || isHidden(t.id)) { if (!t.dirty && !t.saving) closeTab(t.id, { silent: true }); continue; }
      if (!t.dirty && !t.saving && t.loaded && it.updated !== t.updated && !it.locked) {
        const c = await rawInvoke('get_note', { id: t.id }).catch(() => null);
        if (c != null && !t.dirty) {
          const pos = t.ta.selectionStart;
          t.ta.value = c; t.updated = it.updated;
          if (it.share_id != null) { const m = it.view === 'preview' ? 'preview' : 'edit'; if (m !== t.mode) { t.mode = m; if (t.id === S.active) activate(t.id, false); } }
          t.ta.setSelectionRange(Math.min(pos, c.length), Math.min(pos, c.length));
          if (t.mode === 'preview' && t.id === S.active) renderPreview(t);
        }
      }
    }
    if (!S.tabs.length) showEmpty();
    renderTree(); renderTabs(); updateTitle(); updateStatus();
    if (S.vault.conflict) maybeVaultConflict();
  } catch {} finally { refreshingLocal = false; }
}
async function shareDialog(id) {
  const it = S.items.get(id);
  if (!it) return;
  if (!it.synced) { rawInvoke('sync_now'); return toast('It hasn’t reached the server yet. Try again in a moment.'); }
  let users, cur;
  try { [users, cur] = await Promise.all([srvApi('/api/users'), srvApi('/api/share/get', { uid: it.uid })]); } catch (e) { return toast(e === 'OFFLINE' ? 'Can’t reach the server right now.' : errMsg(e)); }
  const perms = new Map((cur.shares || []).map((x) => [x.user.toLowerCase(), x.perm]));
  const rows = users.map((u) => {
    const p = perms.get(u.username.toLowerCase()) || '';
    return `<div class="set-row"><div class="lbl">${esc(u.username)}</div>
      <select class="field sh-perm" data-user="${esc(u.username)}" style="width:150px">
        <option value=""${p ? '' : ' selected'}>Not shared</option><option value="edit"${p === 'edit' ? ' selected' : ''}>Can edit</option>
        <option value="view"${p === 'view' ? ' selected' : ''}>View only</option></select></div>`;
  }).join('');
  const m = openModal(`<div class="m-head"><h2>Share “${esc(it.title)}”</h2><button class="icon-btn" data-close>${I.x}</button></div>
    <div class="m-body">${users.length ? `<div class="hint" style="padding:0 0 8px">People you share with see it under “Shared with me”. Only one person edits a note at a time; the others watch it update. They can ask you to delete things, but only you can.</div>${rows}`
      : '<div class="hint">Nobody else has an account on the server yet.</div>'}</div>
    <div class="m-foot"><button class="btn" data-close>Cancel</button>${users.length ? '<button class="btn primary" data-a="save">Save</button>' : ''}</div>`, 'narrow');
  $$('[data-close]', m).forEach((b) => { b.onclick = closeModal; });
  const save = $('[data-a="save"]', m);
  if (save) save.onclick = async () => {
    const shares = $$('.sh-perm', m).filter((sel) => sel.value).map((sel) => ({ user: sel.dataset.user, perm: sel.value }));
    try { await srvApi('/api/share/set', { uid: it.uid, shares }); closeModal(); rawInvoke('sync_now'); toast(shares.length ? `Shared with ${shares.map((x) => x.user).join(', ')}.` : 'Not shared anymore.'); }
    catch (e) { toast(errMsg(e)); }
  };
}
async function requestDelete(id) {
  const it = S.items.get(id);
  if (!it) return;
  if (!(await confirmBox(`Ask ${it.owner} to delete “${it.title}”?`, `Only ${it.owner} can delete it. They’ll see your request and decide.`, 'Ask them'))) return;
  try { const r = await srvApi('/api/share/request_delete', { shareId: it.share_id, uid: it.uid }); toast(`Asked ${r.owner} to delete it.`); } catch (e) { toast(e === 'OFFLINE' ? 'Can’t reach the server right now.' : errMsg(e)); }
}
async function leaveShare(id) {
  const it = S.items.get(id);
  if (!it) return;
  if (!(await confirmBox(`Remove “${it.title}” from your list?`, `It stays in ${it.owner}’s notes. They can share it with you again.`, 'Remove'))) return;
  try { await srvApi('/api/share/leave', { shareId: it.share_id }); rawInvoke('sync_now'); toast('Removed. It disappears after the next sync.'); } catch (e) { toast(errMsg(e)); }
}
function drawRequests() {
  const bar = $('#reqbar');
  const list = (S.srv.info && Array.isArray(S.srv.info.requests)) ? S.srv.info.requests : [];
  const r = list[0];
  bar.hidden = !r;
  if (!r) return;
  const mine = [...S.items.values()].find((x) => x.uid === r.uid && x.share_id == null);
  bar.innerHTML = `<span>${I.share}</span><span class="txt"><b>${esc(r.from)}</b> asked you to delete <b>“${esc(r.title)}”</b>${list.length > 1 ? ` <span class="dim">(+${list.length - 1} more)</span>` : ''}</span>
    ${mine ? '<button class="btn" data-a="show">Show</button>' : ''}<button class="btn" data-a="keep">Keep it</button><button class="btn danger" data-a="del">Move to Trash</button>`;
  bar.onclick = async (e) => {
    const a = e.target.closest('[data-a]');
    if (!a) return;
    if (a.dataset.a === 'show') { if (mine.kind === 'note') openNote(mine.id); else revealInTree(mine.id); return; }
    try {
      await srvApi('/api/share/resolve', { id: r.id, approve: a.dataset.a === 'del' });
      list.shift(); drawRequests();
      rawInvoke('sync_now');
      if (a.dataset.a === 'del') toast(`Moved “${r.title}” to the Trash.`);
    } catch (err) { toast(errMsg(err)); }
  };
}
// One editor at a time (only while connected): others see the note read-only,
// updating as it changes, with Take over.
function applyReadOnly(tab) {
  const watching = tab.lockHolder && !tab.lockMine;
  tab.ta.readOnly = tab.perm === 'view' || !!watching;
  if (tab.id === S.active) drawNotebar();
}
function drawNotebar() {
  const bar = $('#notebar');
  const tab = activeTab();
  let html = '';
  if (tab && tab.lockHolder && !tab.lockMine) {
    const h = tab.lockHolder;
    const who = h.me ? 'You’re' : `<b>${esc(h.name)}</b> is`;
    html = tab.lockWaiting ? `<span>${I.lock}</span><span class="txt">Asking ${h.me ? 'your other device' : esc(h.name)} to finish and hand over…</span>`
      : `<span>${I.lock}</span><span class="txt">${who} editing this${h.me ? ' somewhere else' : ''}${h.device ? ` (${esc(h.device)})` : ''}. You’re seeing their changes as they sync.</span><button class="btn primary" data-a="take">${h.me ? 'Edit here' : 'Take over'}</button>`;
  } else if (tab && tab.perm === 'view') {
    html = `<span>${I.share}</span><span class="txt">Shared by <b>${esc(tab.owner)}</b> as view only.</span>`;
  }
  bar.innerHTML = html;
  bar.hidden = !html;
  bar.onclick = (e) => { if (e.target.closest('[data-a="take"]')) takeOver(); };
}
function lockable(tab) { const it = tab && S.items.get(tab.id); return S.srv.connected && tab && tab.loaded && it && it.synced && !it.locked; }
function lockBody(tab) { const it = S.items.get(tab.id); return { uid: it.uid, shareId: it.share_id ?? null, client: S.srv.deviceId, device: S.srv.label }; }
function lockOpen(tab) {
  if (S.lk.tab && S.lk.tab !== tab) lockRelease(S.lk.tab);
  S.lk.tab = tab;
  if (!S.lk.timer) S.lk.timer = setInterval(lockPoll, 2000);
  lockPoll();
}
function lockRelease(tab) {
  if (!tab) return;
  if (tab.lockMine && S.items.get(tab.id)) srvApi('/api/lock/release', lockBody(tab)).catch(() => {});
  tab.lockMine = false;
  if (S.lk.tab === tab) S.lk.tab = null;
}
let lastLiveSync = 0;
async function lockPoll() {
  const tab = S.lk.tab;
  if (!lockable(tab) || S.lk.busy || document.visibilityState !== 'visible') return;
  if (!tabById(tab.id)) { S.lk.tab = null; return; }
  S.lk.busy = true;
  try {
    const was = tab.lockHolder;
    let r;
    if (tab.lockMine) {
      const typing = S.lk.typed; S.lk.typed = false;
      r = await srvApi('/api/lock/beat', { ...lockBody(tab), typing });
      if (r.release) {
        await saveTab(tab); rawInvoke('sync_now');
        await new Promise((res) => setTimeout(res, 2500)); // let it reach the server
        await srvApi('/api/lock/release', lockBody(tab));
        tab.lockMine = false; tab.lockHolder = { name: r.takenBy || 'Someone', device: '' };
        if (tab.id === S.active) toast(`${r.takenBy || 'Someone'} took over editing. Your changes were saved.`);
      } else if (!r.mine) { tab.lockMine = false; tab.lockHolder = r.holder || null; }
    } else {
      r = await srvApi('/api/lock/open', lockBody(tab));
      tab.lockMine = !!r.mine;
      tab.lockHolder = r.mine ? null : (r.holder || null);
      tab.lockWaiting = !!r.waiting;
      if (r.mine && was && tab.id === S.active) toast('You can edit this now.');
    }
    // Live view: changed on the server, so sync now.
    const it = S.items.get(tab.id);
    if (r && it && r.updated && r.updated !== it.updated && !tab.dirty && Date.now() - lastLiveSync > 2000) { lastLiveSync = Date.now(); rawInvoke('sync_now'); }
    applyReadOnly(tab);
  } catch (e) {
    // Offline or not on the server yet: just edit locally.
    tab.lockMine = false; tab.lockHolder = null; applyReadOnly(tab);
  } finally { S.lk.busy = false; }
}
async function takeOver() {
  const tab = activeTab();
  if (!tab) return;
  try {
    const r = await srvApi('/api/lock/takeover', lockBody(tab));
    tab.lockMine = !!r.mine; tab.lockWaiting = !!r.waiting;
    if (r.mine) tab.lockHolder = null;
    applyReadOnly(tab);
    for (let i = 0; i < 12 && !tab.lockMine && tabById(tab.id); i++) {
      await new Promise((res) => setTimeout(res, 800));
      S.lk.busy = false;
      await lockPoll();
    }
    if (tab.lockMine) { rawInvoke('sync_now'); tab.ta.focus(); }
  } catch (e) { toast(errMsg(e)); }
}
function wipeData() {
  // Drop every title and note from memory and the page while locked.
  S.items = new Map();
  S.kids = new Map();
  S.selected = null;
  $('#tree').innerHTML = '';
  $('#tabs').innerHTML = '';
  $('#f-find').value = '';
  $('#f-rep').value = '';
  closeFind();
  closeMenu();
  updateTitle();
}
function saveSessionNow() {
  const session = { tabs: S.tabs.filter((t) => !t.preview).map((t) => t.id), active: S.active, trashOpen: S.trashOpen };
  return invoke('set_setting', { key: 'session', value: JSON.stringify(session) }).catch(() => {});
}
function lockScreen() {
  if (S.locked) return;
  S.locked = true;
  closeModal();
  wipeData();
  $('#lock').hidden = false;
  $('#lock-err').textContent = '';
  $('#lock-pw').value = '';
  setTimeout(() => $('#lock-pw').focus(), 30);
  invoke('unlock_wait').then((w) => { if (w > 0) lockCountdown(w); }).catch(() => {});
}
let lockTimer = null;
function lockCountdown(secs) {
  clearInterval(lockTimer);
  const inp = $('#lock-pw');
  const btn = $('#lock-form button');
  const end = Date.now() + secs * 1000;
  inp.disabled = true; btn.disabled = true; inp.value = '';
  const tick = () => {
    const left = Math.ceil((end - Date.now()) / 1000);
    if (left <= 0) {
      clearInterval(lockTimer);
      inp.disabled = false; btn.disabled = false;
      $('#lock-err').textContent = '';
      inp.focus();
      return;
    }
    $('#lock-err').textContent = `Too many wrong passwords. Try again in ${fmtWait(left)}.`;
  };
  tick();
  lockTimer = setInterval(tick, 1000);
}
$('#lock-cancel').addEventListener('click', () => finishUnlock(false));
$('#lock-forgot').addEventListener('click', async (e) => { e.preventDefault(); finishUnlock(false); recoverFlow(); });
async function recoverFlow() {
  for (;;) {
    const r = await promptBox('Forgot the master password?', '', {
      fields: [{ label: 'Recovery key', type: 'text' }, { label: 'New master password', type: 'password' }, { label: 'Type it again', type: 'password' }], ok: 'Reset password', meter: 1,
      intro: 'Type the recovery key you wrote down or printed (dashes optional), then choose a new master password.',
    });
    if (!r) return;
    try {
      if (r.values[1] !== r.values[2]) throw new Error('The new passwords don’t match');
      await invoke('vault_recover', { code: r.values[0], newPassword: r.values[1] });
      r.close();
      S.vault = await rawInvoke('vault_status');
      await loadTree(); renderTree();
      toast('Master password changed. Your encrypted folders are open.');
      return;
    } catch (e) { toast(pwError(e).msg); }
  }
}
$('#lock-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const pw = $('#lock-pw').value;
  if (!pw || $('#lock-pw').disabled) return;
  $('#lock-err').textContent = 'Unlocking…';
  $('#lock-form button').disabled = true;
  try {
    const res = await rawInvoke('unlock', { password: pw });
    $('#lock-form button').disabled = false;
    S.vault = await rawInvoke('vault_status');
    S.encEnabled = true;
    S.lastActive = Date.now();
    await loadTree(); renderTree(); renderTabs();
    finishUnlock(true);
    if (res && res.recovery) await recoveryKeyBox(res.recovery, { converted: true });
    if (S.vault.migratePending) await migrationChooser();
  } catch (err) {
    $('#lock-form button').disabled = false;
    const pe = pwError(err);
    if (pe.wait) { lockCountdown(pe.wait); return; }
    $('#lock-err').textContent = pe.msg;
    $('#lock-pw').select();
  }
});

// ---------------------------------------------------------------- misc actions
function zoom(d) { setUi('fontSize', d === 0 ? 15 : Math.max(9, Math.min(36, S.ui.fontSize + d))); toast(`Text size ${S.ui.fontSize}px`); }
function cycleTheme() {
  const i = THEMES.findIndex((t) => t.id === S.ui.theme);
  const n = THEMES[(i + 1) % THEMES.length];
  setUi('theme', n.id);
  toast(`Theme: ${n.name}`);
}
function toggleSidebar() { setUi('sidebarOpen', !S.ui.sidebarOpen); if (S.ui.sidebarOpen) { renderTree(); } }
function cycleTab(dir) {
  if (!S.tabs.length) return;
  const i = S.tabs.findIndex((t) => t.id === S.active);
  const n = S.tabs[(i + dir + S.tabs.length) % S.tabs.length];
  activate(n.id);
}

// ---------------------------------------------------------------- global keys
document.addEventListener('keydown', (e) => {
  const ctrl = e.ctrlKey || e.metaKey;
  const k = e.key.toLowerCase();
  if (S.locked) { if (ctrl && ['r', 'p', 'f', 'g', 'u', 's'].includes(k)) e.preventDefault(); return; }
  if (e.key === 'Escape') {
    if (menuEl) return closeMenu();
    if (!$('#overlay').hidden) return closeModal();
    if (S.find.open) return closeFind();
  }
  if (e.key === 'F5' || (ctrl && k === 'r')) { e.preventDefault(); return; }
  if (!$('#overlay').hidden) {
    if (ctrl && ['p', 's', 'g', 'u'].includes(k)) e.preventDefault();
    return;
  }
  const inTree = document.activeElement === $('#tree');
  if (e.key === 'F1') { e.preventDefault(); return showShortcuts(); }
  if (e.key === 'F3') { e.preventDefault(); if (!S.find.open) return openFind(false); return runFind(true, e.shiftKey); }
  if (e.key === 'F2' && S.selected != null && (inTree || !activeTab())) { e.preventDefault(); return startRename(S.selected); }
  if (inTree && treeKeys(e)) return;
  if (!ctrl) return;
  const handled = () => { e.preventDefault(); e.stopPropagation(); };
  if (e.shiftKey) {
    if (k === 'n') { handled(); return newFolder(); }
    if (k === 'f') { handled(); return searchAll(); }
    if (k === 's') { handled(); return saveNoteAs(); }
    if (k === 'p') { handled(); return printNote(); }
    if (k === 't') { handled(); const id = S.closedStack.pop(); if (id != null && S.items.has(id) && !isHidden(id)) openNote(id); return; }
    if (k === 'l') { handled(); return cycleTheme(); }
    if (e.key === 'Tab') { handled(); return cycleTab(-1); }
    return;
  }
  if (e.key === 'Tab') { handled(); return cycleTab(1); }
  if (/^[1-9]$/.test(e.key)) { handled(); const t = e.key === '9' ? S.tabs[S.tabs.length - 1] : S.tabs[+e.key - 1]; if (t) activate(t.id); return; }
  switch (k) {
    case 'b': handled(); return toggleSidebar();
    case 'n': handled(); return newNote();
    case 'o': handled(); return openTextFile();
    case 's': handled(); { const t = activeTab(); if (t) { t.dirty = true; saveTab(t).then(() => toast('Saved')); } } return;
    case 'w': handled(); if (S.active != null) closeTab(S.active); return;
    case 'p': handled(); return quickOpen();
    case 'f': handled(); return openFind(false);
    case 'h': handled(); return openFind(true);
    case 'g': handled(); return goToLine();
    case 'e': handled(); return togglePreview();
    case ',': handled(); return openSettings();
    case '=': case '+': handled(); return zoom(1);
    case '-': handled(); return zoom(-1);
    case '0': handled(); return zoom(0);
    case 'u': case 'j': handled(); return;
    default:
  }
}, true);

function visibleRows() { return $$('#tree .row:not([data-pinned])'); }
function treeKeys(e) {
  const rows = visibleRows();
  if (!rows.length) return false;
  let idx = rows.findIndex((r) => +r.dataset.id === S.selected);
  const sel = S.items.get(S.selected);
  const go = (i) => { const r = rows[Math.max(0, Math.min(rows.length - 1, i))]; S.selected = +r.dataset.id; renderTree(); const nr = $(`#tree .row[data-id="${S.selected}"]:not([data-pinned])`); if (nr) nr.scrollIntoView({ block: 'nearest' }); };
  switch (e.key) {
    case 'ArrowDown': e.preventDefault(); go(idx + 1); return true;
    case 'ArrowUp': e.preventDefault(); go(idx < 0 ? 0 : idx - 1); return true;
    case 'Home': e.preventDefault(); go(0); return true;
    case 'End': e.preventDefault(); go(rows.length - 1); return true;
    case 'ArrowRight': e.preventDefault(); if (sel && sel.kind === 'folder' && !sel.trashed) { if (!sel.expanded) toggleFolder(sel.id, true); else go(idx + 1); } return true;
    case 'ArrowLeft': e.preventDefault(); if (sel && sel.kind === 'folder' && sel.expanded && !sel.trashed) toggleFolder(sel.id, false); else if (sel && sel.parent_id != null && !sel.trashed) { S.selected = sel.parent_id; renderTree(); } return true;
    case 'Enter': e.preventDefault(); if (sel) { if (sel.kind === 'folder') toggleFolder(sel.id); else if (!sel.trashed) openNote(sel.id); } return true;
    case 'Delete': e.preventDefault(); if (sel) { if (sel.trashed) deleteForever(sel.id); else trashItem(sel.id); } return true;
    default: return false;
  }
}

// ---------------------------------------------------------------- wiring
function wire() {
  $('#btn-sidebar').innerHTML = I.menu;
  $('#btn-new').innerHTML = I.plus;
  $('#btn-search').innerHTML = I.search;
  $('#btn-preview').innerHTML = I.eye;
  $('#btn-menu').innerHTML = I.dots;
  $('#btn-goback').innerHTML = I.goback;
  $('#btn-goback').onclick = goBack;
  $('#sb-new-note').innerHTML = I.noteNew;
  $('#sb-new-folder').innerHTML = I.folderNew;
  $('#sb-collapse').innerHTML = I.collapse;
  $('#sb-more').innerHTML = I.dots;
  $('#f-prev').innerHTML = I.up;
  $('#f-next').innerHTML = I.down;
  $('#f-close').innerHTML = I.x;
  $('#f-toggle-rep').innerHTML = I.chev;

  $('#btn-sidebar').onclick = toggleSidebar;
  $('#btn-new').onclick = () => newNote();
  $('#btn-search').onclick = searchAll;
  $('#btn-preview').onclick = togglePreview;
  $('#btn-menu').onclick = (e) => { const r = e.currentTarget.getBoundingClientRect(); showMenu(r.right - 240, r.bottom + 4, appMenu()); };
  $('#sb-new-note').onclick = () => newNote();
  $('#sb-new-folder').onclick = () => newFolder();
  $('#sb-collapse').onclick = collapseAll;
  $('#sb-more').onclick = (e) => {
    const r = e.currentTarget.getBoundingClientRect();
    showMenu(r.left, r.bottom + 4, [
      { label: 'Import .an file…', run: anImportPick },
      { label: 'Import text files…', run: () => importFiles() }, { label: 'Import a folder…', run: () => importFolder() },
      { label: 'Export all as .an file…', run: () => anExport(null) },
      { label: 'Export all as text files…', run: () => exportNotes(null) }, '-',
      { label: 'Sort: by hand', check: S.ui.sort === 'manual', run: () => { setUi('sort', 'manual'); rebuildKids(); renderTree(); } },
      { label: 'Sort: A–Z', check: S.ui.sort === 'alpha', run: () => { setUi('sort', 'alpha'); rebuildKids(); renderTree(); } },
      { label: 'Sort: last edited', check: S.ui.sort === 'updated', run: () => { setUi('sort', 'updated'); rebuildKids(); renderTree(); } },
      '-', { label: 'Empty Trash…', danger: true, run: emptyTrash },
    ]);
  };
  $('#empty').addEventListener('click', (e) => {
    const b = e.target.closest('[data-act]');
    if (!b) return;
    ({ 'new-note': () => newNote(), 'quick-open': quickOpen, 'toggle-sidebar': () => { if (!S.ui.sidebarOpen) toggleSidebar(); $('#tree').focus(); } })[b.dataset.act]();
  });

  // tree mouse
  const tree = $('#tree');
  tree.addEventListener('click', (e) => {
    const sec = e.target.closest('.sec[data-sec="trash"]');
    if (sec) { S.trashOpen = !S.trashOpen; renderTree(); saveSession(); return; }
    const row = e.target.closest('.row');
    if (!row) return;
    const id = +row.dataset.id;
    const it = S.items.get(id);
    if (!it) return;
    if (row.dataset.pinned) { if (it.kind === 'note') { openNote(id); revealInTreeQuiet(id); } else revealInTree(id); return; }
    S.selected = id;
    if (it.trashed) { renderTree(); return; }
    if (it.kind === 'folder') toggleFolder(id);
    else openNote(id, { preview: true, focus: false });
  });
  tree.addEventListener('dblclick', (e) => {
    const row = e.target.closest('.row');
    if (!row) return;
    const it = S.items.get(+row.dataset.id);
    if (it && it.kind === 'note' && !it.trashed) openNote(it.id, { preview: false, focus: true });
  });
  tree.addEventListener('auxclick', (e) => {
    if (e.button !== 1) return;
    const row = e.target.closest('.row');
    if (row) { const it = S.items.get(+row.dataset.id); if (it && it.kind === 'note' && !it.trashed) openNote(it.id, { preview: false, focus: false }); }
  });
  tree.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    const row = e.target.closest('.row');
    const sec = e.target.closest('.sec[data-sec="trash"]');
    if (sec) return showMenu(e.clientX, e.clientY, [{ label: 'Empty Trash…', danger: true, run: emptyTrash }]);
    if (row) { S.selected = +row.dataset.id; renderTree(); return showMenu(e.clientX, e.clientY, itemMenu(+row.dataset.id)); }
    showMenu(e.clientX, e.clientY, [
      { label: 'New note', run: () => newNote(null) }, { label: 'New folder', run: () => newFolder(null) }, '-',
      { label: 'Import files…', run: () => importFiles(null) }, { label: 'Import a folder…', run: () => importFolder(null) },
    ]);
  });

  // tabs mouse
  const tabs = $('#tabs');
  tabs.addEventListener('click', (e) => {
    const el = e.target.closest('.tab');
    if (!el) return;
    const id = +el.dataset.id;
    if (e.target.closest('.t-close')) return closeTab(id);
    activate(id);
  });
  tabs.addEventListener('dblclick', (e) => { const el = e.target.closest('.tab'); if (el) { const t = tabById(+el.dataset.id); if (t && t.preview) { t.preview = false; renderTabs(); saveSession(); } } });
  tabs.addEventListener('auxclick', (e) => { if (e.button === 1) { const el = e.target.closest('.tab'); if (el) closeTab(+el.dataset.id); } });
  tabs.addEventListener('wheel', (e) => { if (e.deltaY) { tabs.scrollLeft += e.deltaY; e.preventDefault(); } }, { passive: false });
  tabs.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    const el = e.target.closest('.tab');
    if (!el) return;
    const id = +el.dataset.id;
    showMenu(e.clientX, e.clientY, [
      { label: 'Close', key: 'Ctrl+W', run: () => closeTab(id) },
      { label: 'Close others', run: () => { for (const t of [...S.tabs]) if (t.id !== id) closeTab(t.id); activate(id); } },
      { label: 'Close all', run: () => { for (const t of [...S.tabs]) closeTab(t.id); } },
      '-',
      { label: 'Show in sidebar', run: () => revealInTree(id) },
      { label: 'Rename', run: () => startRename(id) },
    ]);
  });
  $('#topbar-spacer').addEventListener('dblclick', () => newNote());

  // sidebar resize
  const rz = $('#resizer');
  rz.addEventListener('mousedown', (e) => {
    e.preventDefault();
    document.body.classList.add('resizing');
    const move = (ev) => {
      const w = Math.max(180, Math.min(window.innerWidth - 240, ev.clientX));
      S.ui.sidebarWidth = Math.round(w);
      document.documentElement.style.setProperty('--sidebar-w', `${w}px`);
    };
    const up = () => { document.body.classList.remove('resizing'); removeEventListener('mousemove', move); removeEventListener('mouseup', up); saveUi(); };
    addEventListener('mousemove', move);
    addEventListener('mouseup', up);
  });
  rz.addEventListener('dblclick', () => setUi('sidebarWidth', 280));

  // find bar
  $('#f-find').addEventListener('input', () => runFind(false));
  $('#f-find').addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); runFind(true, e.shiftKey); } });
  $('#f-rep').addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); if (e.ctrlKey) replaceAll(); else replaceOne(); } });
  $('#f-next').onclick = () => runFind(true);
  $('#f-prev').onclick = () => runFind(true, true);
  $('#f-close').onclick = closeFind;
  $('#f-case').onclick = (e) => { S.find.cse = !S.find.cse; e.currentTarget.classList.toggle('on', S.find.cse); runFind(false); };
  $('#f-toggle-rep').onclick = () => { S.find.rep = !S.find.rep; $('#f-rep-row').hidden = !S.find.rep; $('#f-toggle-rep').innerHTML = S.find.rep ? I.down : I.chev; };
  $('#f-rep-one').onclick = replaceOne;
  $('#f-rep-all').onclick = replaceAll;

  // overlay click outside closes
  $('#overlay').addEventListener('mousedown', (e) => { if (e.target.id === 'overlay') closeModal(); });
  document.addEventListener('mousedown', (e) => { if (menuEl && !menuEl.contains(e.target)) closeMenu(); });
  window.addEventListener('blur', closeMenu);
  window.addEventListener('resize', closeMenu);
  // native menu only inside text areas / fields
  document.addEventListener('contextmenu', (e) => { if (!e.target.closest('textarea, input, .preview')) e.preventDefault(); });
  // ctrl+wheel zoom in editor
  $('#editors').addEventListener('wheel', (e) => { if (e.ctrlKey) { e.preventDefault(); zoom(e.deltaY < 0 ? 1 : -1); } }, { passive: false });

  initDnD();

  // auto-lock after inactivity (only when a password is set)
  const touch = () => { S.lastActive = Date.now(); };
  for (const ev of ['keydown', 'mousedown', 'wheel', 'touchstart']) document.addEventListener(ev, touch, true);
  let lastMove = 0;
  document.addEventListener('mousemove', () => { const n = Date.now(); if (n - lastMove > 5000) { lastMove = n; touch(); } }, true);
  setInterval(() => {
    const mins = +S.ui.autoLock || 0;
    if (!S.vault.exists || !S.vault.unlocked || !mins) return;
    if (Date.now() - S.lastActive > mins * 60000) lockNow();
  }, 20000);

  // Closing the app saves every note, then closes all tabs so the next start is clean.
  appWin.onCloseRequested(async () => {
    try {
      await saveAll();
      await invoke('set_setting', { key: 'session', value: JSON.stringify({ tabs: [], active: null, trashOpen: S.trashOpen }) });
      await invoke('set_setting', { key: 'ui', value: JSON.stringify(S.ui) });
    } catch {}
  });
  // Sync with the server (if connected).
  T.event.listen('sync-state', (e) => {
    S.srv.info = e.payload || S.srv.info;
    if (S.srv.info.state === 'signed_out') S.srv.connected = false;
    drawSyncState(); drawRequests();
  }).catch(() => {});
  T.event.listen('sync-changed', () => refreshLocal()).catch(() => {});
  $('#st-sync').addEventListener('click', () => openSettings('srv'));
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') { rawInvoke('sync_now').catch(() => {}); lockPoll(); } });
  // A .an file double-clicked while the app is already open.
  T.event.listen('an-open', () => anCheckPending()).catch(() => {});
  T.event.listen('update-status', (e) => onUpdate(e.payload)).catch(() => {});
  invoke('update_status').then(onUpdate).catch(() => {});
  window.addEventListener('beforeunload', () => { for (const t of S.tabs) if (t.dirty) saveTab(t); lockRelease(S.lk.tab); });
}

// ---------------------------------------------------------------- boot
async function boot(again = false) {
  const settings = await loadSettings();
  // 1.1: encrypted folders stay unlocked until the app closes, unless you choose otherwise.
  if (!S.ui.v11) { S.ui.autoLock = 0; S.ui.v11 = 1; saveUi(); }
  applyUi();
  S.vault = await rawInvoke('vault_status');
  S.encEnabled = S.vault.exists;
  try { S.srv = await rawInvoke('server_status'); } catch {}
  S.lastActive = Date.now();
  await loadTree();
  let session = {};
  try { session = settings.session ? JSON.parse(settings.session) : {}; } catch {}
  S.trashOpen = !!session.trashOpen;
  renderTree();
  const ids = (session.tabs || []).filter((id) => S.items.has(id) && !isHidden(id) && S.items.get(id).kind === 'note' && !S.items.get(id).locked);
  for (const id of ids) if (!tabById(id)) S.tabs.push(createTab(id, false));
  const act = ids.includes(session.active) ? session.active : ids[0];
  if (act != null) await activate(act, true);
  else {
    showEmpty();
    renderTabs();
    if (!again) {
      // first run: open the welcome note if it exists
      const w = [...S.items.values()].find((i) => i.kind === 'note' && i.title === 'Welcome' && !isHidden(i.id));
      if (w && !settings.session) await openNote(w.id);
    }
  }
  updateStatus();
  drawSyncState(); drawRequests();
  anCheckPending();
  // First start after updating from a version that encrypted everything.
  // (The unlock form then shows the recovery key, then asks which folders stay encrypted.)
  if (!again && S.vault.migratePending) setTimeout(() => ensureUnlocked(), 400);
  if (S.vault.conflict) maybeVaultConflict();
}

wire();
boot().catch((e) => { console.error(e); toast(errMsg(e)); }).finally(() => { appWin.show().catch((e) => invoke('js_log', { msg: `show failed: ${errMsg(e)}` })); appWin.setFocus().catch(() => {}); });
setTimeout(() => appWin.show().catch(() => {}), 2500);
})();
