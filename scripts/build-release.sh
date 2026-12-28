#!/usr/bin/env bash
set -euo pipefail

project_root="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(grep '^version = ' "$project_root/ntem/Cargo.toml" | head -n 1 | cut -d '"' -f 2)"
arch="$(dpkg --print-architecture 2>/dev/null || uname -m)"
release_dir="$project_root/dist"
mkdir -p "$release_dir"

source "$HOME/.cargo/env" 2>/dev/null || true
(cd "$project_root/frontend" && npm ci && npm run build)
cargo build --release --manifest-path "$project_root/Cargo.toml"

portable_dir="$release_dir/ntem-${version}-linux-${arch}"
rm -rf "$portable_dir"
mkdir -p "$portable_dir/usr/bin" "$portable_dir/usr/share/applications"
install -m 755 "$project_root/target/release/ntem" "$portable_dir/usr/bin/ntem"
cat > "$portable_dir/usr/share/applications/ntem.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Ntem
Comment=Raycast-inspired application launcher for Linux
Exec=/usr/bin/ntem
Terminal=false
Categories=Utility;
StartupNotify=true
EOF

tar -C "$release_dir" -czf "$release_dir/ntem-${version}-linux-${arch}.tar.gz" "ntem-${version}-linux-${arch}"

# Debian/Ubuntu package
package_dir="$release_dir/ntem_${version}_${arch}"
rm -rf "$package_dir"
mkdir -p "$package_dir/DEBIAN" "$package_dir/usr/bin" "$package_dir/usr/share/applications"
chmod 755 "$package_dir" "$package_dir/DEBIAN" "$package_dir/usr" "$package_dir/usr/bin" "$package_dir/usr/share" "$package_dir/usr/share/applications"
install -m 755 "$project_root/target/release/ntem" "$package_dir/usr/bin/ntem"
cat > "$package_dir/usr/share/applications/ntem.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Ntem
Comment=Raycast-inspired application launcher for Linux
Exec=/usr/bin/ntem
Terminal=false
Categories=Utility;
StartupNotify=true
EOF
cat > "$package_dir/DEBIAN/control" <<EOF
Package: ntem
Version: ${version}
Section: utils
Priority: optional
Architecture: ${arch}
Maintainer: Ntem Team <team@ntem.local>
Description: Raycast-inspired application launcher for Linux.
EOF
dpkg-deb --build "$package_dir" "$release_dir/ntem_${version}_${arch}.deb"

# Arch package: pacman requires a .PKGINFO file at the archive root.
arch_arch="$(uname -m)"
if [ "$arch_arch" = "aarch64" ]; then
    arch_pkg_arch="aarch64"
else
    arch_pkg_arch="$arch_arch"
fi
arch_dir="$release_dir/ntem-${version}-${arch_pkg_arch}-arch"
rm -rf "$arch_dir"
mkdir -p "$arch_dir/usr/bin" "$arch_dir/usr/share/applications"
chmod 755 "$arch_dir" "$arch_dir/usr" "$arch_dir/usr/bin" "$arch_dir/usr/share" "$arch_dir/usr/share/applications"
install -m 755 "$project_root/target/release/ntem" "$arch_dir/usr/bin/ntem"
cp "$portable_dir/usr/share/applications/ntem.desktop" "$arch_dir/usr/share/applications/ntem.desktop"
chmod 644 "$arch_dir/usr/share/applications/ntem.desktop"
installed_size="$(du -sb "$arch_dir" | cut -f 1)"
cat > "$arch_dir/.PKGINFO" <<EOF
pkgname = ntem
pkgbase = ntem
xdata = pkgtype=pkg
pkgver = ${version}-1
pkgdesc = Raycast-inspired application launcher for Linux
url = https://github.com/nuel34/Ntem
builddate = $(date +%s)
packager = Ntem Team <team@ntem.local>
size = ${installed_size}
arch = ${arch_pkg_arch}
license = MIT
depend = glibc
EOF
tar -C "$arch_dir" --zstd -cf "$release_dir/ntem-${version}-${arch_pkg_arch}-arch.pkg.tar.zst" .PKGINFO usr

printf '%s\n' "Built portable archive: $release_dir/ntem-${version}-linux-${arch}.tar.gz"
printf '%s\n' "Built Debian package: $release_dir/ntem_${version}_${arch}.deb"
printf '%s\n' "Built Arch package: $release_dir/ntem-${version}-${arch_pkg_arch}-arch.pkg.tar.zst"
