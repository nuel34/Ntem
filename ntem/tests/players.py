"""Stand-ins for a music player, a video player, and one that hangs."""
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

ROOT = "org.mpris.MediaPlayer2"
PLAYER = ROOT + ".Player"


class Player(dbus.service.Object):
    def __init__(self, short, name, tracks, state, hangs=False):
        bus = dbus.SessionBus(private=True)
        self.name, self.tracks, self.state, self.hangs, self.at = name, tracks, state, hangs, 0
        self.owned = dbus.service.BusName(f"{ROOT}.{short}", bus)
        super().__init__(bus, "/org/mpris/MediaPlayer2")

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        if self.hangs:
            time.sleep(1.5)
        if interface == ROOT:
            return {"Identity": self.name}
        title, artist = self.tracks[self.at]
        track = dbus.Dictionary({"xesam:title": title}, signature="sv")
        if artist:
            track["xesam:artist"] = dbus.Array([artist], signature="s")
        return {"PlaybackStatus": self.state, "Metadata": track, "Volume": 1.0}

    @dbus.service.method(PLAYER)
    def PlayPause(self):
        self.state = "Paused" if self.state == "Playing" else "Playing"

    @dbus.service.method(PLAYER)
    def Next(self):
        self.at = min(self.at + 1, len(self.tracks) - 1)

    @dbus.service.method(PLAYER)
    def Previous(self):
        self.at = max(self.at - 1, 0)


if __name__ == "__main__":
    import sys

    DBusGMainLoop(set_as_default=True)
    which = {
        "songs": ("songs", "Songs", [("First song", "Ama"), ("Second song", "Kofi")], "Playing"),
        "film": ("film", "Film", [("", "")], "Paused"),
        "stuck": ("stuck", "Stuck", [("Stuck", "")], "Playing", True),
    }[sys.argv[1]]
    player = Player(*which)
    GLib.MainLoop().run()
