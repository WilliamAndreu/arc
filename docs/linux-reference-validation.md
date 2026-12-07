# Linux reference validation

The Linux development host is the designated physical reference machine. It uses an Intel Core i5-1038NG7 and has approximately 15 GiB of RAM. Use the normal desktop for native session measurements. Use a separate 4 GiB, two-core process scope for comparison with the earlier constrained baseline. Record the package SHA-256, machine model, CPU, RAM, distribution, kernel, display backend, and renderer. Preserve the raw measurements with the release evidence. Record any resource limits or virtual display used for preliminary runs.

## Startup and idle memory

The startup driver requires Python 3.11 or newer, PyGObject with AT-SPI, Git, `dpkg-deb`, `gdbus`, and `dbus-run-session`. Run it in the target desktop session. On Debian-based systems the hosted preview workflow lists the accessibility dependencies.

```sh
/usr/bin/python3 prototypes/native-desktop/packaging/measure-linux-startup.py \
  /absolute/path/to/arc-preview_0.1.0_amd64.deb > arc-startup.json
```

The driver runs on an isolated D-Bus session with a temporary runtime directory and in-memory GSettings. It extracts the installer, seeds a disposable workspace through the packaged launch check, and copies that state for each fresh process. Home readiness ends at the actionable repository trust control. Project-window readiness includes scripted trust and opening the project window, then waits for its accessible close control. Arc RSS is sampled with one window remaining, one second after the secondary window closes. The trial process starts fresh each time, with filesystem caches already warmed by the seed run. A separately recorded cold-filesystem run is needed for the cold-start requirement.

## Concurrent sessions

Run the concurrent driver with Python 3.11 or newer, python-xlib, Git, `dpkg-deb`, `xdotool`, `xvfb-run`, and `xauth`.

```sh
/usr/bin/python3 prototypes/native-desktop/packaging/measure-linux-concurrency.py \
  /absolute/path/to/arc-preview_0.1.0_amd64.deb > arc-concurrency.json
```

The driver starts a private 1280 × 800 Xvfb display and requests Mesa software rendering. It uses the preview layout at its default window sizes, so changed control positions or text scaling may require adjusting the fixture. The report includes raw timings, RSS samples, and line counts. Record the machine and resource limits separately. Keep native-compositor measurements separate from this benchmark.

Use four local shell sessions across two project windows. In three background shells, produce a fixed-size line and increment a fixture counter every 50 ms. Leave one foreground shell ready to echo input. Confirm that the counters advance throughout the latency and memory samples.

| Scenario | Evidence to record |
| --- | --- |
| Foreground typing and pane switching | Record 25 injected keystrokes and 25 pane switches from input to the expected visible pixels. Exclude the blinking caret. Report the nearest-rank p95 for each interaction and compare it with the 50 ms target. |
| Sustained output | Sample Arc and each shell's RSS every five seconds for at least one minute. Report Arc and shell memory separately and the summed RSS, which can count shared pages more than once. Note any additional provider and build processes. |
| Secondary window close | Close the native window and verify that it disappears and the same shell PIDs remain. Verify that session output remains available after closing. Record rendering resource evidence separately from application RSS. |

The current workload history and measured ranges are in [Linux preview performance](linux-preview-performance.md). Package smoke and signing checks are additional release evidence.
