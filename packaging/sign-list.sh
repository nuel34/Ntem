#!/usr/bin/env bash
# Signs the list of extensions, which Ntem checks with the key it has built in.
# Reads the private key from SIGNING_KEY. Usage: sign-list.sh <folder with index.json>
set -euo pipefail

public_key=$(realpath "${PUBLIC_KEY:-$(dirname "$0")/ntem-signing-key.asc}")
: "${SIGNING_KEY:?The signing key is missing}"
cd "$1"

GNUPGHOME=$(mktemp -d)
export GNUPGHOME
trap 'gpgconf --kill all; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --quiet --import <<<"$SIGNING_KEY"
unset SIGNING_KEY

# Only the key that people are told to trust will do.
key=$(gpg --batch --with-colons --show-keys "$public_key" | awk -F: '/^fpr/ {print $10; exit}')
gpg --batch --yes --local-user "$key!" --detach-sign index.json

# Check it as Ntem does.
gpg --batch --yes --dearmor --output "$GNUPGHOME/public.gpg" "$public_key"
gpgv --keyring "$GNUPGHOME/public.gpg" index.json.sig index.json
