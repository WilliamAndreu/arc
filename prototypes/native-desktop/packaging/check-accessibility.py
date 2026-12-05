"""Drive the extracted Linux preview through AT-SPI on an isolated session bus."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
from xml.etree import ElementTree

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib


def descendants(node):
    if node is not None:
        yield node
        for index in range(node.get_child_count()):
            yield from descendants(node.get_child_at_index(index))


def wait_for(description, check):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.1)
    raise RuntimeError(f"AT-SPI did not expose {description}")


def adapter_paths(pid):
    def call(bus, destination, path, interface, method, parameters=None):
        return bus.call_sync(
            destination, path, interface, method, parameters, None,
            Gio.DBusCallFlags.NONE, 2000,
        ).unpack()[0]

    session = Gio.bus_get_sync(Gio.BusType.SESSION)
    address = call(session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress")
    bus = Gio.DBusConnection.new_for_address_sync(
        address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
        | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None,
    )

    def bus_daemon(method, parameters=None):
        return call(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus",
                    "org.freedesktop.DBus", method, parameters)

    name = next(
        name for name in bus_daemon("ListNames") if name.startswith(":")
        and bus_daemon("GetConnectionUnixProcessID", GLib.Variant("(s)", (name,))) == pid
    )

    def children(path):
        xml = call(bus, name, path, "org.freedesktop.DBus.Introspectable", "Introspect")
        return {node.attrib["name"] for node in ElementTree.fromstring(xml).findall("node")}

    def paths():
        root = "/org/a11y/atspi/accessible"
        # zbus can retain empty parents after removing every exported object.
        return {adapter for adapter in children(root)
                if adapter.isdecimal() and children(f"{root}/{adapter}")}

    return paths


def check_workspace(pid):
    def application():
        desktop = Atspi.get_desktop(0)
        for index in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(index)
            if app and app.get_process_id() == pid:
                return app
        return None

    def click(label, root=application):
        node = wait_for(
            repr(label),
            lambda: next((item for item in descendants(root())
                          if item.get_name() == label), None),
        )
        action = node.get_action_iface()
        if action is None or not action.do_action(0):
            raise RuntimeError(f"AT-SPI could not activate {label!r}")

    def frames():
        app = application()
        if app is None:
            return []
        return [
            child for index in range(app.get_child_count())
            if (child := app.get_child_at_index(index)) is not None
            and child.get_role() == Atspi.Role.FRAME
        ]

    def check_frames(count):
        wait_for(f"{count} Arc window(s)", lambda: len(frames()) == count)

    def project_frame():
        return next((frame for frame in frames() if any(
            item.get_name() == "Close project window" for item in descendants(frame)
        )), None)

    check_frames(1)
    click("Trust repository")
    click("Trust and inspect")
    paths = adapter_paths(pid)
    main_paths = paths()
    click("Open project window")
    check_frames(2)
    click("Changes", project_frame)
    click("Unstaged · workspace.txt", project_frame)
    for line in ("Removed: packaged workspace baseline", "Added: packaged workspace saved"):
        wait_for(line, lambda: any(
            " ".join((item.get_name() or "").split()) == line
            for item in descendants(project_frame())
        ))
    click("Compare with disk", project_frame)
    wait_for("the disk snapshot", lambda: any(
        item.get_name() == "Changes against the disk snapshot"
        for item in descendants(project_frame())
    ))
    wait_for("the secondary adapter on D-Bus", lambda: paths() > main_paths)
    click("Close project window", project_frame)
    check_frames(1)
    wait_for("removal of the secondary accessibility objects", lambda: paths() == main_paths)
    click("Open project window")
    check_frames(2)
    wait_for("the reopened adapter on D-Bus", lambda: paths() > main_paths)
    click("Close project window", project_frame)
    check_frames(1)
    wait_for("removal of the reopened accessibility objects", lambda: paths() == main_paths)


def main():
    executable, repository, marker = map(Path, sys.argv[1:])
    session = "wayland" if "WAYLAND_DISPLAY" in os.environ else "x11"
    data = marker.parent / f"accessibility-{session}-data"
    app_data = data / "arc"
    app_data.mkdir(parents=True)
    shutil.copyfile(marker.with_suffix(".data") / "workspace.db", app_data / "workspace.db")
    for flag in ("IsEnabled", "ScreenReaderEnabled"):
        subprocess.run(
            ["gdbus", "call", "--session", "--dest", "org.a11y.Bus",
             "--object-path", "/org/a11y/bus", "--method",
             "org.freedesktop.DBus.Properties.Set", "org.a11y.Status", flag, "<true>"],
            check=True, stdout=subprocess.DEVNULL,
        )
    environment = dict(os.environ, XDG_DATA_HOME=str(data),
                       XDG_CONFIG_HOME=str(data / "config"))
    with subprocess.Popen([executable], cwd=repository, env=environment) as process:
        try:
            check_workspace(process.pid)
        finally:
            process.terminate()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
    print("Verified packaged project window AT-SPI registration, review, close and reopen")


if __name__ == "__main__":
    main()
