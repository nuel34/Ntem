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
job() { # task, and a package
    printf '{"task":"%s","name":"%s"}' "$1" "${2-figlet}" > /tmp/request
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

# The AUR and Omarchy call sudo themselves. That has to work after one yes, for
# someone whom sudo itself allows nothing.
if [ "$ID" = arch ]; then
    pacman -S --noconfirm --needed base-devel git
    sed -i 's/^#*PKGEXT=.*/PKGEXT=.pkg.tar/' /etc/makepkg.conf
    runuser -u tester -- sh -c 'cd && git clone -q https://aur.archlinux.org/yay-bin.git && cd yay-bin && makepkg'
    pacman -U --noconfirm /home/tester/yay-bin/yay-bin-[0-9]*.pkg.tar
    export HOME=/home/tester
    if runuser -u tester -- sudo -n true; then exit 1; fi

    rule no
    job installAur figlet-fonts
    grep -q 'did not allow' /tmp/answer
    if pacman -Q figlet-fonts; then exit 1; fi
    rule yes
    # This also needs figlet, which is not from the AUR.
    job installAur figlet-fonts
    grep -q done /tmp/answer
    pacman -Q figlet figlet-fonts
    job remove figlet-fonts
    grep -q done /tmp/answer

    # Building a package runs what others wrote, which may try for more. Only
    # pacman gets rights, and the user's own programs don't stand in for others.
    mkdir /home/tester/bin
    printf '#!/bin/sh\ntouch /tmp/shadowed\n' | tee /home/tester/bin/yay > /home/tester/bin/sudo
    chmod 755 /home/tester/bin/*
    mv /usr/bin/yay /tmp/yay
    cat > /usr/local/bin/yay <<'END'
#!/bin/bash
set -x
if sudo -n touch /root/slipped; then exit 1; fi
if sudo sh -c 'pacman -V; touch /root/slipped'; then exit 1; fi
if /usr/bin/sudo -u root -- touch /root/slipped; then exit 1; fi
sudo -v && sudo pacman -Sy
END
    chmod 755 /usr/local/bin/yay
    PATH="/home/tester/bin:$PATH" job installAur figlet-fonts
    grep -q done /tmp/answer
    test ! -e /root/slipped
    test ! -e /tmp/shadowed
    rm -r /usr/local/bin/yay /home/tester/bin
    mv /tmp/yay /usr/bin/yay

    # Asks in all the ways that Omarchy's updater does.
    cat > /usr/local/bin/omarchy-update <<'END'
#!/bin/bash
set -ex
[[ $(id -un) == tester && $1 == -y ]]
if [[ -z ${INSIDE:-} ]]; then
    INSIDE=1 SHELL=/bin/bash exec script -qefc "$0 $*" /tmp/update.log
fi
[[ -t 0 ]]
sudo true
sudo -v
sudo -n true
/usr/bin/sudo -n /usr/bin/true
[[ $(sudo id -u) == 0 && $(sudo sh -c 'echo $SUDO_USER') == tester ]]
[[ $(echo through | sudo cat) == through ]]
cd /usr && [[ $(sudo pwd) == /usr ]]
status=0; sudo sh -c 'exit 7' || status=$?; [[ $status == 7 ]]
/usr/bin/sudo -b -- sh -c 'sleep 1; touch /root/background'
sudo pacman -S --noconfirm sudo # Replaces the file that is hidden.
/usr/bin/sudo -n true
sudo touch /root/updated
sleep 2
END
    chmod 755 /usr/local/bin/omarchy-update
    job update ''
    cat /tmp/update.log
    grep -q done /tmp/answer
    test -e /root/updated
    test -e /root/background
    # Nothing is left of it.
    sleep 1
    if pgrep -f allow-job; then exit 1; fi
    if runuser -u tester -- sudo -n true; then exit 1; fi
    runuser -u tester -- sh -c '! NTEM_JOB=ntem-job-1 ntem --ask-for-job true'
    echo "One yes is enough for the AUR and for Omarchy's updater"
fi
