# Preliminary Linux preview performance

Measured the optimized `arc-preview_0.1.0_amd64.deb` built from `81afe09` with Rust 1.100.1. The package SHA-256 was `a04d5f36f426a457d87848852582cef0be6dbfe3b138c637425dd7ddd1e616a6`.

The host ran Ubuntu 26.04.1 LTS, Linux 7.3.0-4-t2-resolute, on an Intel Core i5-1038NG7 with approximately 15 GiB of RAM. Arc, the driver, and Xvfb shared a 4 GiB cgroup memory limit and CPU affinity to logical CPUs 0 and 1 on separate physical cores. The display used 1280 × 800 Xvfb with Mesa software rendering. Arc opened at 1080 × 700.

| Workload | Measurement | Result |
| --- | --- | --- |
| Fresh Arc process | Ten launches with separate empty application-data directories. Measured from process spawn until the Arc window was mapped, its canvas pixel was painted, and the workspace database existed. Filesystem caches were warm. | 80.7 ms median, 76.3–92.2 ms range |
| Idle Arc window | Read application RSS from `/proc/<pid>/smaps_rollup` one second after the startup observation. The shell and assistant processes were closed. Xvfb RSS is excluded. | 115.5 MiB median, 115.2–115.6 MiB range |
| Local terminal echo | Used XTest to type one letter in a single local shell. Polled its terminal region for the changed pixels and removed the letter before the next sample. Used the nearest rank for the 95th percentile of 25 samples. | 23.7 ms p95 |

These are preliminary observations. The first-release gates still require the reference machine, a ready project window, concurrent output and pane switching, the four-session sustained-output scenario, and equivalent evidence on Windows and macOS. See [the desktop performance requirements](contexto.md#desktop-performance-requirements).

## Startup with an attached project

The optimized package for [PR #49](https://github.com/WilliamAndreu/arc/pull/49), from the tree at `fe16175`, had SHA-256 `d5eedc03e96c2a56dd3d45398010d176d3c6e3156f9f5c7acb6004e26ee55d0b`. The host, Rust toolchain, two-core affinity, 4 GiB cgroup limit, and software-rendered Xvfb display matched the baseline above. Swap was disabled for the measurement cgroup.

The packaged workspace check attached a disposable Git repository, reviewed a tracked file against its committed version, and saved an edit. Each timed launch started a new Arc process with a fresh copy of the resulting workspace database. The driver measured from process spawn until the window displayed the attached repository's branch and Git status, using an X11 pixel comparison with a settled reference frame. Filesystem caches were warm. The median of ten starts was 90.9 ms (88.1–93.1 ms). Arc's idle RSS, sampled one second after the ready frame, was 116.2 MiB (116.0–116.4 MiB). Arc's shell and assistant processes were closed, and the reported RSS excludes Xvfb.

This covers a process restart with a small attached repository on Linux under resource limits. Reference hardware, cold filesystem caches, concurrent workloads, and measurements on Windows and macOS remain pending.
