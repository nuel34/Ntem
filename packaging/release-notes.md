A keyboard launcher for Linux: apps, files, clipboard history, snippets, sums and web searches.

## New in 0.6.1

Security fixes, so updating is recommended:

- An outside library Ntem is built with, `cookie`, had a known weakness and is updated.
- Ntem's window can now only load its own code and pictures, as a second line of defence.

## New in 0.6.0

- **Install, uninstall and update software** with your system's own package manager. Each has a list of
  its own: type `install firefox`, `uninstall firefox` or `update` and a space.
  - Works with `pacman`, `apt`, `dnf`, `zypper`, `apk` and `xbps`. On Arch it can also search the AUR if
    `yay` or `paru` is installed, and on Omarchy it lists Omarchy's own installers.
  - Update everything, or tick the packages you want with `Space`.
  - Ntem shows what else would be removed, and how much it downloads where the system tells. Your
    system's own password window asks once, and Ntem never sees the password. The rest happens in the
    background, and Ntem tells you when it is done. Needs `polkit`, which most desktops already have.
- **About this system:** type `about` to see the computer, processor, graphics, memory, storage and
  versions, and copy any of it.
- **Tray menu:** it now opens the settings too.

## Install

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
