A keyboard launcher for Linux: apps, files, clipboard history, snippets, sums and web searches.

## New in 0.7.0

- **Updates with your system.** Ntem can now be installed with `apt`, `dnf` and `pacman`, and is then updated
  along with everything else. See Install below.
- **Keyboard shortcuts for apps and commands.** Select one, press `Ctrl+K`, choose "Set a keyboard shortcut"
  and press the keys. If the app is open already, its keys switch to its window instead of opening another.
  - Works on Hyprland, Sway and X11. Elsewhere, Ntem gives you the command to enter in your desktop's settings.
- **Hyper key.** Hold Caps Lock for `Ctrl`, `Alt`, `Shift` and `Super` at once, in every program, and get a whole
  keyboard of free shortcuts. A quick tap still turns capitals on and off. Turn it on in Settings → Keys.
  Works on Hyprland, Sway and X11.
- **Everything you can do with a result, in one list.** `Ctrl+K` opens a small panel, and typing searches it.
  `Tab` still works.
- **GNOME 48 and KDE Plasma:** Ntem can now ask the desktop for its own shortcut, which never worked before.
  It is not yet tried on a real GNOME or KDE computer, so please
  [tell](https://github.com/nuel34/Ntem/issues) if it does not work for you.
- **New versions:** Ntem says when a newer version is out. It asks GitHub at most once a day, downloads nothing
  by itself, and can be turned off in Settings.

## Install

To get updates along with the rest of your system, follow
[Install in the README](https://github.com/nuel34/Ntem#install). If you installed an earlier version from a file,
do the same once; your settings stay.

Or download a single package from here:

| System | File | Install |
|---|---|---|
| Debian 13 | `…debian13_amd64.deb` | `sudo apt install ./<file>` |
| Ubuntu 26.04 | `…ubuntu26.04_amd64.deb` | `sudo apt install ./<file>` |
| Fedora 44 | `….fc44.x86_64.rpm` | `sudo dnf install ./<file>` |
| Arch | `…x86_64.pkg.tar.zst` | `sudo pacman -U <file>` |

64-bit Intel and AMD only. After installing, bind a key to `ntem --toggle` in your
desktop's keyboard settings.

## Checking a download

The packages are signed with the key in `ntem-signing-key.asc`. Its fingerprint is
`A547 B0F2 2547 5B65 F00F 7703 CDCF 5BD9 4F37 5EAB`.

- **Fedora:** `sudo rpm --import ntem-signing-key.asc`, then `rpm -K <file>`
- **Arch:** `sudo pacman-key --add ntem-signing-key.asc`, then
  `sudo pacman-key --lsign-key A547B0F225475B65F00F7703CDCF5BD94F375EAB`. Keep the `.sig` file next to
  the package, and check it with `pacman-key --verify <file>.sig`.
- **Debian, Ubuntu:** `gpg --import ntem-signing-key.asc`, then
  `gpg --verify SHA256SUMS.asc SHA256SUMS` and `sha256sum --ignore-missing -c SHA256SUMS`
