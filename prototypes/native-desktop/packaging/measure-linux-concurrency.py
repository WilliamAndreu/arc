#!/usr/bin/env python3
"""Measure the packaged Arc workspace with two windows and four local shells."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time

from Xlib import X, XK, display, error, protocol
from Xlib.ext import xtest


def wait_for(description, check, timeout=5):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.002)
    raise RuntimeError(f"Timed out waiting for {description}")


class Desktop:
    def __init__(self):
        self.connection = display.Display()

    def find(self, title):
        for window in self.connection.screen().root.query_tree().children:
            try:
                if ((window.get_wm_name() or "").startswith(title)
                        and window.get_attributes().map_state == X.IsViewable):
                    return window
            except error.BadWindow:
                continue
        return None

    def focus(self, window):
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        self.connection.sync()

    def move(self, x, y):
        xtest.fake_input(self.connection, X.MotionNotify, x=x, y=y)
        self.connection.sync()

    def click(self):
        for event in (X.ButtonPress, X.ButtonRelease):
            xtest.fake_input(self.connection, event, 1)
        self.connection.flush()

    def click_at(self, x, y):
        self.move(x, y)
        self.click()

    def press(self, name):
        key = self.connection.keysym_to_keycode(XK.string_to_keysym(name))
        for event in (X.KeyPress, X.KeyRelease):
            xtest.fake_input(self.connection, event, key)
        self.connection.flush()

    def close_window(self, window):
        window.send_event(protocol.event.ClientMessage(
            window=window, client_type=self.connection.intern_atom("WM_PROTOCOLS"),
            data=(32, [self.connection.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
        ))
        self.connection.sync()


def pixels(window, area):
    return window.get_image(*area, X.ZPixmap, 0xFFFFFF).data


def rss_mib(pid):
    fields = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    return int(next(line.split()[1] for line in fields if line.startswith("Rss:"))) / 1024


def shell_pids(pid):
    return {int(child) for task in Path(f"/proc/{pid}/task").iterdir()
            for child in (task / "children").read_text().split()}


@contextmanager
def run_app(executable, repository, environment):
    with subprocess.Popen([executable], cwd=repository, env=environment, stdout=subprocess.DEVNULL) as app:
        try:
            yield app.pid
        finally:
            if app.poll() is None:
                app.terminate()
            try:
                app.wait(timeout=5)
            except subprocess.TimeoutExpired:
                app.kill()


def setup(root, package):
    subprocess.run(["dpkg-deb", "--extract", package, root / "payload"], check=True)
    executable = root / "payload/usr/bin/arc-preview"
    repositories = [root / f"project-{index}" for index in range(1, 5)]
    data = root / "data"
    home = root / "home"
    home.mkdir()
    git_environment = {
        "PATH": os.defpath,
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(root / "config"),
        "GIT_CONFIG_NOSYSTEM": "1",
    }
    for repository in repositories:
        subprocess.run(["git", "-c", "init.templateDir=", "init", "-q", repository],
                       env=git_environment, check=True)

    environment = {key: value for key, value in os.environ.items()
                   if not key.startswith("GIT_") and key not in {"ENV", "WAYLAND_DISPLAY", "AT_SPI_BUS_ADDRESS"}}
    environment.update(git_environment, XDG_DATA_HOME=str(data), SHELL="/bin/sh",
                       LIBGL_ALWAYS_SOFTWARE="1",
                       DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/unavailable-bus")
    database = data / "arc/workspace.db"
    with run_app(executable, repositories[0], environment):
        wait_for("the workspace database", database.is_file)
        time.sleep(0.2)
    with sqlite3.connect(database) as connection:
        connection.executemany(
            "INSERT INTO repositories(work_item_id,position,path) VALUES(1,?,?)",
            enumerate(map(str, repositories)),
        )
    return executable, repositories, environment


def begin_sessions(ui, root_window, repositories):
    def select(index):
        ui.click_at(742, 24)
        time.sleep(0.18)
        ui.click_at(700, 56 + index * 31)
        time.sleep(0.25)

    def start_main_shell():
        ui.click_at(230, 676)
        time.sleep(0.3)

    child = None
    for index in (3, 2, 1):
        select(index)
        if index == 3:
            ui.click_at(460, 59)
            time.sleep(0.2)
            ui.click_at(380, 385)
            time.sleep(0.2)
            ui.click_at(563, 58)
            child = wait_for("the secondary project window", lambda: ui.find("Arc Project"))
            child.configure(x=320, y=155)
            ui.focus(child)
            ui.click_at(426, 751)
            time.sleep(0.3)
            ui.click_at(500, 720)
        else:
            start_main_shell()
            ui.click_at(240, 615)
        command = f"while :; do n=$((n+1)); echo STREAM_{index}-$n; echo x >> throughput; sleep 0.05; done"
        subprocess.run(["xdotool", "type", "--delay", "12", command], check=True, timeout=10)
        ui.press("Return")
        counter = repositories[index] / "throughput"
        wait_for(f"shell {index} to stream", counter.is_file)
        ui.focus(root_window)
    select(0)
    start_main_shell()
    ui.click_at(240, 600)
    return child


def measure_latency(ui, root_window, trials):
    # The terminal rectangle excludes the cursor pixel and the pane rectangle excludes hover.
    echo_area = (38, 535, 42, 33)
    pane_area = (8, 150, 180, 28)

    def timed(action, area, expected):
        if pixels(root_window, area) == expected:
            raise RuntimeError("The measuring region already matches the expected frame")
        started = time.perf_counter()
        action()
        wait_for("the expected frame", lambda: pixels(root_window, area) == expected, timeout=2)
        return round((time.perf_counter() - started) * 1000, 2)

    ui.press("x")
    time.sleep(0.15)
    glyph = pixels(root_window, echo_area)
    ui.press("BackSpace")
    time.sleep(0.15)
    blank = pixels(root_window, echo_area)
    if glyph == blank:
        raise RuntimeError("The foreground shell did not echo the calibration input")
    echo = []
    for _ in range(trials):
        echo.append(timed(lambda: ui.press("x"), echo_area, glyph))
        ui.press("BackSpace")
        wait_for("the reset shell frame", lambda: pixels(root_window, echo_area) == blank)
        time.sleep(0.025)

    home = pixels(root_window, pane_area)
    ui.click_at(228, 24)
    time.sleep(0.15)
    decisions = pixels(root_window, pane_area)
    if home == decisions:
        raise RuntimeError("The Decisions pane did not open")
    ui.click_at(90, 24)
    time.sleep(0.15)
    switches = []
    for index in range(trials):
        to_decisions = index % 2 == 0
        ui.move(228 if to_decisions else 90, 24)
        switches.append(timed(ui.click, pane_area, decisions if to_decisions else home))
        time.sleep(0.05)
    return echo, switches


def measure(package, trials, intervals):
    with tempfile.TemporaryDirectory(prefix="arc-concurrent-") as directory:
        executable, repositories, environment = setup(Path(directory), package)
        ui = Desktop()
        with run_app(executable, repositories[0], environment) as pid:
            primary = wait_for("the main window", lambda: ui.find("Arc"))
            ui.focus(primary)
            time.sleep(0.4)
            secondary = begin_sessions(ui, primary, repositories)
            sessions = shell_pids(pid)
            if len(sessions) != 4:
                raise RuntimeError("Expected four direct shell processes")
            child_area = (12, 545, 180, 70)
            first_frame = pixels(secondary, child_area)
            wait_for("secondary terminal output to repaint", lambda: pixels(secondary, child_area) != first_frame)

            def counters():
                return [(repository / "throughput").stat().st_size // 2 for repository in repositories[1:]]

            before_input = counters()
            echo, switches = measure_latency(ui, primary, trials)
            before_memory = counters()
            memory = []
            started = time.monotonic()
            for index in range(intervals + 1):
                if shell_pids(pid) != sessions:
                    raise RuntimeError("A shell stopped during the memory workload")
                arc = rss_mib(pid)
                shells = [rss_mib(shell) for shell in sorted(sessions)]
                memory.append({"elapsed_seconds": round(time.monotonic() - started, 2),
                               "arc_rss_mib": arc, "shell_rss_mib": shells,
                               "total_rss_mib": arc + sum(shells)})
                if index < intervals:
                    time.sleep(5)
            before_close = counters()
            ui.close_window(secondary)
            wait_for("the secondary window to close", lambda: ui.find("Arc Project") is None)
            wait_for("the background counters to keep moving after close",
                     lambda: all(current > previous for current, previous in zip(counters(), before_close)))
            if shell_pids(pid) != sessions:
                raise RuntimeError("Closing the window changed the active shell processes")
            counts = [[end - start for start, end in zip(before_input, before_memory)],
                      [end - start for start, end in zip(before_memory, before_close)]]
            if any(count <= 0 for phase in counts for count in phase):
                raise RuntimeError("A background shell did not produce output during a measured phase")
            return {
                "echo": summarize(echo),
                "pane_switch": summarize(switches),
                "memory": memory,
                "lines_per_background_shell_during_input": counts[0],
                "lines_per_background_shell_during_memory_sampling": counts[1],
                "post_close_arc_rss_mib": rss_mib(pid),
                "sessions_survived_close": True,
            }


def summarize(samples):
    return {"samples_ms": samples, "median_ms": statistics.median(samples),
            "p95_ms": sorted(samples)[math.ceil(0.95 * len(samples)) - 1]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("--isolated", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--trials", type=int, default=25)
    parser.add_argument("--memory-intervals", type=int, default=12)
    args = parser.parse_args()
    if args.trials < 1 or args.memory_intervals < 1:
        parser.error("Both measurement counts must be positive")
    package = args.package.resolve(strict=True)
    if not args.isolated:
        return subprocess.run(
            ["xvfb-run", "-a", "-s", "-screen 0 1280x800x24 -nolisten tcp",
             sys.executable, Path(__file__).resolve(), "--isolated",
             "--trials", str(args.trials), "--memory-intervals", str(args.memory_intervals), package],
        ).returncode
    with package.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    print(json.dumps({
        "package": package.name,
        "package_sha256": digest,
        "host": platform.platform(),
        "host_memory_mib": round(os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE") / 2**20),
        "logical_cpu_affinity": sorted(os.sched_getaffinity(0)),
        "display": "X11",
        "software_rendering_requested": True,
        **measure(package, args.trials, args.memory_intervals),
    }, indent=2))


if __name__ == "__main__":
    sys.exit(main())
