"""The part of a desktop that the GlobalShortcuts portal asks. It agrees to
every shortcut, and presses it a moment later."""

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

SHORTCUTS = "org.freedesktop.impl.portal.GlobalShortcuts"
SESSION = "org.freedesktop.impl.portal.Session"


class Session(dbus.service.Object):
    @dbus.service.method(SESSION)
    def Close(self):
        print("desktop: session closed", flush=True)
        self.remove_from_connection()


class Desktop(dbus.service.Object):
    @dbus.service.method(SHORTCUTS, in_signature="oosa{sv}", out_signature="ua{sv}")
    def CreateSession(self, _handle, session, app, _options):
        print(f"desktop: session for {app!r}", flush=True)
        Session(self.connection, session)
        return 0, {}

    @dbus.service.method(SHORTCUTS, in_signature="ooa(sa{sv})sa{sv}", out_signature="ua{sv}")
    def BindShortcuts(self, _handle, session, shortcuts, _parent, _options):
        bound = dbus.Array(signature="(sa{sv})")
        for name, about in shortcuts:
            keys = about["preferred_trigger"]
            print(f"desktop: {name} on {keys}", flush=True)
            about = {"description": about["description"], "trigger_description": keys}
            bound.append(dbus.Struct((name, dbus.Dictionary(about, signature="sv")), signature="sa{sv}"))
            GLib.timeout_add(300, self.press, session, name)
        return 0, {"shortcuts": bound}

    def press(self, session, name):
        self.Activated(session, name, dbus.UInt64(1), dbus.Dictionary(signature="sv"))
        return False

    @dbus.service.signal(SHORTCUTS, signature="osta{sv}")
    def Activated(self, session, name, time, options):
        pass

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="s", out_signature="a{sv}")
    def GetAll(self, _interface):
        return {"version": dbus.UInt32(1)}

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, _interface, _name):
        return dbus.UInt32(1)


dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.impl.portal.desktop.test", bus)
desktop = Desktop(bus, "/org/freedesktop/portal/desktop")
GLib.MainLoop().run()
