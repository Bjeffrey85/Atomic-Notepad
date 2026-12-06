# Security

If you find a security problem in Atomic Notepad, please don't post the details in a public issue. Use GitHub's **Report a vulnerability** button on the repository's Security tab to report it privately. Please include the version, what you found, and how to reproduce it.

## How Atomic Notepad protects your notes
- **Encrypted folders** use AES-256-GCM. The key is protected by your master password through Argon2id (64 MiB of memory, 3 passes) and separately by a one-time recovery key. Wrong passwords trigger growing waits (30 seconds up to an hour).
- **Password-protected `.an` files** are encrypted the same way. Imported files are checked before anything is added.
- **Markdown preview** is cleaned with DOMPurify, and the app's content security policy blocks scripts from notes.
- **Updates** only come from `https://updates.thejeffreyfamily.com`, only for this app, only as an `AtomicNotepad-<version>-Windows.zip`, and only if the download matches the SHA-256 the server lists. Nothing downloads until you agree.
