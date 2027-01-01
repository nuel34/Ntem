# Notes for working on Ntem

> Rules and known traps that the code does not show by itself. What changed is in the git history and the release notes; do not keep it here.

> Called Vela until 2026-12-28. `ntem/src/desktop.rs` (`move_from_old_name`) carries data over; keep `com.vela.launcher` there.

## Repository & Workflow Rules
- **Workspace**: Ntem (Raycast-inspired Linux launcher: `ntem` Tauri host, `ntem-core` engine, `ntem-hotkey` evdev listener, `frontend` TypeScript/React UI).
- **Git Branching Rule**: Always create a dedicated branch for every fix, feature, or change (never commit directly to `main`) so bugs can be traced and reverted cleanly. Changes go in through pull requests.
- **Build & Test**:
  - Frontend: `cd frontend && npm ci && npm run build`
  - Rust: `cargo test` / `cargo build --release`
  - GitHub runs both for every pull request (`.github/workflows/test.yml`). Build the frontend first; the Rust build embeds `frontend/dist`.
  - Note: Linux-targeted (`evdev` `/dev/input`, WebKitGTK, X11/Wayland); Windows dev machine may not have `cargo`/`node` installed.

## File Search Rules
- It has its own screen; the main search never mixes files in. Names come from memory, read again at most every 2 minutes. Contents are read on demand by `search_contents`, never stored, and hidden folders are never read.

## App Index Rules
- The first desktop entry with a given ID wins, user directory first, even when it only hides the app.
- `Terminal=true` apps run through `ntem-core/src/terminal.rs` (`xdg-terminal-exec` first).
- The index is refreshed in the background each time the window gains focus.
- Known problem on Hyprland (Omarchy, 2026-12-28): the portal's `BindShortcuts` fails and `/dev/input` is not readable, so the built-in global shortcut does not work. Bind `ntem --toggle` instead (`ntem/src/instance.rs`). `Super+Space` is Omarchy's own menu.
- The window is always 760x480; the slim bar leaves the rest see-through. Do not resize it: Hyprland re-centres a window that changes size, so the search box would jump, and ignores one that asks to shrink.
- In the slim bar nothing is on show, so Enter must do nothing.
- A title bar on Omarchy comes from the hyprbars plugin, not Ntem; exempt it with the `hyprbars:no_bar` window rule.

## Screens & Conversion Rules
- Files, windows and emoji each have a screen (`VIEWS` in `Launcher.tsx`); do not mix them into the main search.
- `windows.rs` must hide Ntem before switching, because a Hyprland rule keeps the keyboard on it.
- `exchange_rates.rs` asks for the whole table at most once a day; never send amounts or currencies. Its source must stay named in the result.
- The X11 window test needs two windows, "one" below "two", and a window manager, in a container.

## Clipboard & Packaging Rules
- Wi-Fi passwords go to NetworkManager over D-Bus, never as an nmcli argument, where other programs can read them. `nmcli --ask` does not send a piped password.
- Test Wi-Fi and Bluetooth changes against python-dbusmock in a container (the ignored tests in `wifi.rs` and `bluetooth.rs`), not on the connection in use.
- `clipboard_events.rs` sleeps until something is copied. Never go back to checking on a timer: that caused 27 of the 28 wake-ups a second.
- `ntem/src/secret_clipboard.rs` skips copies marked by password managers. Never test it on someone's real clipboard; the X11 test has its own server.
- Files with clipboard contents are readable by their owner only.
- `packaging/build.sh` and `check-install.sh` run in clean containers (`packages.yml`). The version is in `ntem/Cargo.toml` and `ntem/tauri.conf.json`; a `v` tag publishes a release.
- Releases are signed by `packaging/sign.sh` with the GitHub secret `NTEM_SIGNING_KEY`. The key belongs to Ntem alone and its private half must never enter a repository. A release stops if signing fails; never publish it unsigned.

## Interface Rules
- `App.tsx` picks the screen; `Launcher.tsx`, `Settings.tsx` and `controls.tsx` (shared settings rows) hold the rest. All host calls go through `api.ts`.
- Every colour is mixed from `--bg`, `--fg` and `--accent` in `styles.css`, so any desktop theme works. Do not add fixed colours.
- Settings save on change; there is no Save button. Anything that deletes, restarts or shuts down asks twice.
- Results carry the query they belong to, so a fast Enter never opens an item from an older list.
- Never suggest adding the user to the `input` group: it lets every program they run read all key presses.
