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

# Installs and removes a small package as Ntem does it, for someone who needs
# permission. polkit decides about that, and rules stand in for a person here.
case $ID in
debian|ubuntu) apt-get install -qy --no-install-recommends polkitd pkexec passwd ;;
fedora) dnf -qy install polkit shadow-utils util-linux ;;
arch) pacman -S --noconfirm --needed polkit ;;
esac
useradd -m tester
mkdir -p /run/dbus
dbus-daemon --system --fork
polkitd=$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' /usr/share/dbus-1/system-services/org.freedesktop.PolicyKit1.service)
test -x "$polkitd" || polkitd=$(find /usr/lib /usr/libexec -name polkitd -type f | head -n1)
rule() { # yes, no or nothing
    rm -f /etc/polkit-1/rules.d/00-tester.rules
    case $1 in yes|no)
        answer=$(echo "$1" | tr a-z A-Z)
        echo "polkit.addRule(function(action, subject) {
            if (subject.user == 'tester') return polkit.Result.$answer; });" \
            > /etc/polkit-1/rules.d/00-tester.rules
        chmod 644 /etc/polkit-1/rules.d/00-tester.rules ;;
    esac
    pkill -x polkitd || true
    sleep 1
    "$polkitd" --no-debug > /tmp/polkitd 2>&1 &
    sleep 2
}
job() { # task
    printf '{"task":"%s","name":"figlet"}' "$1" > /tmp/request
    runuser -u tester -- timeout 120 ntem --package-job < /tmp/request > /tmp/answer || true
    cat /tmp/answer
}
command -v pkill > /dev/null || pkill() { for file in /proc/[0-9]*/comm; do
    if [ "$(cat "$file" 2>/dev/null)" = "$2" ]; then kill "$(echo "$file" | cut -d/ -f3)"; fi; done; }
test ! -e /usr/bin/figlet
rule nothing # Nobody can be asked, so Ntem would open a terminal.
job install
grep -q noWindow /tmp/answer
rule no
job install
grep -q 'did not allow' /tmp/answer
test ! -e /usr/bin/figlet
rule yes
job install
grep -q done /tmp/answer
test -e /usr/bin/figlet
job remove
grep -q done /tmp/answer
test ! -e /usr/bin/figlet
echo "Ntem installs and removes software on $PRETTY_NAME"
