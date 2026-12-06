# Releasing a new version (maintainers)

1. Bump the version in all three places:
   - `src-tauri/tauri.conf.json` (`"version"`)
   - `src-tauri/Cargo.toml` (`version`)
   - `package.json` (`"version"`)
2. Add the changes to `CHANGELOG.md`.
3. Build: `./build-windows.sh` (from Linux) or `npx tauri build` (on Windows).
4. Zip the installer as **`AtomicNotepad-<version>-Windows.zip`**, with the `.exe` inside. The updater refuses any other name.
5. Publish it on the update server for the `atomic-notepad` app with the same version number. Copies that are running will offer it the next time they open.
6. Create a GitHub release tagged `v<version>` with the same zip and the changelog notes.
