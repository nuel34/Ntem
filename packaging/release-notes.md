A keyboard launcher for Linux: apps, files, clipboard history, snippets, sums and web searches.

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
