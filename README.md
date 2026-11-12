# Vela

> A Raycast-inspired application launcher for Linux, written in Rust with the [iced](https://github.com/iced-rs/iced) GUI framework.

![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)

---

## Features

- **App Launcher** — indexes all installed applications from XDG data directories (`.desktop` files), letting you launch any app instantly with fuzzy search.
- **Fuzzy File Search** — recursively searches your filesystem with skim-style fuzzy matching, surfacing files by name.
- **Built-in Command Palette** — quick access to system commands:
  - 💤 Sleep (suspend)
  - 🔁 Reboot
  - ⏻ Shutdown
  - 🔒 Lock Screen
- **Configurable Hotkey Trigger** — choose a global keyboard shortcut in Settings; three-finger touchpad taps are an optional, disabled-by-default trigger.
- **System Tray** — access Vela from a desktop StatusNotifier/AppIndicator tray menu; on X11, closing the launcher hides it to the tray when available. On Wayland, closing exits Vela because the window backend cannot reliably hide and restore windows.
- **Raycast-inspired dark UI** — clean, minimal launcher window with rounded corners and a dark indigo accent palette.

---

## Requirements

- Linux (X11 or Wayland)
- Rust 1.80+ (`rustup` recommended)
- System libraries for iced rendering (typically `libvulkan` or `libgl`, `libxkbcommon`, `libwayland`/`libx11`)
- A D-Bus session and a StatusNotifier/AppIndicator-capable desktop tray for the tray indicator

---

## Build

```bash
cargo build --release
```

The compiled binary will be at `target/release/vela`.

## Release Packaging

The project is designed to run on Ubuntu, Debian, Arch, and other Linux distributions by producing a portable release archive plus distro-native package artifacts from the same build.

```bash
./scripts/build-release.sh
```

This creates:

- `dist/vela-<version>-linux-<arch>.tar.gz` — portable Linux build
- `dist/vela_<version>_<arch>.deb` — Debian/Ubuntu package
- `dist/vela-<version>-<arch>-arch.pkg.tar.zst` — Arch package

---

## Run

```bash
cargo run -p vela
```

Or after building:

```bash
./target/release/vela
```

Set `RUST_LOG=info` for log output:

```bash
RUST_LOG=info cargo run -p vela
```

---

## Crate Layout

```
Vela/
├── Cargo.toml          # Workspace manifest
├── vela/               # Binary crate — entry point
│   ├── src/main.rs
│   └── src/system_tray.rs
├── vela-core/          # Library — launcher engine, search, commands
│   └── src/
│       ├── lib.rs
│       ├── app_index.rs        # XDG .desktop file indexer
│       ├── file_search.rs      # Fuzzy file search
│       └── command_palette.rs  # Built-in system commands
├── vela-hotkey/        # Library — configurable global shortcut & optional touchpad listener
│   └── src/lib.rs
└── vela-ui/            # Library — iced UI components
    └── src/
        ├── lib.rs
        ├── launcher_window.rs  # Main app window & search logic
        └── theme.rs            # Colour palette constants
```

| Crate | Role |
|---|---|
| `vela` | Binary — wires everything together, starts logging and system tray |
| `vela-core` | Launcher engine: app indexing, file search, command palette |
| `vela-hotkey` | Configurable global shortcut and optional touchpad gesture listener |
| `vela-ui` | iced UI: launcher window, theme |

---

## Keyboard Shortcuts

| Key | Action |
|---|---|
| Type anything | Filter results |
| `↑` / `↓` | Navigate results |
| `Enter` | Launch selected result |
| `Escape` | Close launcher |
| **Super+Space** | Default global shortcut (customizable in Settings) |

Open **Settings** in Vela to change the global shortcut. Shortcuts use a modifier and a key, such as `Ctrl+Alt+K`; supported modifiers are Ctrl, Alt, Shift, and Super. Three-finger touchpad tap detection can be enabled or disabled there and is off by default. Settings are saved in `$XDG_CONFIG_HOME/vela/settings.json` (normally `~/.config/vela/settings.json`).

Global input monitoring reads Linux evdev devices under `/dev/input`; users may need to be granted access to those devices by their distribution's input-device permissions.

---

## Roadmap

- [x] **Configurable hotkeys** — select a modifier shortcut in Settings
- [x] **Optional touchpad gesture** — three-finger tap detection, disabled by default
- [ ] **Extensions API** — plugin system for custom result providers (similar to Raycast extensions)
- [ ] **Clipboard History** — searchable clipboard ring, persisted across sessions
- [ ] **Snippet Manager** — text snippets with keyword triggers
- [ ] **Calculator** — inline expression evaluation in the search bar
- [ ] **Web shortcuts** — `g <query>` opens Google, `yt <query>` opens YouTube, etc.
- [ ] **Frecency ranking** — weight results by frequency + recency of launches
- [x] **System tray integration** — tray menu to show Vela or quit; on X11, window close hides to tray when available

---

## Contributing

Contributions are welcome! Please open an issue before submitting a large PR so we can align on direction.

---

## License

MIT
