#!/usr/bin/env bash
# Tries the GlobalShortcuts listener against the real desktop portal, on a bus
# of its own. `desktop.py` stands in for GNOME or KDE and presses the keys.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
if [ -z "${NTEM_PORTAL_TEST:-}" ]; then
    folder=$(mktemp -d)
    mkdir -p "$folder"/{portals,config/xdg-desktop-portal,data}
    mkdir -m700 "$folder/run"
    printf '[portal]\nDBusName=org.freedesktop.impl.portal.desktop.test\nInterfaces=org.freedesktop.impl.portal.GlobalShortcuts\nUseIn=test\n' \
        > "$folder/portals/test.portal"
    printf '[preferred]\ndefault=test\n' > "$folder/config/xdg-desktop-portal/portals.conf"
    # Some versions look for it here instead.
    cp "$folder/config/xdg-desktop-portal/portals.conf" "$folder/portals"
    # Set before the bus starts, since it starts the portal.
    NTEM_PORTAL_TEST=1 XDG_DESKTOP_PORTAL_DIR="$folder/portals" XDG_CONFIG_HOME="$folder/config" \
        XDG_DATA_HOME="$folder/data" XDG_RUNTIME_DIR="$folder/run" XDG_CURRENT_DESKTOP=test \
        exec timeout 60 dbus-run-session -- "$0"
fi
python3 "$here/desktop.py" &
sleep 1
P="--session --dest org.freedesktop.portal.Desktop --object-path /org/freedesktop/portal/desktop --method org.freedesktop.portal.GlobalShortcuts"
echo "OLD WAY"; r=$(gdbus call $P.CreateSession "{'handle_token': <'a'>, 'session_handle_token': <'b'>}"); echo "OLD WAY $r"
who=$(sed "s#.*request/\\([^/]*\\)/.*#\\1#" <<<"$r")
gdbus call $P.BindShortcuts "/org/freedesktop/portal/desktop/session/$who/b" "[('x', {'description': <'d'>, 'preferred_trigger': <'LOGO+space'>})]" "" "{}" 2>&1 | sed 's/^/OLD WAY /' || true
cargo test -p ntem-hotkey --locked -- --ignored --exact portal::tests::hears_the_shortcut_and_changes_it
