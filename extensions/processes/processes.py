"""Lists your running programs, the busiest first. Enter stops one."""

import json
import os
import signal
import sys
import time

TICKS = os.sysconf("SC_CLK_TCK")
PAGE = os.sysconf("SC_PAGE_SIZE")
# Stopping one of these would end the whole session.
KEEP = {
    "systemd", "(sd-pam)", "dbus-daemon", "dbus-broker", "dbus-broker-lau", "login", "sshd",
    "ntem", "Hyprland", "start-hyprland", "sway", "niri", "gnome-shell", "gnome-session-b", "kwin_wayland",
    "kwin_x11", "plasmashell", "startplasma-way", "ksmserver", "Xorg", "Xwayland", "cinnamon",
    "xfce4-session", "gdm-wayland-ses", "gdm-x-session", "uwsm", "pipewire", "wireplumber",
}


def read(pid):
    """Its name, processor time and start time, or None when it is gone."""
    try:
        with open(f"/proc/{pid}/stat") as file:
            text = file.read()
        with open(f"/proc/{pid}/statm") as file:
            memory = int(file.read().split()[1]) * PAGE
    except (OSError, ValueError, IndexError):
        return None
    # The name is in brackets and can hold anything, brackets too.
    name = text[text.index("(") + 1 : text.rindex(")")]
    rest = text[text.rindex(")") + 2 :].split()
    if rest[0] in "ZX":
        return None
    return name, int(rest[11]) + int(rest[12]), rest[19], memory


def mine():
    me = {os.getpid(), os.getppid()}
    for entry in os.scandir("/proc"):
        if not entry.name.isdigit() or int(entry.name) in me:
            continue
        try:
            if entry.stat().st_uid != os.getuid():
                continue
        except OSError:
            continue
        found = read(entry.name)
        if found and found[0] not in KEEP:
            yield entry.name, found


def size(count):
    return f"{count / 1024**3:.1f} GB" if count >= 1024**3 else f"{count / 1024**2:.0f} MB"


def search(query):
    before = dict(mine())
    began = time.monotonic()
    time.sleep(0.25)
    passed = time.monotonic() - began
    rows = []
    for pid, (name, used, started, memory) in mine():
        if query.lower() not in name.lower() and query != pid:
            continue
        busy = 0
        if pid in before and before[pid][2] == started:
            busy = (used - before[pid][1]) / TICKS / passed * 100
        rows.append((busy, memory, pid, name, started))
    rows.sort(reverse=True)
    return [
        {
            "title": f"Stop {name}",
            "subtitle": f"{busy:.0f}% processor, {size(memory)} memory, number {pid}",
            "action": {"run": [pid, started]},
        }
        for busy, memory, pid, name, started in rows[:50]
    ]


def stop(pid, started):
    """Asks it to close, and ends it when it is still there after 3 seconds."""

    def still_there():
        # Another program can get the same number later.
        found = read(pid)
        return found and found[2] == started

    for how, wait in ((signal.SIGTERM, 3), (signal.SIGKILL, 0)):
        if not still_there():
            return
        os.kill(int(pid), how)
        until = time.monotonic() + wait
        while time.monotonic() < until and still_there():
            time.sleep(0.1)


if sys.argv[1] == "run":
    try:
        stop(*sys.argv[2:4])
    except ProcessLookupError:
        pass
else:
    print(json.dumps(search(sys.argv[2].strip())))
