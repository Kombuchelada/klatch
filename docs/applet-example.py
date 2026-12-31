#!/usr/bin/env python3
"""Prints Klatch's unread chats whenever something changes. See applets.md.

    applet-example.py [--demo]

Needs PyGObject (python3-gi), which most desktops come with.
"""

import sys

from gi.repository import Gio, GLib

NAME = "io.github.kombuchelada.klatch" + (".Demo" if "--demo" in sys.argv else "")
PATH = "/io/github/kombuchelada/klatch"
INTERFACE = "io.github.kombuchelada.klatch.Chats1"


class Applet:
    def __init__(self):
        self.waiting = 0
        self.klatch = Gio.DBusProxy.new_for_bus_sync(
            Gio.BusType.SESSION,
            Gio.DBusProxyFlags.DO_NOT_AUTO_START,
            None,
            NAME,
            PATH,
            INTERFACE,
        )
        self.klatch.connect("g-signal", lambda *_: self.update_soon())
        self.klatch.connect("g-properties-changed", lambda *_: self.update_soon())
        # Klatch was started, or quit.
        self.klatch.connect("notify::g-name-owner", lambda *_: self.update_soon())
        self.update_soon()

    def update_soon(self):
        """Changes come in bursts, so this waits until it has been quiet for a moment."""
        if self.waiting:
            GLib.source_remove(self.waiting)
        self.waiting = GLib.timeout_add(200, self.update)

    def update(self):
        self.waiting = 0
        if not self.klatch.get_name_owner():
            print("Klatch isn't running", flush=True)
        elif not self.klatch.get_cached_property("Enabled").unpack():
            print("Turn on “Allow Applets” in Klatch's settings", flush=True)
        else:
            self.klatch.call(
                "List", GLib.Variant("(u)", (10,)), Gio.DBusCallFlags.NONE, -1, None, self.show
            )
        return GLib.SOURCE_REMOVE

    def show(self, klatch, result):
        try:
            (chats,) = klatch.call_finish(result).unpack()
        except GLib.Error as error:
            return print(error.message, file=sys.stderr)
        unread = klatch.get_cached_property("Unread").unpack()
        print(f"\n{unread} unread", flush=True)
        for chat in chats:
            if chat["unread"]:
                print(f"  {chat['title']}: {chat['preview']}", flush=True)
        # To answer: klatch.call("Reply", GLib.Variant("(ss)", (chat["id"], "Hello")), …)


Applet()
try:
    GLib.MainLoop().run()
except KeyboardInterrupt:
    pass
