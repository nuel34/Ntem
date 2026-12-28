# Ntem Project Memory

> Persistent handoff & context file for agents working across machines/sessions.

> Called Vela until 2026-12-28. `ntem/src/desktop.rs` (`move_from_old_name`) carries data over; keep `com.vela.launcher` there.

## Repository & Workflow Rules
- **Workspace**: Ntem (Raycast-inspired Linux launcher: `ntem` Tauri host, `ntem-core` engine, `ntem-hotkey` evdev listener, `frontend` TypeScript/React UI).
- **Git Branching Rule**: Always create a dedicated branch for every fix, feature, or change (never commit directly to `main`) so bugs can be traced and reverted cleanly. User handles pushing to `origin` (`https://github.com/nuel34/Ntem.git`).
- **Build & Test**:
  - Frontend: `cd frontend && npm ci && npm run build`
  - Rust: `cargo test` / `cargo build --release`
  - GitHub runs both for every pull request (`.github/workflows/test.yml`). Build the frontend first; the Rust build embeds `frontend/dist`.
  - Note: Linux-targeted (`evdev` `/dev/input`, WebKitGTK, X11/Wayland); Windows dev machine may not have `cargo`/`node` installed.

## Current Branch & Status
- **Branch**: `feat/snippets-and-portal-shortcuts` (created from `fix/linux-keybindings`; uncommitted working-tree changes ready to commit & push).
- **Remaining Roadmap Features** (from `README.md`):
  - [x] Extensions (`ntem-core/src/extensions.rs`, `docs/extensions.md`)
  - [x] Snippet Manager (text snippets with keyword triggers)
  - [x] Web shortcuts (`ntem-core/src/web_search.rs`)
  - [x] Frecency ranking (`ntem-core/src/usage.rs`, `rank.rs`)
  - [x] XDG portal global shortcuts (reduce `/dev/input` permission requirements)
  - [x] File search (`ntem-core/src/file_search.rs`), kept in memory and read again at most every 2 minutes
    - It has its own screen (`view` in `Launcher.tsx`); the main search never mixes files in. Names come from memory; contents are read on demand by `search_contents`, never stored, hidden folders never read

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

## Recent Changes (Uncommitted on `fix/linux-keybindings`)
1. **`ntem-hotkey/src/lib.rs` & `ntem-hotkey/src/portal.rs`**:
   - Added XDG Desktop Portal `org.freedesktop.portal.GlobalShortcuts` support via `gdbus` (`format_portal_trigger`, `CreateSession`, `BindShortcuts`, `monitor` `Activated`), with automatic fallback to `evdev`.
   - Replaced per-device `pressed_keys` with shared `Mutex<SharedKeyState>` keyed by device `PathBuf` so modifiers and keys on separate `/dev/input/event*` devices still trigger.
   - Cloned `HotkeyBinding` and dropped locks before `tx.blocking_send` to avoid deadlocks with `save_settings`.
   - Added 5-second `/dev/input` rescanning for hotplugged keyboards and cleanup on disconnect.
   - Added `HotkeyListenerStatus` (`Initializing`, `PortalActive`, `Active`, `PermissionDenied`, `NoDevices`), `spawn_listener_with_status`, and `tracing::warn!` on `PermissionDenied`.
2. **`ntem-core/src/snippets.rs` & `ntem-core/src/lib.rs`**:
   - Added `Snippet` & `SnippetStore` with atomic JSON persistence, duplicate-keyword validation, CRUD, and keyword-trigger-prioritized fuzzy search, plus `ResultKind::Snippet`.
3. **`ntem/src/main.rs` & `ntem/src/system_tray.rs`**:
   - Global hotkey now toggles hide when window is visible and focused; otherwise unminimizes, shows, focuses, and emits `ntem://focus-search` (also emitted from `system_tray::show_window`).
   - Added `parse_desktop_exec` to handle quoted `.desktop` `Exec=` arguments, strip `%f`/`%F`/`%u`/`%U`/etc. field codes, and detach stdio (`Stdio::null()`).
   - Added `get_hotkey_status`, `list_snippets`, `save_snippet`, `delete_snippet` Tauri commands; wired `snippets`/`snippet` search and keyword trigger matching into `search_results`, and clipboard copy for `ResultKind::Snippet` in `launch_result`.
4. **`frontend/src/App.tsx`, `frontend/src/Preferences.tsx`, `frontend/src/styles.css`**:
   - Added window-level `keydown` handling (`ArrowUp`, `ArrowDown`, `Enter`, `Escape`, auto-focusing search input), `ntem://focus-search` listener with async disposal guard, window `focus` listener, resize only on `isExpanded` change, and hiding launcher after launching non-calculation items.
   - Improved Linux `Super` key capture (`Super`/`OS`/`Hyper` + `getModifierState("Super")`) and stopped `Escape` propagation while recording.
   - Reworked Onboarding and Settings: fixed `760x480` clipping (`height: 100%` + scrollable `.setup-scroll` + sticky `.setup-actions` footer), added tabbed Settings (`General`, `Clipboard`, `Snippets`, `Commands`), unsaved-changes indicator, shortcut presets, live `XDG Portal active` / `/dev/input` status pill + `usermod` hint, visual theme cards (`System`, `Dark`, `Light`), segmented pill controls for clipboard retention/limit, Snippets CRUD UI, and onboarding quick tips.
