#!/bin/sh
# Builds, tests and packages Ntem for the distribution it runs on. Meant for a
# throwaway container, as root, since it installs what it needs:
#   podman run --rm -v "$PWD:/src:ro" -v "$PWD/dist:/out" debian:13 /src/packaging/build.sh
# The package is left in /out.
set -eu
src=$(cd "$(dirname "$0")/.." && pwd)
out=${OUT:-/out}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$src/ntem/Cargo.toml" | head -n1)
summary='Keyboard launcher for apps, files, clipboard history and web searches'
. /etc/os-release

rust() { # Tauri needs a newer Rust than some distributions have.
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -yq --profile minimal
    PATH="$HOME/.cargo/bin:$PATH"
}

build() {
    # The checkout is read-only and may hold files from another system.
    mkdir -p /build
    tar -C "$src" --exclude=./target --exclude=./dist --exclude=./.git \
        --exclude=./frontend/node_modules --exclude=./frontend/dist -c . | tar -C /build -x
    cd /build
    (cd frontend && npm ci --no-audit --no-fund && npm run build)
    export CARGO_PROFILE_RELEASE_STRIP=true
    cargo test --release --workspace --locked
    # Ntem does this without rights.
    test=$(find target/release -path '*ntem_core-*' -type f -perm -u+x | head -n1)
    test -n "$test"
    install -Dm755 "$test" /tmp/packages-test
    mkdir -m 777 /tmp/nobody
    chroot --userspec=nobody / env HOME=/tmp/nobody /tmp/packages-test reads_the_packages --ignored --test-threads=1 --nocapture
    cargo build --release --locked -p ntem
}

install_files() { # root
    install -Dm755 target/release/ntem "$1/usr/bin/ntem"
    install -Dm644 packaging/ntem.desktop "$1/usr/share/applications/ntem.desktop"
    install -Dm644 ntem/icons/ntem.svg "$1/usr/share/icons/hicolor/scalable/apps/ntem.svg"
    install -Dm644 docs/extensions.md "$1/usr/share/doc/ntem/extensions.md"
    install -Dm644 packaging/com.ntem.launcher.policy "$1/usr/share/polkit-1/actions/com.ntem.launcher.policy"
    install -Dm644 LICENSE "$1/usr/share/doc/ntem/copyright"
}

case $ID in
debian|ubuntu)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -qy --no-install-recommends build-essential ca-certificates curl dpkg-dev file \
        nodejs npm pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev
    rust
    build
    root=/build/package
    install_files "$root"
    mkdir -p "$root/DEBIAN" debian
    # Finds the packages that the libraries in use come from.
    printf 'Source: ntem\n\nPackage: ntem\nArchitecture: any\n' > debian/control
    libraries=$(dpkg-shlibdeps -O "$root/usr/bin/ntem" | sed -n 's/^shlibs:Depends=//p')
    test -n "$libraries"
    cat > "$root/DEBIAN/control" <<EOF
Package: ntem
Version: $version-1~$ID$VERSION_ID
Section: utils
Priority: optional
Architecture: $(dpkg --print-architecture)
Maintainer: nuel34 <nuel34@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libraries, ca-certificates, curl, libayatana-appindicator3-1, libglib2.0-bin, xdg-utils
Recommends: brightnessctl, pkexec, wireplumber
Suggests: network-manager, bluez, x11-xkb-utils
Homepage: https://github.com/nuel34/Ntem
Description: $summary
EOF
    dpkg-deb --root-owner-group --build "$root" \
        "$out/ntem_$version-1~$ID${VERSION_ID}_$(dpkg --print-architecture).deb"
    ;;
fedora)
    dnf -qy install --setopt=install_weak_deps=False gcc curl file nodejs npm pkgconf-pkg-config \
        rpm-build webkit2gtk4.1-devel libayatana-appindicator-gtk3-devel librsvg2-devel
    rust
    build
    install_files /build/package
    cat > ntem.spec <<EOF
Name: ntem
Version: $version
Release: 1.fc$VERSION_ID
Summary: $summary
License: MIT
URL: https://github.com/nuel34/Ntem
Requires: curl, libayatana-appindicator-gtk3, glib2, xdg-utils, hicolor-icon-theme
Recommends: brightnessctl, polkit, wireplumber
Suggests: NetworkManager, bluez, xkbcomp
%description
$summary.
%install
cp -a /build/package/. %{buildroot}/
%files
/usr/bin/ntem
/usr/share/applications/ntem.desktop
/usr/share/icons/hicolor/scalable/apps/ntem.svg
/usr/share/polkit-1/actions/com.ntem.launcher.policy
/usr/share/doc/ntem
EOF
    rpmbuild -bb --define "_rpmdir $out" --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
        --define 'debug_package %{nil}' ntem.spec
    ;;
arch)
    pacman -Syu --noconfirm --needed base-devel curl nodejs npm rust \
        webkit2gtk-4.1 libayatana-appindicator librsvg xdg-utils
    build
    install_files /build/package
    # makepkg refuses to run as root.
    id builder >/dev/null 2>&1 || useradd -m builder
    install -d -o builder /build/arch
    install -o builder -m644 packaging/arch/PKGBUILD /build/arch/PKGBUILD
    (cd /build/arch && NTEM_VERSION="$version" runuser -u builder -- makepkg)
    cp /build/arch/*.pkg.tar.zst "$out"
    ;;
*)
    echo "No package is made for $ID" >&2
    exit 1
    ;;
esac
