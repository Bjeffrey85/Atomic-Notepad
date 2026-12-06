<p align="center">
  <img src="src/icon.png" width="96" height="96" alt="Atomic Notepad icon">
</p>

<h1 align="center">Atomic Notepad</h1>

<p align="center">
  Quick, light notes with a folder tree, for Windows.<br>
  Inspired by the classic <b>Atom Notes</b>, rebuilt for today.
</p>

<p align="center">
  <a href="../../releases/latest"><b>Download for Windows</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#keyboard-shortcuts">Shortcuts</a> ·
  <a href="#your-notes-and-your-privacy">Privacy</a> ·
  <a href="#building-from-source">Build it yourself</a>
</p>

<p align="center">
  <img src="docs/screenshots/main-dark.png" alt="Atomic Notepad with the Atomic Dark theme: folder tree on the left, a note on the right" width="860">
</p>

---

## What it is

Atomic Notepad is a notepad that keeps every note in one place: a folder tree on the left, the note you're writing on the right. There's no account to make, no cloud to sign into, and nothing to configure. Open it and start typing; every keystroke is saved.

It's free, open source, small (about a 3 MB installer), and keeps your notes on your own computer.

## Inspired by Atom Notes

Atomic Notepad started as a love letter to **Atom Notes**, an older Windows note program that did one thing really well: it let you file plain notes in folders and find them again, without getting in your way. Atom Notes isn't maintained anymore, so Atomic Notepad brings that same feel to a modern, supported app.

### What it keeps from the classic

- **The two-pane layout.** Folders and notes in a tree on the left, the note on the right, the way tree-style notepads have always worked.
- **Plain text first.** Notes are just text. No fonts to fight with, no formatting that breaks when you paste.
- **Everything in one local file.** All your notes live in a single database file on your PC, so backing up or moving them is one file.
- **Instant and lightweight.** It opens fast, saves as you type, and stays out of the way.
- **No account, no subscription.** Install it and it's yours.

### What's new in Atomic Notepad

- **Tabs** for keeping several notes open at once, with "reopen closed tab".
- **Markdown preview** (Ctrl+E): headings, lists, tables, links and clickable checklists, while the note itself stays plain text.
- **Encrypted folders.** Lock any folder behind a master password; everything else stays open and searchable.
- **GoBack.** Step a note, or everything, back to an earlier checkpoint, even after closing the app.
- **Automatic backups** of all your notes, with one-click restore.
- **Fast finding.** Quick open a note by name (Ctrl+P), search every note (Ctrl+Shift+F), and find and replace inside a note.
- **Color themes**, including dark modes, plus font and zoom choices.
- **`.an` files** for sharing a note or a whole folder with someone else, optionally password protected.
- **Import and export** ordinary text files and whole folders of them.
- **Updates that ask first.** When a new version comes out, it asks before downloading anything.
- **Optional sync** with your own Atomic Notes Server at home (off unless you set it up).

## Screenshots

| Writing (Atomic Light) | Markdown preview |
| --- | --- |
| <img src="docs/screenshots/main-light.png" alt="Writing a note in the Atomic Light theme" width="420"> | <img src="docs/screenshots/preview-light.png" alt="The same note shown as formatted Markdown with checklists" width="420"> |

## Features

### Writing
- Notes save automatically as you type (Ctrl+S saves right away).
- The first line of a new note becomes its name until you rename it.
- Tabs, word wrap, monospace / sans / serif fonts, and zoom.
- Find and replace (Ctrl+F / Ctrl+H), next and previous match (F3 / Shift+F3), and go to line (Ctrl+G).
- Markdown preview with clickable checklists. The preview is cleaned before it's shown, so pasted HTML can't run anything.
- Line, column, word and character counts in the status bar.
- Print a note (Ctrl+Shift+P).

### Organizing
- A folder tree with as many levels as you like. Drag notes and folders to rearrange them.
- Pin important notes, and sort by hand, A–Z, or last edited.
- Duplicate, rename (F2) and move with the keyboard or mouse.
- **Trash**: deleted items wait in the Trash until you empty it, and can be restored.

### Finding
- **Quick open** (Ctrl+P): jump to any note by typing part of its name.
- **Search all notes** (Ctrl+Shift+F): searches the text of every unlocked note.

### Keeping notes safe
- **Automatic backups** of the whole notes file: when you open the app (if the last one is more than 10 minutes old) and every hour while you work. The last 10 are kept, and any of them can be restored from Settings.
- **GoBack** checkpoints: one after about every 500 words you change, plus a safety checkpoint right before a big deletion. The last 5 are kept. Restore a single note or everything.
- Move the notes file anywhere you like, such as a synced folder or a USB drive, from Settings.

### Encrypted folders
- Pick any folder and choose **Encrypt…** to lock it with your master password. New folders are unencrypted unless you tick "Encrypt this folder".
- Notes in encrypted folders are protected with **AES-256-GCM**. Your password is turned into a key with **Argon2id** (64 MiB memory, 3 passes), so guessing it is slow and expensive.
- You only type the password when you open something encrypted, and it stays unlocked until you close the app or lock it again.
- A one-time **recovery key** lets you get back in if you forget the password.
- Wrong passwords trigger growing waits (30 seconds up to an hour) to stop guessing.

### Sharing and moving notes
- **`.an` files**: export a note, a folder, or everything as one file, optionally password protected, and import it on another PC. Double-click a `.an` file to open it in Atomic Notepad.
- Export notes as ordinary text files (one per note, keeping the folder structure), and import text files or whole folders. Over 30 kinds of text files are understood, from `.txt` and `.md` to `.json`, `.csv`, `.py` and `.ps1`.
- Open any text file as a new note (Ctrl+O), or save a note out as a file (Ctrl+Shift+S).

### Looks
- Five color themes: **Atomic Light**, **Atomic Dark**, **Midnight**, **Ember** and **Paper** (Ctrl+Shift+L cycles through them).

### Optional: your own Atomic Notes Server
If you run an **Atomic Notes Server** at home, Atomic Notepad can sync with it (Settings › Server). It's completely optional and off by default. When it's connected you also get:
- Your notes on every PC, and in a browser, with offline editing that catches up later (conflicts become a "(conflict copy)", nothing is lost).
- Sharing a note or folder with other people on the server (Can edit / View only).
- A read-only lock with **Take over** when someone else is already editing a shared note.
- Printing through a printer connected to the server.

Encrypted folders stay encrypted on the server; it only ever stores them locked.

## Keyboard shortcuts

| Keys | What it does |
| --- | --- |
| Ctrl+N / Ctrl+Shift+N | New note / new folder |
| Ctrl+O | Open a text file as a new note |
| Ctrl+S | Save now (notes also save automatically) |
| Ctrl+Shift+S | Save note as a file |
| Ctrl+Shift+P | Print this note |
| Ctrl+P | Quick open a note by name |
| Ctrl+Shift+F | Search all notes |
| Ctrl+F / Ctrl+H | Find / replace in this note |
| F3 / Shift+F3 | Next / previous match |
| Ctrl+G | Go to line |
| Ctrl+E | Toggle Markdown preview |
| Ctrl+B | Show or hide the sidebar |
| Ctrl+W / Ctrl+Shift+T | Close tab / reopen closed tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+1 … Ctrl+9 | Go to tab |
| Ctrl+= / Ctrl+- / Ctrl+0 | Zoom in / out / reset |
| Ctrl+Shift+L | Next color theme |
| Ctrl+, | Settings |
| F2 | Rename the selected item |
| Delete | Move the selected item to the Trash (in the sidebar) |
| Arrow keys | Move around the sidebar tree |

## Your notes and your privacy

- Your notes stay on your computer, in `%APPDATA%\AtomicNotepad\atomic-notes.db` unless you move it. Backups go in a `backups` folder next to it.
- Atomic Notepad has **no ads, no tracking and no analytics**.
- The only thing it sends over the internet on its own is the **update check**: when it opens (and every few hours while it's open) it asks `https://updates.thejeffreyfamily.com/check/atomic-notepad?v=<your version>` whether there's a newer version. Nothing about you or your notes is included. The update server keeps an anonymous monthly count by country and state, never IP addresses. You can turn the check off in **Settings › About**.
- If you connect your own Atomic Notes Server, notes sync only with that server.

More detail is in [PRIVACY.md](PRIVACY.md).

## Updates

When a new version is out, Atomic Notepad shows an **Update available** window with what's new. Nothing downloads unless you click **Install update**. Then it:

1. saves your open notes and makes a fresh backup of all of them,
2. downloads the update and checks it against the SHA-256 checksum the update server lists,
3. installs it quietly, and opens Atomic Notepad again.

Your notes aren't touched by updates; they live in your user folder, not in the program folder. **Settings › About** has **Check now** and the option to turn automatic checks off.

## Installing

1. Download **AtomicNotepad-&lt;version&gt;-Windows.zip** from [Releases](../../releases/latest) and unzip it.
2. Run **Atomic Notepad_&lt;version&gt;_x64-setup.exe**. It installs just for your Windows account, so no administrator prompt.
3. Windows may show "Windows protected your PC" because the installer isn't code-signed. Click **More info**, then **Run anyway**.

Requires Windows 10 or 11 (64-bit). Uninstall from Windows Settings › Apps. Your notes are kept unless you tick the uninstaller's option to delete app data.

## Building from source

Atomic Notepad is a [Tauri 2](https://tauri.app) app: a Rust back end with a plain HTML/CSS/JavaScript front end (no framework, no bundler).

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 18 or newer, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```bash
npm install
npx tauri dev      # run it with live reload
npx tauri build    # build an installer for the system you're on
```

To cross-compile the Windows installer from Linux (MinGW and NSIS required):

```bash
./build-windows.sh
```

### Project layout

```
src/               the app's screens (index.html, app.js, style.css) and vendored libraries
src-tauri/src/     Rust: notes database, encryption, backups, GoBack, .an files (lib.rs),
                   server sync (sync.rs), updates (updater.rs)
src-tauri/         Tauri config, icons, Cargo.toml
docs/              screenshots and release notes for maintainers
```

Run the Rust tests with `cargo test` inside `src-tauri`.

## Contributing

Bug reports and ideas are welcome. Please open an [issue](../../issues) first; see [CONTRIBUTING.md](CONTRIBUTING.md). For security problems, see [SECURITY.md](SECURITY.md).

## Credits

- Inspired by **Atom Notes**.
- Markdown by [marked](https://github.com/markedjs/marked) (MIT) and cleaned by [DOMPurify](https://github.com/cure53/DOMPurify) (Apache-2.0 / MPL-2.0).
- Built with [Tauri](https://tauri.app), [SQLite](https://sqlite.org) via rusqlite, and the RustCrypto `aes-gcm` and `argon2` crates.

## License

[MIT](LICENSE) © 2026 Bryan Jeffrey
