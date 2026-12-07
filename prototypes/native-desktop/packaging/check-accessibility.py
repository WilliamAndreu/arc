"""Drive the extracted Linux preview through AT-SPI on an isolated session bus."""

from contextlib import contextmanager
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


def assistant_fixture(data, repository):
    bin_dir = data / "bin"
    bin_dir.mkdir()
    receipt = data / "assistant-pid"
    executable = bin_dir / "codex"
    executable.write_text(
        '#!/bin/sh\n'
        'set -eu\n'
        '[ "$(pwd -P)" = "$ARC_FIXTURE_REPOSITORY" ]\n'
        '[ "$#" -eq 0 ]\n'
        'printf "%s\\n" "$$" > "$ARC_FIXTURE_ASSISTANT_PID"\n'
        'printf "ARC_PACKAGED_CODEX_READY\\n"\n'
        'while IFS= read -r line; do :; done\n',
        encoding="utf-8",
    )
    executable.chmod(0o700)
    return receipt, dict(
        ARC_FIXTURE_REPOSITORY=str(repository.resolve()),
        ARC_FIXTURE_ASSISTANT_PID=str(receipt),
        PATH=os.pathsep.join((str(bin_dir), os.environ.get("PATH", os.defpath))),
    )


def find_application(pid):
    desktop = Atspi.get_desktop(0)
    for index in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(index)
        if app and app.get_process_id() == pid:
            return app
    return None


def assistant_activity(app):
    return any(item.get_name() == "Today · 1 sessions" for item in descendants(app))


def check_workspace(pid, assistant_receipt):
    def application():
        return find_application(pid)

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
    click("Integrations")
    click("Jira")
    wait_for("the Jira view", lambda: any(
        item.get_name() == "Jira issue" for item in descendants(application())
    ))
    click("Integrations: Jira")
    click("Remote review")
    wait_for("the selected remote review integration", lambda: any(
        item.get_name() == "Integrations: Remote review" for item in descendants(application())
    ))
    click("Home")
    click("Browse files in companion")
    click("Cancel")
    wait_for("workspace still selected after cancel", lambda: any(
        item.get_name() == "Project repository: workspace"
        for item in descendants(application())
    ) and not any(
        item.get_name() == "Trust this repository?" for item in descendants(application())
    ))
    click("Review changes in workspace")
    click("Trust and inspect")
    wait_for("the workspace change list opened from Home", lambda: any(
        item.get_name() == "Unstaged · workspace.txt" for item in descendants(application())
    ))
    click("Home")
    click("Browse files in workspace")
    wait_for("the repository files panel opened from Home", lambda: any(
        item.get_name() == "Repository files" for item in descendants(application())
    ))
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

    click("Terminal: Shell")
    click("Codex")
    wait_for("the selected Codex provider", lambda: any(
        item.get_name() == "Terminal: Codex" for item in descendants(application())
    ))
    click("Start session")
    assistant_pid = wait_for(
        "a provider process in the fixture repository",
        lambda: int(value) if assistant_receipt.is_file()
        and (value := assistant_receipt.read_text()).strip() else None,
    )
    wait_for("the provider output in the terminal", lambda: any(
        "ARC_PACKAGED_CODEX_READY" in (item.get_name() or "")
        for item in descendants(application())
    ))
    click("Home")
    wait_for("the provider session in Home", lambda: assistant_activity(application()))
    click("Browse files in companion")
    click("Trust and inspect")
    wait_for("the companion repository selected", lambda: any(
        item.get_name() == "Project repository: companion"
        for item in descendants(application())
    ))
    click("Home")
    click("Open Codex session in workspace, running")
    wait_for("the original workspace session visible after opening it from Home", lambda: any(
        "ARC_PACKAGED_CODEX_READY" in (item.get_name() or "")
        for item in descendants(application())
    ))
    click("Detach terminal")
    check_frames(2)
    click("Open Codex session in workspace, running")
    click("Return terminal to main window")
    check_frames(1)
    process_path = Path(f"/proc/{assistant_pid}")
    if not process_path.exists():
        raise RuntimeError("The provider process exited before Stop session")
    click("Stop session")
    wait_for("the provider process to exit", lambda: not process_path.exists())


@contextmanager
def run_app(executable, repository, environment):
    with subprocess.Popen([executable], cwd=repository, env=environment) as process:
        try:
            yield process.pid
        finally:
            process.terminate()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()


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
    receipt, fixture_environment = assistant_fixture(data, repository)
    environment = dict(os.environ, **fixture_environment, XDG_DATA_HOME=str(data),
                       XDG_CONFIG_HOME=str(data / "config"))
    with run_app(executable, repository, environment) as pid:
        check_workspace(pid, receipt)
    with run_app(executable, repository, environment) as pid:
        wait_for("the saved assistant session after restart",
                 lambda: assistant_activity(find_application(pid)))
    print("Verified packaged AT-SPI project review, window lifecycle, and assistant session recovery")


if __name__ == "__main__":
    main()
