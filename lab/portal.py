import sys, threading
import gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib
XML = """<node><interface name='org.freedesktop.portal.FileChooser'>
<method name='OpenFile'><arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='a{sv}' direction='in'/><arg type='o' direction='out'/></method>
<property name='version' type='u' access='read'/></interface></node>"""
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
last = {}


def call(_, sender, path, interface, method, args, invocation):
    parent, title, options = args.unpack()
    handle = f"/org/freedesktop/portal/desktop/request/{sender[1:].replace('.', '_')}/{options.get('handle_token', 't')}"
    last.update(sender=sender, handle=handle)
    invocation.return_value(GLib.Variant("(o)", (handle,)))
    print("open", title, "parent", parent or "none", flush=True)


node = Gio.DBusNodeInfo.new_for_xml(XML)
bus.register_object("/org/freedesktop/portal/desktop", node.interfaces[0], call, lambda *_: GLib.Variant("u", 4), None)
Gio.bus_own_name_on_connection(bus, "org.freedesktop.portal.Desktop", Gio.BusNameOwnerFlags.REPLACE, lambda *_: print("ready", flush=True), None)


def cancel():
    bus.emit_signal(last["sender"], last["handle"], "org.freedesktop.portal.Request", "Response", GLib.Variant("(ua{sv})", (1, {})))
    print("cancelled", flush=True)


def commands():
    for _ in sys.stdin:
        GLib.idle_add(cancel)


threading.Thread(target=commands, daemon=True).start()
GLib.MainLoop().run()
