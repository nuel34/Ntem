#!/bin/sh
# Lets Ntem's own code list, install, update and remove software. It changes the
# system, so only run it in a throwaway container, as root:
#   docker run --rm -v "$PWD:/src:ro" alpine /src/packaging/check-packages.sh TEST
# TEST is the test program of ntem-core, built for musl so that it runs anywhere.
set -eu
test=$1
. /etc/os-release
echo "Checking $PRETTY_NAME"
case " $ID ${ID_LIKE:-} " in
*" debian "*) apt-get update -q; apt-get install -qy sudo build-essential ;;
*" fedora "*) dnf -qy install sudo ;;
*" arch "*) pacman -Sy --noconfirm --needed sudo pacman-contrib fakeroot ;;
*suse*) zypper -n refresh; zypper -n install sudo ;;
*" alpine "*) apk add -U sudo bash coreutils ;;
*" void "*) xbps-install -Suy xbps; xbps-install -Sy sudo bash ;;
*) echo "Unknown system" >&2; exit 1 ;;
esac > /dev/null
# Ntem reads the lists without rights.
mkdir -m 777 /tmp/nobody
cp "$test" /tmp/packages-test
chmod 755 /tmp/packages-test
chroot --userspec=nobody / env HOME=/tmp/nobody /tmp/packages-test reads_the_packages --ignored --test-threads=1 --nocapture
NTEM_MAY_CHANGE_PACKAGES=yes /tmp/packages-test changes_the_packages --ignored --nocapture
