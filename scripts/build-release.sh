#!/usr/bin/env bash
set -euo pipefail

project_root="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(grep '^version = ' "$project_root/cast/Cargo.toml" | head -n 1 | cut -d '"' -f 2)"
arch="$(dpkg --print-architecture 2>/dev/null || uname -m)"
release_dir="$project_root/dist"
mkdir -p "$release_dir"

source "$HOME/.cargo/env" 2>/dev/null || true
cargo build --release --manifest-path "$project_root/Cargo.toml"

portable_dir="$release_dir/cast-${version}-linux-${arch}"
rm -rf "$portable_dir"
mkdir -p "$portable_dir/usr/bin" "$portable_dir/usr/share/applications"
install -m 755 "$project_root/target/release/cast" "$portable_dir/usr/bin/cast"
cat > "$portable_dir/usr/share/applications/cast.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Cast
Comment=Raycast-inspired application launcher for Linux
Exec=/usr/bin/cast
Terminal=false
Categories=Utility;
StartupNotify=true
EOF

tar -C "$release_dir" -czf "$release_dir/cast-${version}-linux-${arch}.tar.gz" "cast-${version}-linux-${arch}"

# Debian/Ubuntu package
package_dir="$release_dir/cast_${version}_${arch}"
rm -rf "$package_dir"
mkdir -p "$package_dir/DEBIAN" "$package_dir/usr/bin" "$package_dir/usr/share/applications"
chmod 755 "$package_dir" "$package_dir/DEBIAN" "$package_dir/usr" "$package_dir/usr/bin" "$package_dir/usr/share" "$package_dir/usr/share/applications"
install -m 755 "$project_root/target/release/cast" "$package_dir/usr/bin/cast"
cat > "$package_dir/usr/share/applications/cast.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Cast
Comment=Raycast-inspired application launcher for Linux
Exec=/usr/bin/cast
Terminal=false
Categories=Utility;
StartupNotify=true
EOF
cat > "$package_dir/DEBIAN/control" <<EOF
Package: cast
Version: ${version}
Section: utils
Priority: optional
Architecture: ${arch}
Maintainer: Cast Team <team@cast.local>
Description: Raycast-inspired application launcher for Linux.
EOF
dpkg-deb --build "$package_dir" "$release_dir/cast_${version}_${arch}.deb"

# Arch package: pacman-compatible tarball containing the installed filesystem tree.
arch_dir="$release_dir/cast-${version}-${arch}-arch"
rm -rf "$arch_dir"
mkdir -p "$arch_dir/usr/bin" "$arch_dir/usr/share/applications"
install -m 755 "$project_root/target/release/cast" "$arch_dir/usr/bin/cast"
cp "$portable_dir/usr/share/applications/cast.desktop" "$arch_dir/usr/share/applications/cast.desktop"
tar -C "$release_dir" --zstd -cf "$release_dir/cast-${version}-${arch}-arch.pkg.tar.zst" "cast-${version}-${arch}-arch"

printf '%s\n' "Built portable archive: $release_dir/cast-${version}-linux-${arch}.tar.gz"
printf '%s\n' "Built Debian package: $release_dir/cast_${version}_${arch}.deb"
printf '%s\n' "Built Arch package: $release_dir/cast-${version}-${arch}-arch.pkg.tar.zst"
