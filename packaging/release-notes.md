A keyboard launcher for Linux: apps, files, clipboard history, snippets, sums and web searches.

## New in 0.5.0

- **Pasting:** Enter puts a copied item, emoji or snippet where you were typing, on Hyprland, Sway and X11.
  `Tab` offers to only copy, and Settings can turn it off.
- **More ways to open an app:** press `Tab` on it for what it offers, such as a private window.
- Apps opened from Ntem stay open when Ntem stops or restarts.
- Closing the window on Wayland hides Ntem instead of ending it. Type `quit ntem` to end it.
- On X11, what you copy from Ntem no longer disappears without a clipboard manager.
- Some apps got a leftover code such as `%u` in their start command. They no longer do.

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
