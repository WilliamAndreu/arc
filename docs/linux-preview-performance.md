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

## Concurrent terminal output in one window

Measured the optimized Debian package from the tree at `b239109` using Rust 1.100.1. The package SHA-256 was `fa2de43f00f120f90697343fe6ec3ef23b1608fcccd1f1f48ea42cb20028fae4`.

The host and virtual display matched the startup benchmark. The benchmark driver, Arc, and Xvfb ran in a systemd scope with a 4 GiB memory limit and swap disabled. A `taskset -c 0,1` launch restricted the processes to two logical CPUs on distinct physical cores. The application process reported the expected CPU affinity and cgroup limits.

One Arc window opened four local shells in four disposable repositories under one work item. Three background shells each printed a short line and appended a counter to their fixture every loop, with a 50 ms sleep. The foreground shell remained interactive. The driver injected XTest input and waited for the relevant region to match a captured reference for the expected character or destination pane. Each interaction had 25 trials. The 95th percentile uses the nearest rank.

| Interaction | Median | p95 | Maximum |
| --- | ---: | ---: | ---: |
| Type one character in the foreground shell | 21.1 ms | 29.3 ms | 30.2 ms |
| Alternate between Home and Decisions | 14.4 ms | 18.3 ms | 19.5 ms |

Each background shell produced 80 lines over the latency workload. The file counters count lines produced by the shell. They do not measure terminal painting or PTY buffer consumption.

During the following 60-second run, each background shell produced about 1,100 lines, or about 18 lines per second. RSS was sampled every five seconds from `/proc/<pid>/smaps_rollup`. Across 13 samples, Arc stayed at 118.2 MiB and the four direct shell processes summed to 8.3 MiB at the reported precision. The combined sampled RSS was 126.5 MiB. This sum includes shared pages counted by each process and excludes Xvfb, the driver, and transient `sleep` processes.

Both interactions were below the 50 ms target under this workload. The sustained run describes one window over one minute. The two-window workload, resource release when closing a view, long-duration behavior, and validation on the reference machine remain open.

## Concurrent terminal output with a secondary project window

Measured the optimized Debian package from the tree at `669ee73`. The package SHA-256 was `3cfd2f4a298ebe2f2b578831749fa14ecb84c255b3c76bc680ffebcbb433e938`. The measurement reused the same Linux host, software-rendered Xvfb display, two pinned physical cores, 4 GiB cgroup limit, and disabled swap.

The main and secondary project windows ran in one Arc process with four local shells. Three background shells produced output, including the shell visible in the secondary window. The driver verified that the secondary terminal's pixels changed and that all three background shells' line counters advanced during the latency trials. Each result uses 25 input events and a nearest-rank p95. The measured interactions took place in the main window.

| Interaction | Median | p95 | Maximum |
| --- | ---: | ---: | ---: |
| Type one character in the foreground shell | 32.7 ms | 44.3 ms | 49.4 ms |
| Alternate between Home and Decisions | 23.2 ms | 28.5 ms | 29.4 ms |

Over the following minute, each background shell produced about 1,113 lines. Across 13 RSS samples at five-second intervals, Arc stayed at 120.7 MiB and the four direct shell processes summed to 8.3 MiB. The 129.0 MiB sum includes shared pages counted by each process and excludes the display server, driver, and transient `sleep` processes.

A native close request removed the secondary window and all four shell PIDs remained present. Arc RSS was still 120.7 MiB in the sample 600 ms after closing the window. Resource reclamation beyond window removal, repeated close cycles, and validation on the reference machine remain unmeasured. The secondary project view supports browsing and reviewing in read-only mode, so this run does not cover two editable windows.

## Repeat with the editable secondary project window

The optimized package for [PR #90](https://github.com/WilliamAndreu/arc/pull/90), from the tree at `7272803`, had SHA-256 `feefaffd759340c7626264a26b7fb3a02071225076d822f4592b6e7239c40f0b`. The two-window workload used the same host, two-core affinity, 4 GiB cgroup limit with swap disabled, and software-rendered Xvfb display.

| Interaction | Median | p95 | Maximum |
| --- | ---: | ---: | ---: |
| Type one character in the foreground shell | 22.4 ms | 25.7 ms | 35.3 ms |
| Alternate between Home and Decisions | 14.0 ms | 19.3 ms | 24.7 ms |

All three background shells advanced during the 25 trials per interaction. Over the subsequent minute each background shell produced about 1,135 lines. Across 13 RSS samples at five-second intervals, Arc stayed at 120.9 MiB and the four direct shell processes summed to 8.3 MiB. All four shell PIDs survived a native close of the project window. Arc RSS was still 120.9 MiB 600 ms after closing.

These measurements cover terminal input and pane switching on X11 in a build that supports editing in both windows. Editor typing, Wayland latency, and performance on the physical reference machine remain unmeasured.

## Repeated project window open and close

A separate X11 run reused the same optimized executable and resource limits with one idle shell. The AT-SPI driver opened the project window, started the shell, and closed the window once before sampling the 121.18 MiB baseline. It then opened and closed the window 25 times in the same process. Each reopened window exposed the running session's Stop session control, and the same shell PID survived every close.

Arc RSS increased from 121.18 MiB at baseline to 122.09 MiB after the last close. Samples taken 250 ms after the session control appeared ranged from 121.24 to 122.08 MiB with the window open. Samples taken 350 ms after the window disappeared ranged from 121.24 to 122.09 MiB. This short run measures process RSS and native window lifecycle. Render allocations, X server memory, and whether RSS levels off over a longer run remain open.

Two follow-up runs used zero shells. With the AT-SPI driver, closed-window RSS rose from 121.18 to 121.87 MiB over 25 cycles. With X11 input and native close messages on an isolated display where Arc could not connect to a session bus, closed-window RSS rose from 119.38 to 119.41 MiB over 25 cycles after warm-up. These observations prioritize the accessibility path for further investigation. The runs used different input and close mechanisms, so the difference does not identify a specific retained allocation.

Repeating the X11 input and native close workload with AT-SPI enabled increased closed-window RSS from 121.10 to 121.74 MiB over 25 cycles. No AT-SPI client drove the window in that run. The increase reproduced with the accessibility bridge active and the same input and close mechanisms as the no-bus control.

## Editor input with concurrent terminal output

The Linux preview from [PR #92](https://github.com/WilliamAndreu/arc/pull/92) was compared with the preview that compacts long unchanged runs in the review diff. The Debian package SHA-256 values were `d3d758fb8a5ca830c6a8b233fd434d172bed5a9d395c968dfe918f6b42453556` and `98b39881ca11132940eb145589bf4ecc0f84c268ec6ccb412f5d8d110caae274`.

The application ran under the same Xvfb, software rendering, two-core affinity, and 4 GiB memory limit as the terminal benchmarks. Each case used a fresh process, one visible shell that printed a line every 50 ms, and a synthetic plain-text file of unique, fixed-width lines. XTest inserted a character at the start of the first line and the driver waited for the matching editor and diff pixels. Backspace reset the editor between trials. Each result uses the nearest-rank p95 of 25 insertions.

| File | Baseline editor p95 | Compact diff editor p95 | Compact diff editor and review p95 |
| --- | ---: | ---: | ---: |
| 100 lines, 3.9 KB | 19.9 ms | 19.3 ms | 19.4 ms |
| 5,000 lines, 195 KB | 64.8 ms | 18.1 ms | 18.2 ms |
| 12,500 lines, 487.5 KB | 105.6 ms | 26.5 ms | 26.6 ms |

The shell counter advanced in every case. The largest file is close to the 512 KiB editor limit. The benchmark represents a small edit in a file with long unchanged runs. Large diffs dominated by changed lines and timing with all lines expanded remain unmeasured, as do syntax highlighting, agent output, Wayland latency, and the physical reference machine.

## Editor input with dense disk comparisons

The same X11 driver compared the compact-diff package above against the paged review package, SHA-256 `cdb45d7844c072bfb945fe3aff01381de34646424df153c5d33bc4f04779681b`. After opening each file, the driver changed every other line on disk and selected Compare with disk. The editor kept the opened text. Each comparison used 25 character insertions while the visible shell continued to print.

| File | Compact-only editor p95 | Paged editor p95 |
| --- | ---: | ---: |
| 5,000 lines, 195 KB | 73.5 ms | 39.0 ms |
| 12,500 lines, 487.5 KB | 129.4 ms | 48.4 ms |

Each paged sample was taken on the first page. With all lines displayed, the largest case reached 128.9 ms p95 on the new package. Matching the changed character in the editor verifies visible input. In the largest case the first review page can contain only removed lines, so its pixels cannot verify when the corresponding added line appears on a later page. The measurements use synthetic files and a local shell. Performance on the physical reference machine remains pending.

## Dense comparisons with preserved line alignment

The aligned-diff package, SHA-256 `0e397f45161ec592af38d1a602b5bd112cf8ce5f77b797d7647dfb0172915323`, ran the same paged X11 disk comparison with a continuously writing shell. The p95 from key injection to the expected editor pixels was 24.0 ms for 5,000 lines and 37.3 ms for 12,500 lines. The previous paged package recorded 39.0 ms and 48.4 ms respectively.

The 12,500-line correctness fixture retained all 6,250 unchanged lines between the replacements. The packaged AT-SPI checks also observed an unchanged line between adjacent edits in both windows. The comparison still runs on the UI thread, so these results do not set a bound for highly reordered files or large unsaved buffers.

## Background comparison of reordered lines

The same X11 driver used a 360 KB file with 60,000 short numbered lines. It opened the text and then reversed the order on disk before selecting Compare with disk. A visible shell streamed output throughout 25 character insertions. The sampled editor rectangle excluded the blinking caret. With synchronous calculation, typing latency was 188.9 ms p95. The background-diff package, SHA-256 `1de943110c30698028477bffc51fef8b2ad1e3d87137b4a2158057f6854a70ca`, measured 58.5 ms p95. The synchronous build measured 66.0 ms p95 on the same file with only one edit and no disk comparison.

The timer ends when the edited character is visible. The preview can still be computing at that point. These measurements do not establish an upper latency bound or cover the physical reference machine.

## Repeatable startup probe

The [startup driver](linux-reference-validation.md#startup-and-idle-memory) ran ten fresh Arc processes from the same Debian package, SHA-256 `7703f3ffcbe1444d2c415f3ba4fd3147dce8a331530cd5e88e1eb8c8dde83568`. The trials used Xvfb with software rendering, a 4 GiB cgroup memory limit, swap disabled, and CPU affinity to two logical CPUs on distinct physical cores.

| Measurement | Median |
| --- | ---: |
| Process spawn to the Home trust control | 209 ms |
| Process spawn through trust and opening the project window to its accessible close control | 728 ms |
| Arc RSS one second after closing the secondary window | 121 MiB |

Filesystem caches were warm. The elapsed times include AT-SPI polling and, for the secondary window, scripted trust. A separate nested Weston trial confirmed the driver works on Wayland. Physical-reference and cold-filesystem measurements remain pending.

## Repeatable two-window workload

The [concurrent driver](linux-reference-validation.md#concurrent-sessions) ran the same Debian package as the repeatable startup probe on a private software-rendered Xvfb display. The scope used two logical CPUs on distinct physical cores, a 4 GiB cgroup memory limit, and disabled swap.

Across 25 trials per interaction, p95 was 30.0 ms for terminal echo and 17.7 ms for switching panes. During 13 samples across the following minute, Arc RSS ranged from 120.07 to 120.09 MiB and the combined Arc and four-shell RSS ranged from 128.36 to 128.38 MiB. The three background counters each advanced by at least 1,118 lines. The native project window closed, its shell PID remained present along with the other three sessions, and all background counters continued to advance. This is X11 process-memory and output evidence. Native-compositor performance and renderer resource reclamation remain separate measurements.

## Designated reference host

The development machine is Arc's physical Linux reference. It runs Ubuntu 26.04.1 LTS with Linux 7.3.0-4-t2-resolute, an Intel Core i5-1038NG7, and approximately 15 GiB of RAM. The native run retained the normal desktop and all eight logical CPUs. The constrained run uses two logical CPUs on distinct physical cores, a 4 GiB process limit, and disabled swap.

The preview rebuilt from `7add05e` had SHA-256 `cf672592ae66bad10b534d55937234fe6f3020eb5605a18f7395b8635ee9d90f`. Ten fresh processes on the host's Wayland desktop with warm filesystem caches produced these results.

| Measurement | Median | Range |
| --- | ---: | ---: |
| Home trust control | 107.2 ms | 106.3–117.5 ms |
| Secondary project window close control, including scripted trust and opening | 544.3 ms | 519.1–682.5 ms |
| Arc RSS one second after closing the secondary window | 91.9 MiB | 91.8–92.1 MiB |

These measurements establish a baseline on the designated machine before commercial UI and UX work. Cold-filesystem startup and verification of the final design build remain pending.

The same preview ran the complete four-shell workload on the reference host in the constrained Xvfb configuration. The 25 typing samples gave a 25.6 ms p95, and the 25 pane switches gave a 17.4 ms p95. Across 13 memory samples in one minute, Arc RSS stayed near 120.1 MiB and combined Arc and four-shell RSS stayed near 128.3 MiB. Each background shell produced 1,123 lines. The secondary window closed while all four shells survived and the background counters kept advancing. These results cover the Xvfb workload on the reference host. Native Wayland concurrent latency and renderer reclamation are still unmeasured.
