#!/usr/bin/env python3
"""A window with a text field, which saves what is typed into it."""
import os
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk

name = sys.argv[1]
GLib.set_prgname(f"org.example.{name}")
window = Gtk.Window(title=name)
window.set_default_size(500, 200)
field = Gtk.Entry()
window.add(field)


def save(_):
    with open(os.path.join(os.environ["NTEM_KDE_TEST"], f"{name}.text"), "w") as file:
        file.write(field.get_text())


field.connect("changed", save)
window.show_all()
Gtk.main()
