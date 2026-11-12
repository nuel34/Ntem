# Vela

> A Raycast-inspired application launcher for Linux, written in Rust with the [iced](https://github.com/iced-rs/iced) GUI framework.

![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)

---

## Implemented Features

- **App launcher** — indexes installed applications from XDG `.desktop` files and lets you launch them with fuzzy search.
- **Built-in commands** — quick access to system commands:
  - 💤 Sleep (suspend)
  - 🔁 Reboot
  - ⏻ Shutdown
  - 🔒 Lock Screen
- **Inline calculator** — evaluates arithmetic expressions directly in search results.
- **Brightness and volume controls** — enter `brightness 50%` or `volume 50%` and press Enter. Brightness uses `brightnessctl` or `light`; volume uses `wpctl`, `pactl`, or `amixer`.
- **System tray** — show or quit Vela from a StatusNotifier/AppIndicator menu. On X11, closing hides Vela to the tray when available; on Wayland, closing exits because the window backend cannot reliably hide and restore windows.
- **Dark UI** — a minimal launcher window with a dark indigo accent palette.
- **Release packaging** — `scripts/build-release.sh` creates a portable archive, Debian package, and Arch package.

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
│       ├── calculator.rs      # Inline arithmetic evaluation
│       ├── command_palette.rs  # Built-in system commands
│       ├── file_search.rs      # Fuzzy file search engine
│       └── system_control.rs  # Brightness and volume controls
├── vela-hotkey/        # Library — global keyboard hotkey listener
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
| `vela-core` | Launcher engine: app indexing, calculator, file search, commands, system controls |
| `vela-hotkey` | Global keyboard hotkey detection; launcher integration is planned |
| `vela-ui` | iced UI: launcher window, theme |

---

## Keyboard Shortcuts

| Key | Action |
|---|---|
| Type an app or command name | Filter results |
| `brightness 50%` | Set display brightness to 50% |
| `volume 50%` | Set audio volume to 50% |
| `↑` / `↓` | Navigate results |
| `Enter` | Launch selected result |
| `Escape` | Close launcher |

---

## Roadmap

- [x] **Application launcher** — XDG application indexing and fuzzy search
- [x] **Built-in commands** — sleep, reboot, shutdown, and lock screen
- [x] **evdev hotkey detection** — detects Super+Space from Linux input events
- [ ] **Global hotkey integration** — connect Super+Space events to showing or focusing the launcher
- [ ] **File search integration** — expose the existing fuzzy file-search engine in launcher results
- [ ] **Customizable hotkeys** — allow users to configure the global shortcut
- [ ] **libinput touchpad gestures** — three-finger tap support via libinput (no X11/Wayland dependency)
- [ ] **Extensions API** — plugin system for custom result providers (similar to Raycast extensions)
- [ ] **Clipboard History** — searchable clipboard ring, persisted across sessions
- [ ] **Snippet Manager** — text snippets with keyword triggers
- [x] **Calculator** — inline arithmetic evaluation in the search results
- [ ] **Web shortcuts** — `g <query>` opens Google, `yt <query>` opens YouTube, etc.
- [ ] **Frecency ranking** — weight results by frequency + recency of launches
- [x] **System tray integration** — tray menu to show Vela or quit; on X11, window close hides to tray when available
- [x] **Brightness and volume controls** — set display brightness and audio volume from launcher search
- [x] **Release packaging formats** — portable archive, Debian package, and Arch package

---

## Contributing

Contributions are welcome! Please open an issue before submitting a large PR so we can align on direction.

---

## License

MIT
