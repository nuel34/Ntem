# Ntem

> A Raycast-inspired application launcher for Linux with a TypeScript/React interface and a Rust system-integration host.

![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)

---

Ntem was called Vela until December 2026. It moves your old settings and history over the first time it starts.

![Ntem finding apps and what to do with them, converting money, and finding emoji and software](docs/pictures/demo.webp)

![Ntem with pinned apps and its own commands](docs/pictures/home.png)

| Find files by name or by what is inside | Convert money and units | Get back what you copied |
|---|---|---|
| ![Files found for “garden”](docs/pictures/files.png) | ![20 US dollars in euros](docs/pictures/convert.png) | ![A list of copied texts](docs/pictures/clipboard.png) |

| Run your own scripts | See and control what plays | Give anything a short name or keys |
|---|---|---|
| ![What a script printed](docs/pictures/script.png) | ![A song that is playing](docs/pictures/music.png) | ![The list of shortcuts in Settings](docs/pictures/shortcuts.png) |

## Features

- **App Launcher** — finds installed applications by name, description or keyword (`browser` finds Chrome), with their icons. What you open often moves up the list; this is remembered on your computer only.
- **Window switching** — pick “Switch windows” or type `window ` to go to an open window. Works on Hyprland, Sway, KDE Plasma 6 and X11; other Wayland desktops, such as GNOME, do not let apps do this.
- **Installing, uninstalling and updating software** — uses your system's own package manager.
  - **Install packages**, or `install firefox`, searches your system's package lists and marks what you already have.
  - **Uninstall packages**, or `uninstall firefox`, lists what you have. `Ctrl+K` on any app offers “Uninstall” as well.
  - **Update packages**, or `update` and a space, lists what has a newer version. Press Enter to update everything, or tick packages with `Space` and update only those. On Arch and openSUSE Tumbleweed the packages of the system belong together, so ticking “System” for all of them is best; Ntem warns you when you take only some.
  - Ntem first shows how much it downloads or what else would be removed. Then **your system asks for your password in its own window, as it does for other programs; Ntem never sees it**. The rest happens in the background, and a notification tells you when it is done; you can close Ntem meanwhile.
  - That one password is all you are asked, also for the AUR and Omarchy's updates. What Ntem starts can then change the system until it is done: with the AUR that is `pacman` only, and with Omarchy's installers and updates anything they ask for. Only a few of Omarchy's installers ask questions of their own, so those open in a terminal. So does everything on desktops without a password window (a polkit agent).
  - **Arch and systems made from it**: `pacman`. With `yay` or `paru` installed, you can also search the AUR; this sends what you typed to its website, and only when you ask for it. Anyone can add packages there, so Ntem shows the scripts that build and install one before you say yes. It does not show them for updates.
  - **Omarchy**: its own installers too, such as Steam or Signal, which also set the app up.
  - **Debian, Ubuntu and systems made from them**: `apt`.
  - **Fedora, RHEL and similar**: `dnf`. Systems that cannot be changed while running, such as Silverblue, are left out.
  - **openSUSE**: `zypper`. Those that cannot be changed while running, such as MicroOS, are left out.
  - **Alpine and systems made from it**: `apk`. **Void**: `xbps`. Both need `polkit` or `sudo` installed.
  - On other systems, such as Gentoo or NixOS, these entries do not show.
- **Wi-Fi** — pick “Wi-Fi” or type `wifi ` to see the networks in reach, join or leave one, forget a saved one (`Ctrl+K`), or turn Wi-Fi off and on. Needs NetworkManager. Networks that ask for an account, such as at a university, have to be set up in the system settings once.
- **Bluetooth** — pick “Bluetooth” or type `bt ` to connect or disconnect a paired device, see its battery, or turn Bluetooth off and on. New devices are paired in the system settings.
- **About this system** — type `about` to see the computer, processor, graphics, memory, storage, system version and how long it has been on. Enter copies a line, and “Copy everything” all of it, for example to ask for help. Nothing is sent anywhere.
- **Emoji** — pick “Emoji” or type `emoji fire`, and press Enter. The ones you use come first.
- **Conversion** — answers show on a large card, as sums do. Type `10 km to miles`, `72 f in c` or `$20 to ghana cedis`. All 166 currencies work by code, symbol, name or country. Money uses [rates by Exchange Rate API](https://www.exchangerate-api.com), downloaded at most once a day and only when you convert money. The amount and currencies are not sent.
- **File search** — on a screen of its own: pick “Find files”, type `file report`, or choose “Search files for …” under any search. It looks at names first and then inside text files up to 2 MB, in your home folder. Hidden and generated folders are left out, and PDF and office documents are found by name only. Nothing that is read is stored. It can be turned off in Settings.
- **Brightness and volume controls** — enter `brightness 50%` or `volume 50%` in the launcher and press Enter to apply. Brightness uses `brightnessctl` or `light`; volume uses `wpctl`, `pactl`, or `amixer`.
- **Built-in Command Palette** — quick access to system commands:
  - 💤 Sleep (suspend)
  - 🔁 Reboot
  - ⏻ Shutdown
  - 🔒 Lock Screen
- **Hotkey Trigger** — open Ntem from anywhere with a configurable shortcut (default **Super+Space**) through your desktop (GNOME 48, KDE Plasma), or by reading the keyboard where the system allows it. Elsewhere, [bind a key yourself](#desktop-shortcut).
- **System Tray** — show Ntem, open its settings or quit from a desktop StatusNotifier/AppIndicator tray menu; closing the window only hides it, so clipboard history and the shortcut go on. To end Ntem, choose Quit in the tray menu or type `quit ntem`.
- **Two layouts** — *Compact* is a slim bar that grows as you type (press `↓` to see recent apps); *Normal* always shows the full window. Everything is reachable from the keyboard. Restarting and shutting down ask for a second Enter.
- **Web shortcuts** — `g cats` searches Google, `yt lofi` YouTube, and so on. Add your own in Settings.
- **Extensions** — install more from a list in Settings, such as Docker, GitHub and stopping a frozen program, or write your own in any language. See [Writing a Ntem extension](docs/extensions.md).
- **Script commands** — put a small script of your own in a folder and it shows up in the search, with its output in Ntem, in a notification or in a terminal. Made the same way as Raycast's, so many of those work too. See [Script commands](docs/scripts.md).
- **Music** — pick “Music” or type `music ` to see what plays in music apps, video players and browsers, and pause or skip it. “Play or pause”, “Next track” and “Previous track” work from the main search, and can have a keyboard shortcut. Works with everything that supports MPRIS, as most players do.
- **Themes** — light, dark, or matching the desktop. On Omarchy, Ntem takes on the colours of the current theme.
- **First-run welcome** — covers the shortcut, starting at login, clipboard history and theme; all can be changed later.
- **New versions** — Ntem asks GitHub at most once a day whether a newer version is out, and says so at the bottom of its window and in Settings. It only links to the download page; nothing is downloaded or installed. You can turn this off on the welcome screen or in Settings.
- **Settings** — changes are saved as you make them, in the user's application config directory. Open them with `Ctrl+,`.
- **Clipboard History** — keeps copied text, rich text, images, and file references locally; search by typing `clipboard`, and press Enter on the one you want. Pause capture, choose retention (1, 7, or 30 days, or forever) and history limits, or clear saved entries in Settings. Copies that a password manager marks as secret are never saved.
- **Pasting** — on Hyprland, Sway, KDE Plasma 6 and X11, pressing Enter on a copied item, an emoji or a snippet puts it where you were typing, in terminals too. Elsewhere, such as on GNOME, it is copied for you to paste. To only copy, press `Ctrl+K`, or turn off “Paste right away” in Settings.
- **Actions** — press `Ctrl+K` (or `Tab`) on a result for a small panel with everything you can do with it, and type to search it: open an app another way (such as Chrome’s “New Incognito Window”), pin it, give it a keyboard shortcut, show a file in its folder, copy its path, or delete a copied item.
- **Keyboard shortcuts** — open any app or command from anywhere with keys of your own. Select it, press `Ctrl+K`, choose “Set a keyboard shortcut” and press the keys. They show next to the result, and Settings → Shortcuts lists them all. There you can also give any command a short alias to type, or hide commands you never use.
  - Works on Hyprland, Sway, KDE Plasma 6 and X11, without changing your desktop's configuration files. Ntem has to be running, so turn on starting at login.
  - If the app is open already, its keys switch to the window you used last instead of opening another. Apps that run in a terminal, and those whose desktop file does not say what their windows are called, may open again.
  - Ntem tells you when the keys are taken already. Sway does not let apps see that.
  - On KDE Plasma, they show among the shortcuts in System Settings too, under Ntem. Change them in Ntem, which sets them again when it starts.
  - Other desktops, such as GNOME, set shortcuts in their own settings. There, “Copy command for a shortcut” gives you the command to enter, such as `ntem --open ntem.files`.

---

## Install

For 64-bit Intel and AMD computers. Installed this way, Ntem is updated along with the rest of your system.

**Debian 13**

```bash
sudo wget -O /etc/apt/sources.list.d/ntem.sources https://nuel34.github.io/Ntem/trixie.sources
sudo apt update && sudo apt install ntem
```

**Ubuntu 26.04**

```bash
sudo wget -O /etc/apt/sources.list.d/ntem.sources https://nuel34.github.io/Ntem/resolute.sources
sudo apt update && sudo apt install ntem
```

**Fedora 44**

```bash
sudo curl -fLo /etc/yum.repos.d/ntem.repo https://nuel34.github.io/Ntem/ntem.repo
sudo dnf install ntem
```

**Arch** and systems based on it. The first two commands make `pacman` trust Ntem's key:

```bash
curl -fsSL https://nuel34.github.io/Ntem/ntem-signing-key.asc | sudo pacman-key --add -
sudo pacman-key --lsign-key A547B0F225475B65F00F7703CDCF5BD94F375EAB
printf '\n[ntem]\nServer = https://nuel34.github.io/Ntem/arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu ntem
```

The packages and the lists are signed. dnf shows the key the first time: its fingerprint is `A547 B0F2 2547 5B65 F00F 7703 CDCF 5BD9 4F37 5EAB`. You can also download a package from the [releases](https://github.com/nuel34/Ntem/releases), without automatic updates. On other systems, [build it](#build).

Then start Ntem and choose a shortcut. If your desktop does not let Ntem set one, [bind a key yourself](#desktop-shortcut).

---

## Requirements to build it

- Linux (X11 or Wayland)
- Rust 1.90+ (`rustup` recommended)
- Node.js and npm
- WebKitGTK 4.1 and GTK 3 development libraries for the Tauri Linux webview
- X11 clipboard support or a Wayland compositor with the data-control clipboard protocol for text, rich text, image, and file clipboard history
- A D-Bus session and a StatusNotifier/AppIndicator-capable desktop tray for the tray indicator
- Permission to read Linux `/dev/input` devices for global shortcuts; the required access varies by system

---

## Build

Build the TypeScript frontend first:

```bash
cd frontend
npm ci
npm run build
cd ..
```

Then build the Rust host:

```bash
cargo build --release
```

The compiled binary will be at `target/release/ntem`.

## Packages

Packages are made for Debian 13, Ubuntu 26.04, Fedora 44 and Arch, each in a clean container of that system. To make one, with Podman or Docker:

```bash
mkdir -p dist
podman run --rm -v "$PWD:/src:ro" -v "$PWD/dist:/out" debian:13 /src/packaging/build.sh
podman run --rm -v "$PWD:/src:ro" -v "$PWD/dist:/out:ro" debian:13 /src/packaging/check-install.sh
```

A tag such as `v0.2.0` makes all four on GitHub, signs them and publishes them as a release. The release notes tell how to check the signature.

The release then starts `repository.yml`, which makes the site that apt, dnf and pacman install from (`packaging/repository.sh`) and publishes it with GitHub Pages. `packaging/aur` is ready for the AUR, where Ntem is not yet: `update.sh <version>`, run on Arch, points it at a release.

---

## Run

After building the frontend as described above, launch the desktop app with:

```bash
cargo run -p ntem
```

For live frontend development, install dependencies and run the Tauri CLI from the Rust app directory:

```bash
cd frontend
npm ci
cd ../ntem
../frontend/node_modules/.bin/tauri dev
```

Set `RUST_LOG=info` for log output:

```bash
RUST_LOG=info cargo run -p ntem
```

### Desktop shortcut

If the global shortcut does not work on your desktop, bind a key to `ntem --toggle`
in the desktop's own settings. It shows or hides the launcher, starts Ntem if needed,
and needs no access to `/dev/input`. `ntem --background` starts Ntem without showing it.

On Hyprland (Lua configuration):

```lua
hl.bind("SUPER + ALT + V", hl.dsp.exec_cmd("ntem --toggle"))
-- Keeps the keyboard on Ntem when the mouse passes over another window.
hl.window_rule({ match = { class = "^ntem$" }, stay_focused = true })
-- Ntem draws its own edge, and is see-through below the compact bar.
hl.window_rule({ match = { class = "^ntem$" }, border_size = 0, no_shadow = true, no_blur = true })
```

---

## Crate Layout

```
Ntem/
├── Cargo.toml          # Workspace manifest
├── frontend/           # TypeScript + React UI
│   ├── src/App.tsx
│   └── src/styles.css
├── ntem/               # Binary crate — entry point
│   ├── src/main.rs      # Tauri host and UI commands
│   ├── src/kde.rs       # Windows and shortcuts on KDE Plasma
│   ├── src/launch.rs    # Starts apps apart from Ntem, so they outlive it
│   ├── src/media.rs     # Music and video players, over D-Bus
│   ├── src/script_runs.rs # Runs script commands
│   ├── src/paste.rs     # Presses the keys that paste
│   ├── src/instance.rs  # Single running copy and `ntem --toggle`
│   └── tauri.conf.json
├── ntem-core/          # Rust library — launcher engine, search, commands
│   └── src/
│       ├── lib.rs
│       ├── app_index.rs        # XDG .desktop file indexer
│       ├── calculator.rs      # Inline arithmetic evaluation
│       ├── desktop_exec.rs     # Reads the start command of an app
│       ├── command_palette.rs  # Built-in system commands
│       ├── scripts.rs          # Reads script commands
│       ├── updates.rs          # Lists software with a newer version
│       ├── packages.rs         # Finds, installs and removes software
│       ├── file_search.rs      # In-memory file name search
│       └── system_control.rs  # Brightness and volume controls
├── ntem-hotkey/        # Library — global keyboard hotkey listener
│   └── src/lib.rs
└── packaging/          # Packages for each distribution
```

| Crate | Role |
|---|---|
| `ntem` | Rust/Tauri host — system integration, tray, settings persistence, and commands exposed to the UI |
| `ntem-core` | Launcher engine: app indexing, calculator, file search, command palette, system controls |
| `ntem-hotkey` | Global keyboard hotkey listener (Super+Space) |
| `frontend` | TypeScript/React UI rendered in the Tauri webview |

---

## Keyboard Shortcuts

| Key | Action |
|---|---|
| Type anything | Filter results |
| `↑` / `↓` | Navigate results |
| `Enter` | Launch selected result |
| `Ctrl+K` or `Tab` | Actions for the selected result |
| `Escape` | Close launcher |
| **Super+Space** | Default launcher shortcut; configurable in Settings |
| **clipboard** | Search saved clipboard items; add a query after it to filter entries |

---

## Roadmap

- [x] **evdev hotkey wiring** — Super+Space detection via `/dev/input` events on Linux
- [x] **Extensions** — a list to install from, and your own programs ([guide](docs/extensions.md))
- [x] **Clipboard History** — searchable text, rich text, image, and file-reference history, persisted across sessions with configurable retention and size limits
- [x] **Snippet Manager** — text snippets with keyword triggers
- [x] **Calculator** — inline arithmetic evaluation in the search results
- [x] **Web shortcuts** — `g <query>` opens Google, `yt <query>` opens YouTube, etc.
- [x] **Frecency ranking** — weight results by frequency + recency of launches
- [x] **System tray integration** — tray menu to show Ntem, open its settings or quit; closing the window only hides it
- [x] **Brightness and volume controls** — set display brightness and audio volume from launcher search
- [x] **XDG portal global shortcuts** — integrate with desktop shortcut portals where supported, reducing direct `/dev/input` access requirements

---

## Contributing

Contributions are welcome! Please open an issue before submitting a large PR so we can align on direction.

---

## License

MIT
