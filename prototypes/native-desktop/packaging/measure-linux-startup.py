#!/usr/bin/env python3
"""Measure packaged Arc startup and idle memory under an isolated Linux session bus."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import runpy
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

PACKAGING = Path(__file__).resolve().parent


def rss_mib(pid):
    fields = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    return int(next(line.split()[1] for line in fields if line.startswith("Rss:"))) / 1024


def measure(package, trials):
    packager = runpy.run_path(str(PACKAGING / "package-preview.py"))
    driver = runpy.run_path(str(PACKAGING / "check-accessibility.py"))
    with tempfile.TemporaryDirectory(prefix="arc-startup-") as directory:
        root = Path(directory)
        subprocess.run(["dpkg-deb", "--extract", package, root / "payload"], check=True)
        executable = root / "payload/usr/bin/arc-preview"
        repository = packager["create_workspace_fixture"](root)
        packager["create_workspace_fixture"](root, "companion")
        marker = root / "launch-ready.txt"
        packager["run_workspace_check"](
            executable, repository, marker, "--smoke-launch", "Arc workspace verified",
        )

        for flag in ("IsEnabled", "ScreenReaderEnabled"):
            subprocess.run(
                ["gdbus", "call", "--session", "--dest", "org.a11y.Bus",
                 "--object-path", "/org/a11y/bus", "--method",
                 "org.freedesktop.DBus.Properties.Set", "org.a11y.Status", flag, "<true>"],
                check=True, stdout=subprocess.DEVNULL,
            )

        samples = []
        for trial in range(trials):
            data = root / f"trial-{trial}"
            (data / "arc").mkdir(parents=True)
            shutil.copyfile(marker.with_suffix(".data") / "workspace.db",
                            data / "arc/workspace.db")
            environment = dict(os.environ, XDG_DATA_HOME=str(data),
                               XDG_CONFIG_HOME=str(data / "config"))
            started = time.perf_counter()
            with driver["run_app"](executable, repository, environment) as pid:
                def control(label):
                    app = driver["find_application"](pid)
                    return next((node for node in driver["descendants"](app)
                                 if node.get_name() == label), None)

                def wait_control(label):
                    return driver["wait_for"](label, lambda: control(label))

                def click(node):
                    action = node.get_action_iface()
                    if action is None or not action.do_action(0):
                        raise RuntimeError(f"Could not activate {node.get_name()!r}")

                trust = wait_control("Trust repository")
                home_ms = (time.perf_counter() - started) * 1000
                click(trust)
                click(wait_control("Trust and inspect"))
                click(wait_control("Open project window"))
                wait_control("Close project window")
                project_ms = (time.perf_counter() - started) * 1000
                click(wait_control("Close project window"))
                wait_control("Open project window")
                time.sleep(1)
                samples.append({
                    "home_ready_ms": round(home_ms, 2),
                    "project_window_ready_ms": round(project_ms, 2),
                    "post_close_arc_rss_mib": round(rss_mib(pid), 2),
                })
        return samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("--trials", type=int, default=10)
    parser.add_argument("--isolated-output", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    package = args.package.resolve(strict=True)
    if args.isolated_output is None:
        with tempfile.TemporaryDirectory(prefix="arc-startup-runtime-") as runtime:
            environment = dict(os.environ, XDG_RUNTIME_DIR=runtime, GSETTINGS_BACKEND="memory")
            environment.pop("AT_SPI_BUS_ADDRESS", None)
            wayland = os.environ.get("WAYLAND_DISPLAY")
            if wayland and not Path(wayland).is_absolute():
                environment["WAYLAND_DISPLAY"] = str(Path(os.environ["XDG_RUNTIME_DIR"]) / wayland)
            output = Path(runtime) / "measurements.json"
            result = subprocess.run(
                ["dbus-run-session", "--", sys.executable, Path(__file__).resolve(),
                 "--isolated-output", output, "--trials", str(args.trials), package],
                env=environment, stdout=sys.stderr,
            )
            if result.returncode == 0:
                print(output.read_text(), end="")
            return result.returncode
    with package.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    samples = measure(package, args.trials)
    report = {
        "package": package.name,
        "package_sha256": digest,
        "host": platform.platform(),
        "host_memory_mib": round(os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE") / 2**20),
        "logical_cpu_affinity": sorted(os.sched_getaffinity(0)),
        "display": "Wayland" if os.environ.get("WAYLAND_DISPLAY") else "X11",
        "samples": samples,
        "medians": {key: round(statistics.median(sample[key] for sample in samples), 2) for key in samples[0]},
    }
    args.isolated_output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    sys.exit(main())
