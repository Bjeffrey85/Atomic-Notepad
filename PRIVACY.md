# Privacy

Atomic Notepad is built to keep your notes yours.

**Your notes stay on your PC.** They're stored in `%APPDATA%\AtomicNotepad\atomic-notes.db` (or wherever you moved it in Settings), with backups in a `backups` folder beside it. Nothing is uploaded anywhere unless you connect your own Atomic Notes Server.

**No ads, no tracking, no analytics.** The app doesn't collect usage data.

**The update check.** When Atomic Notepad opens, and every few hours while it's open, it sends one request:

```
https://updates.thejeffreyfamily.com/check/atomic-notepad?v=<your version>
```

That request contains only the version number. Like any web request, it reaches the server from your internet address. The update server doesn't store IP addresses: it keeps an anonymous monthly count of users (using a code that changes every month and can't be turned back into an address), the country and US state the request came from, and which versions are in use. Nothing about you, your PC or your notes is sent.

Turn the check off any time in **Settings › About** by unticking "Check for updates automatically". You can still check by hand with **Check now**.

**Downloads only happen when you say so.** If an update is available, nothing is downloaded until you click **Install update**.

**Optional server sync.** If you connect an Atomic Notes Server (Settings › Server), your notes sync with that server only. Encrypted folders are only ever sent to it encrypted.
