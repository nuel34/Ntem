#!/usr/bin/env bash
# Tries Ntem with the window manager of KDE Plasma, which draws on a screen that
# does not exist. Runs as root in an empty container of Debian or Arch, with the
# tests that were built before in `ntem-tests`.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

if [ "$(id -u)" = 0 ]; then
    if command -v pacman > /dev/null; then
        pacman -Syu --noconfirm --needed kwin kglobalacceld kservice gtk3 python-gobject \
            webkit2gtk-4.1 libayatana-appindicator wl-clipboard > /tmp/install.log || { tail /tmp/install.log; exit 1; }
    else
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -q > /dev/null
        apt-get install -y -q --no-install-recommends kwin-wayland kglobalacceld libkf6service-bin \
            dbus-daemon python3-gi gir1.2-gtk-3.0 libwebkit2gtk-4.1-0 \
            libayatana-appindicator3-1 wl-clipboard > /tmp/install.log || { tail /tmp/install.log; exit 1; }
    fi
    # KDE lets Ntem press keys because of its desktop file, so these are in the
    # places where the package puts them.
    install -Dm755 "$here/../../ntem-tests" /usr/bin/ntem
    install -Dm644 "$here/../../packaging/ntem.desktop" /usr/share/applications/ntem.desktop
    # Plasma brings this list of programs along, and KDE finds none without it.
    if [ ! -e /etc/xdg/menus/applications.menu ]; then
        mkdir -p /etc/xdg/menus
        printf '<!DOCTYPE Menu PUBLIC "-//freedesktop//DTD Menu 1.0//EN" "http://www.freedesktop.org/standards/menu-spec/1.0/menu.dtd">\n<Menu><Name>Applications</Name><DefaultAppDirs/><DefaultDirectoryDirs/><Include><All/></Include></Menu>\n' \
            > /etc/xdg/menus/applications.menu
    fi
    # It may run faster than others, which containers do not allow.
    setcap -r "$(command -v kwin_wayland)" 2> /dev/null || true
    useradd -m person
    kwin_wayland --version || true
    failed=0
    for layout in us us:dvorak fr cz ru us,ru; do
        echo "== Keyboard layout: $layout"
        setpriv --reuid=person --regid=person --init-groups env HOME=/home/person LAYOUT="$layout" \
            timeout 150 dbus-run-session -- "$0" || failed=1
    done
    exit $failed
fi

folder=$(mktemp -d)
export NTEM_KDE_TEST=$folder XDG_RUNTIME_DIR=$folder/run XDG_CONFIG_HOME=$folder/config XDG_CACHE_HOME=$folder/cache
export LC_ALL=C.UTF-8 GDK_BACKEND=wayland
unset DISPLAY
mkdir -m 700 "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
printf '[Layout]\nUse=true\nLayoutList=%s\nVariantList=%s\n' "${LAYOUT%:*}" "$(expr "$LAYOUT" : '.*:\(.*\)' || true)" \
    > "$XDG_CONFIG_HOME/kxkbrc"
QT_LOGGING_RULES='kwin_core.debug=true;kglobalaccel*.debug=true' KWIN_COMPOSE=Q \
    kwin_wayland --virtual --width 1280 --height 800 --no-lockscreen --socket wayland-kde > "$folder/kwin.log" 2>&1 &
# Only from here on: without the rest of Plasma, these make KWin itself crash.
export XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 XDG_SESSION_TYPE=wayland
export WAYLAND_DISPLAY=wayland-kde
for _ in $(seq 100); do [ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] && break; sleep .1; done
[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] || { echo "KWin did not start:"; cat "$folder/kwin.log"; exit 1; }
for window in one two; do python3 "$here/kde_window.py" "$window" & done
sleep 1
printf 'From the clipboard' | wl-copy
if ! timeout 60 /usr/bin/ntem --ignored --exact kde::tests::works_on_kde --nocapture; then
    echo "-- KWin said:"
    tail -n 60 "$folder/kwin.log"
    exit 1
fi
