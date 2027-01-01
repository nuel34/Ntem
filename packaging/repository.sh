#!/usr/bin/env bash
# Makes the site that apt, dnf and pacman install and update Ntem from, out of the
# signed packages of a release. Reads the private key from SIGNING_KEY.
# Needs apt-ftparchive, createrepo_c and repo-add.
# Usage: repository.sh <folder with packages> <new folder for the site> <its address>
set -euo pipefail

public_key=$(realpath "${PUBLIC_KEY:-$(dirname "$0")/ntem-signing-key.asc}")
: "${SIGNING_KEY:?The signing key is missing}"
packages=$(realpath "$1")
address=${3%/}
mkdir "$2"
cd "$2"

GNUPGHOME=$(mktemp -d)
export GNUPGHOME
trap 'gpgconf --kill all; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --quiet --import <<<"$SIGNING_KEY"
unset SIGNING_KEY
key=$(gpg --batch --with-colons --show-keys "$public_key" | awk -F: '/^fpr/ {print $10; exit}')
sign() { gpg --batch --yes --local-user "$key!" --digest-algo SHA512 "$@"; }

cp "$public_key" ntem-signing-key.asc

apt_suite() { # its name, and how the files for it are marked
    install -Dm644 -t "deb/pool/$1" "$packages"/ntem_*"$2"_amd64.deb
    (
        cd deb
        lists=dists/$1/main/binary-amd64
        mkdir -p "$lists"
        apt-ftparchive packages "pool/$1" > "$lists/Packages"
        gzip -9nk "$lists/Packages"
        apt-ftparchive -o APT::FTPArchive::Release::Origin=Ntem -o APT::FTPArchive::Release::Label=Ntem \
            -o "APT::FTPArchive::Release::Suite=$1" -o "APT::FTPArchive::Release::Codename=$1" \
            -o APT::FTPArchive::Release::Architectures=amd64 -o APT::FTPArchive::Release::Components=main \
            release "dists/$1" > Release
        mv Release "dists/$1/Release"
        sign --clearsign --output "dists/$1/InRelease" "dists/$1/Release"
    )
    # The key is good for this address only, not for the rest of the system.
    {
        printf 'Types: deb\nURIs: %s/deb\nSuites: %s\nComponents: main\nArchitectures: amd64\nSigned-By:\n' "$address" "$1"
        sed 's/^$/./; s/^/ /' "$public_key"
    } > "$1.sources"
}
apt_suite trixie debian13
apt_suite resolute ubuntu26.04

for package in "$packages"/ntem-*.fc*.x86_64.rpm; do
    fedora=$(sed 's/.*\.fc\([0-9]*\)\..*/\1/' <<<"$package")
    install -Dm644 -t "rpm/fedora-$fedora" "$package"
    createrepo_c --quiet "rpm/fedora-$fedora"
    sign --armor --detach-sign "rpm/fedora-$fedora/repodata/repomd.xml"
done
cat > ntem.repo <<EOF
[ntem]
name=Ntem
baseurl=$address/rpm/fedora-\$releasever
gpgkey=$address/ntem-signing-key.asc
gpgcheck=1
repo_gpgcheck=1
skip_if_unavailable=1
EOF

install -Dm644 -t arch "$packages"/ntem-*-x86_64.pkg.tar.zst{,.sig}
repo-add --quiet --sign --key "$key" arch/ntem.db.tar.gz arch/*.pkg.tar.zst

cat > index.html <<'EOF'
<!doctype html>
<meta charset="utf-8">
<meta http-equiv="refresh" content="0; url=https://github.com/nuel34/Ntem#install">
<title>Ntem</title>
<a href="https://github.com/nuel34/Ntem#install">How to install Ntem</a>
EOF
