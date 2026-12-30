#!/bin/sh
# Installs the package from /out on a clean system, with only the dependencies
# it names, and checks that Ntem starts. Run in a throwaway container.
set -eu
out=${OUT:-/out}
. /etc/os-release
case $ID in
debian|ubuntu)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -qy --no-install-recommends "$out"/ntem_*"$ID$VERSION_ID"_*.deb
    ldd /usr/bin/ntem > /tmp/libraries
    apt-get install -qy --no-install-recommends xvfb dbus ;;
fedora)
    dnf -qy install --setopt=install_weak_deps=False "$out"/ntem-*.fc"$VERSION_ID".*.rpm
    ldd /usr/bin/ntem > /tmp/libraries
    dnf -qy install --setopt=install_weak_deps=False xorg-x11-server-Xvfb dbus-daemon ;;
arch)
    pacman -Syu --noconfirm
    pacman -U --noconfirm "$out"/ntem-*.pkg.tar.zst
    ldd /usr/bin/ntem > /tmp/libraries
    pacman -S --noconfirm --needed xorg-server-xvfb dbus ;;
esac

if grep 'not found' /tmp/libraries; then exit 1; fi
test -f /usr/share/applications/ntem.desktop
test -f /usr/share/icons/hicolor/scalable/apps/ntem.svg
ntem --help

export DISPLAY=:9 XDG_RUNTIME_DIR=/tmp/run RUST_LOG=info LIBGL_ALWAYS_SOFTWARE=1
mkdir -pm700 "$XDG_RUNTIME_DIR"
Xvfb :9 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
status=0
timeout 10 dbus-run-session -- ntem > /tmp/log 2>&1 &
ntem_job=$!
sleep 6
# The running copy answers, so it got through its whole start.
test -S "$XDG_RUNTIME_DIR/ntem.sock"
wait "$ntem_job" || status=$?
cat /tmp/log
test "$status" = 124
if grep -E 'panicked|cannot open shared object' /tmp/log; then exit 1; fi
echo "Ntem starts on $PRETTY_NAME"

# Installs and removes a small package as Ntem does it, for someone who has to
# give a password.
case $ID in
debian|ubuntu) apt-get install -qy --no-install-recommends sudo passwd ;;
fedora) dnf -qy install sudo shadow-utils ;;
arch) pacman -S --noconfirm --needed sudo ;;
esac
useradd -m tester
echo 'tester:right' | chpasswd
echo 'tester ALL=(ALL) ALL' > /etc/sudoers.d/tester
chmod 440 /etc/sudoers.d/tester
job() { # task password
    printf '{"task":"%s","name":"figlet","password":"%s"}' "$1" "$2" |
        sudo -u tester timeout 120 ntem --package-job || true
}
test ! -e /usr/bin/figlet
job install wrong | tee /tmp/answer
grep -q 'password is not right' /tmp/answer
test ! -e /usr/bin/figlet
job install right | tee /tmp/answer
grep -q done /tmp/answer
test -e /usr/bin/figlet
job remove right | tee /tmp/answer
grep -q done /tmp/answer
test ! -e /usr/bin/figlet
echo "Ntem installs and removes software on $PRETTY_NAME"
