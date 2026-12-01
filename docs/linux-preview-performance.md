# Preliminary Linux preview performance

Measured the optimized `arc-preview_0.1.0_amd64.deb` built from `81afe09` with Rust 1.100.1. The package SHA-256 was `a04d5f36f426a457d87848852582cef0be6dbfe3b138c637425dd7ddd1e616a6`.

The host ran Ubuntu 26.04.1 LTS, Linux 7.3.0-4-t2-resolute, on an Intel Core i5-1038NG7 with approximately 15 GiB of RAM. Arc, the driver, and Xvfb shared a 4 GiB cgroup memory limit and CPU affinity to logical CPUs 0 and 1 on separate physical cores. The display used 1280 × 800 Xvfb with Mesa software rendering. Arc opened at 1080 × 700.

| Workload | Measurement | Result |
| --- | --- | --- |
| Fresh Arc process | Ten launches with separate empty application-data directories. Measured from process spawn until the Arc window was mapped, its canvas pixel was painted, and the workspace database existed. Filesystem caches were warm. | 80.7 ms median, 76.3–92.2 ms range |
| Idle Arc window | Read application RSS from `/proc/<pid>/smaps_rollup` one second after the startup observation. The shell and assistant processes were closed. Xvfb RSS is excluded. | 115.5 MiB median, 115.2–115.6 MiB range |
| Local terminal echo | Used XTest to type one letter in a single local shell. Polled its terminal region for the changed pixels and removed the letter before the next sample. Used the nearest rank for the 95th percentile of 25 samples. | 23.7 ms p95 |

These are preliminary observations. The first-release gates still require the reference machine, a ready project window, concurrent output and pane switching, the four-session sustained-output scenario, and equivalent evidence on Windows and macOS. See [the desktop performance requirements](contexto.md#desktop-performance-requirements).
