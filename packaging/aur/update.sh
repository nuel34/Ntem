#!/usr/bin/env bash
# Points the AUR package at a release. Runs on Arch. Usage: update.sh 0.6.1
set -euo pipefail
cd "$(dirname "$0")"
version=$1
sum=$(curl -fsSL "https://github.com/nuel34/Ntem/releases/download/v$version/SHA256SUMS" |
    awk -v file="ntem-$version-1-x86_64.pkg.tar.zst" '$2 == file {print $1}')
[[ $sum =~ ^[0-9a-f]{64}$ ]]
sed -i "s/^pkgver=.*/pkgver=$version/; s/^pkgrel=.*/pkgrel=1/; s/^sha256sums=.*/sha256sums=('$sum')/" PKGBUILD
makepkg --printsrcinfo > .SRCINFO
