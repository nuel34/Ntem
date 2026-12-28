A keyboard launcher for Linux: apps, files, clipboard history, snippets, sums and web searches.

| System | File | Install |
|---|---|---|
| Debian 13 | `…debian13_amd64.deb` | `sudo apt install ./<file>` |
| Ubuntu 26.04 | `…ubuntu26.04_amd64.deb` | `sudo apt install ./<file>` |
| Fedora 44 | `….fc44.x86_64.rpm` | `sudo dnf install ./<file>` |
| Arch | `…x86_64.pkg.tar.zst` | `sudo pacman -U <file>` |

64-bit Intel and AMD only. After installing, bind a key to `ntem --toggle` in your
desktop's keyboard settings.

The packages are not signed. To check a download:
`sha256sum --ignore-missing -c SHA256SUMS`
