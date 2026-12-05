#!/usr/bin/env python3
"""Build and check an installable Arc preview on the current desktop platform."""

import argparse
from contextlib import contextmanager
import filecmp
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib


PACKAGE_DIR = Path(__file__).resolve().parent
PACKAGE_ID = "dev.arc.preview"
APP_NAME = "Arc Preview"


def run(*arguments):
    subprocess.run(arguments, check=True)


def check_payload(binary, extracted):
    matches = list(extracted.rglob(binary.name))
    if len(matches) != 1 or not filecmp.cmp(binary, matches[0], shallow=False):
        raise RuntimeError(f"Package payload differs from {binary.name}")
    return matches[0]


def package_linux(binary, version, output, temporary):
    arch = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
    versions = subprocess.check_output(["readelf", "--version-info", binary], text=True)
    glibc = max(tuple(map(int, match.split("."))) for match in re.findall(r"GLIBC_([0-9.]+)", versions))
    minimum_glibc = ".".join(map(str, glibc))
    root = temporary / "deb-root"
    control = root / "DEBIAN" / "control"
    control.parent.mkdir(parents=True)
    control.write_text(
        f"Package: arc-preview\nVersion: {version}\nArchitecture: {arch}\n"
        "Maintainer: Arc Contributors\nSection: devel\nPriority: optional\n"
        f"Depends: libc6 (>= {minimum_glibc}), libgcc-s1, libegl1, libgl1, "
        "libwayland-client0, libwayland-cursor0, libx11-6, libx11-xcb1, libxcb1, "
        "libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libxrandr2\n"
        "Recommends: git\n"
        "Description: Arc native desktop workspace preview\n",
        encoding="utf-8",
    )
    install = root / "usr" / "bin" / "arc-preview"
    install.parent.mkdir(parents=True)
    shutil.copyfile(binary, install)
    install.chmod(0o755)
    launcher = root / "usr" / "share" / "applications" / "dev.arc.preview.desktop"
    launcher.parent.mkdir(parents=True)
    launcher.write_text(
        "[Desktop Entry]\nType=Application\nName=Arc Preview\n"
        "Exec=/usr/bin/arc-preview\nIcon=utilities-terminal\nTerminal=false\n"
        "Categories=Development;\n",
        encoding="utf-8",
    )
    package = output / f"arc-preview_{version}_{arch}.deb"
    run("dpkg-deb", "--root-owner-group", "--build", root, package)
    extracted = temporary / "deb-payload"
    run("dpkg-deb", "--extract", package, extracted)
    executable = check_payload(install, extracted)
    if not (extracted / launcher.relative_to(root)).is_file():
        raise RuntimeError("The Debian payload is missing its desktop launcher")
    return package, executable


def package_macos(binary, version, output, temporary):
    bundle = temporary / f"{APP_NAME}.app"
    contents = bundle / "Contents"
    install = contents / "MacOS" / "arc-preview"
    install.parent.mkdir(parents=True)
    shutil.copyfile(binary, install)
    install.chmod(0o755)
    with (contents / "Info.plist").open("wb") as file:
        plistlib.dump(
            {
                "CFBundleExecutable": install.name,
                "CFBundleIdentifier": PACKAGE_ID,
                "CFBundleInfoDictionaryVersion": "6.0",
                "CFBundleName": APP_NAME,
                "CFBundlePackageType": "APPL",
                "CFBundleShortVersionString": version,
                "CFBundleVersion": version,
                "NSHighResolutionCapable": True,
            },
            file,
        )
    run("codesign", "--force", "--sign", "-", bundle)
    run("codesign", "--verify", bundle)
    package = output / f"arc-preview_{version}_{platform.machine()}.pkg"
    run("pkgbuild", "--component", bundle, "--identifier", f"{PACKAGE_ID}.installer",
        "--version", version, "--install-location", "/Applications", package)
    extracted = temporary / "pkg-payload"
    run("pkgutil", "--expand-full", package, extracted)
    return package, check_payload(install, extracted)


def package_windows(binary, version, output, temporary):
    if platform.machine().lower() not in ("amd64", "x86_64"):
        raise RuntimeError("The preview MSI currently targets x64")
    default_wix = Path(os.environ["ProgramFiles(x86)"]) / "WiX Toolset v3.14"
    wix_bin = Path(os.environ.get("WIX", default_wix)) / "bin"
    source = PACKAGE_DIR / "preview.wxs"
    compiled = temporary / "preview.wixobj"
    package = output / f"arc-preview_{version}_x64.msi"
    run(wix_bin / "candle.exe", "-nologo", "-arch", "x64", f"-dVersion={version}",
        f"-dBinary={binary}", "-out", compiled, source)
    run(wix_bin / "light.exe", "-nologo", "-spdb", "-out", package, compiled)
    extracted = temporary / "msi-payload"
    run("msiexec.exe", "/a", package, "/qn", "/norestart", f"TARGETDIR={extracted}")
    return package, check_payload(binary, extracted)


def create_workspace_fixture(temporary, name="workspace"):
    repository = temporary / name
    run("git", "-c", "init.templateDir=", "init", "-q", repository)
    fixture = repository / "workspace.txt"
    fixture.write_bytes(b"packaged workspace baseline\n")
    run("git", "-C", repository, "add", fixture.name)
    hooks = temporary / "empty-hooks"
    hooks.mkdir(exist_ok=True)
    run(
        "git", "-C", repository, "-c", "user.name=Arc preview",
        "-c", "user.email=arc-preview@example.invalid", "-c", "commit.gpgsign=false",
        "-c", f"core.hooksPath={hooks}", "commit", "-qm", "Create workspace fixture",
    )
    fixture.write_bytes(b"packaged workspace working copy\n")
    return repository


def run_workspace_check(executable, repository, marker, mode, expected):
    environment = os.environ.copy()
    if sys.platform == "linux":
        shell_home = marker.parent / "shell-home"
        shell_home.mkdir(exist_ok=True)
        environment.update(SHELL="/bin/sh", HOME=str(shell_home))
        environment.pop("ENV", None)
    result = subprocess.run(
        [executable, mode, marker], cwd=repository, env=environment,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        text=True, errors="replace", timeout=30,
    )
    if result.returncode:
        details = result.stdout.strip()
        raise RuntimeError(
            f"Arc {mode} exited {result.returncode}. {details or 'No diagnostics were emitted.'}"
        )
    if not marker.is_file() or marker.read_text(encoding="utf-8").strip() != expected:
        raise RuntimeError(f"The packaged desktop app did not complete {mode}")


def run_accessibility_check(executable, repository, marker, environment):
    subprocess.run(
        ["dbus-run-session", "--", "/usr/bin/python3",
         PACKAGE_DIR / "check-accessibility.py", executable, repository, marker],
        env=environment, check=True, timeout=60,
    )


def run_wayland_check(executable, repository, marker, environment):
    runtime = marker.parent / "wayland-runtime"
    runtime.mkdir(mode=0o700)
    socket = "wayland-arc-check"
    compositor_environment = dict(environment, XDG_RUNTIME_DIR=str(runtime))
    log = runtime / "weston.log"
    # Kiosk places the second surface over the first. The nested X11 backend
    # supplies a seat so Weston can reactivate the root after the child closes.
    with subprocess.Popen(
        ["weston", "--backend=x11-backend.so", "--shell=kiosk-shell.so",
         "--use-pixman", "--width=1100", "--height=700", f"--socket={socket}",
         "--no-config", "--idle-time=0", f"--log={log}"],
        env=compositor_environment,
    ) as compositor:
        try:
            deadline = time.monotonic() + 8
            while not (runtime / socket).is_socket():
                if compositor.poll() is not None or time.monotonic() >= deadline:
                    details = log.read_text(errors="replace") if log.exists() else ""
                    raise RuntimeError(f"Weston did not start. {details}")
                time.sleep(0.1)
            app_environment = dict(compositor_environment, WAYLAND_DISPLAY=socket)
            app_environment.pop("DISPLAY", None)
            run_accessibility_check(executable, repository, marker, app_environment)
        finally:
            compositor.terminate()
            try:
                compositor.wait(timeout=3)
            except subprocess.TimeoutExpired:
                compositor.kill()


def cleanup_package_directory(directory):
    for attempt in range(6):
        try:
            directory.cleanup()
            return
        except PermissionError as error:
            if sys.platform != "win32" or getattr(error, "winerror", None) != 32 or attempt == 5:
                raise
            time.sleep(2 ** attempt / 4)


@contextmanager
def package_directory():
    directory = tempfile.TemporaryDirectory(prefix="arc-package-")
    try:
        yield Path(directory.name).resolve()
    finally:
        cleanup_package_directory(directory)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--launch-check", action="store_true")
    parser.add_argument("--accessibility-check", action="store_true")
    parser.add_argument("--wayland-check", action="store_true")
    options = parser.parse_args()
    if options.accessibility_check and (sys.platform != "linux" or not options.launch_check):
        parser.error("--accessibility-check requires a Linux --launch-check")
    if options.wayland_check and not options.accessibility_check:
        parser.error("--wayland-check requires --accessibility-check")
    with (PACKAGE_DIR.parent / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["package"]["version"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(f"Unexpected preview package version {version}")
    executable = "arc-native-prototype.exe" if sys.platform == "win32" else "arc-native-prototype"
    binary = (options.binary_dir / executable).resolve(strict=True)
    output = options.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    packager = {
        "linux": package_linux,
        "darwin": package_macos,
        "win32": package_windows,
    }[sys.platform]
    with package_directory() as temporary:
        package, executable = packager(binary, version, output, temporary)
        if options.launch_check:
            marker = temporary / "launch-ready.txt"
            repository = create_workspace_fixture(temporary)
            if sys.platform == "linux":
                create_workspace_fixture(temporary, "companion")
            run_workspace_check(executable, repository, marker, "--smoke-launch", "Arc workspace verified")
            run_workspace_check(executable, repository, marker, "--smoke-recover", "Arc workspace recovered")
            if options.accessibility_check:
                environment = dict(os.environ, GSETTINGS_BACKEND="memory")
                environment.pop("AT_SPI_BUS_ADDRESS", None)
                environment.pop("WAYLAND_DISPLAY", None)
                run_accessibility_check(executable, repository, marker, environment)
                if options.wayland_check:
                    run_wayland_check(executable, repository, marker, environment)
            linux_checks = (
                ", terminal detach and return, and two-repository decision recovery"
                if sys.platform == "linux" else ""
            )
            print(f"Verified the packaged workspace launch, Git review, saved edit, and restart{linux_checks} in {package}")
    print(f"Verified package payload in {package}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        if os.environ.get("GITHUB_ACTIONS") == "true":
            message = str(error)[:1500].replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
            print(f"::error title=Preview packaging and launch::{message}", flush=True)
        raise
