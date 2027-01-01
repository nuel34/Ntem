A keyboard launcher for Linux: apps, files, clipboard history, snippets, sums and web searches.

## New in 0.8.0

- **Extensions from a list.** Settings → Add extensions installs Docker, GitHub, stopping a frozen program and
  more, and updates or removes them. "See code" shows what one does before you add it.
- **Script commands.** Put a small script in a folder and it shows up in the search. Its output shows in Ntem, in a
  notification, next to its name or in a terminal. They are made the same way as Raycast's, so many of those work
  too. See [Script commands](https://github.com/nuel34/Ntem/blob/main/docs/scripts.md).
- **Music.** Type `music ` to see what plays in music apps, video players and browsers, and pause or skip it.
  "Play or pause", "Next track" and "Previous track" can have a keyboard shortcut.
- **New Settings**, with a search of their own. Under Shortcuts you can give any app or command a short name to
  type, give it keys, or hide it.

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
