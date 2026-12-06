# Arc delivery progress

Arc is validating the first Linux release. The daily workspace is usable in the preview package and the commercial UI and UX phase remains ahead.

| Area | Integrated progress | Remaining acceptance |
| --- | --- | --- |
| Rust foundation and native desktop | The Rust workspace model and eframe desktop preview are in use. Linux packages exercise native windows and AT-SPI on X11 and Weston. Windows preview checks continue. | Complete Linux release acceptance before resuming the macOS port and CI. |
| Daily workspace | The package restores repositories and decisions across restarts. Arc supports native terminal sessions, two editable windows, Git review, and comparisons with externally edited files. Large diffs support pagination, improved line alignment, and background calculation. [PR #75](https://github.com/WilliamAndreu/arc/pull/75) · [PR #89](https://github.com/WilliamAndreu/arc/pull/89) · [PR #96](https://github.com/WilliamAndreu/arc/pull/96) | Repeat the end-to-end release workload on the reference machine. |
| Assistant sessions and Home | The Linux package test drives a deterministic Codex fixture through provider selection, repository launch, terminal output, stop, and activity recovery in Home. A separate local X11 check opened and stopped the installed Codex CLI. [PR #97](https://github.com/WilliamAndreu/arc/pull/97) | A signed-in model round trip remains pending. The local check covered CLI startup and shutdown. |
| Integrations and Prometheus | Read-only project integrations and supervised Prometheus workflow components are present in the preview. [Prometheus](prometheus.md) | Track acceptance for the remaining integrations and Prometheus outside the first Linux release gates. |
| Linux distribution and performance | The Debian package passes launch, recovery, and accessibility checks. The local X11 test of 60,000 reordered lines with concurrent shell output measured 58.5 ms p95 to visible editor input after moving large comparisons off the UI thread. [Performance evidence](linux-preview-performance.md) | Add and verify distribution signing. Repeat the required performance scenarios on the physical reference machine. |
| Commercial UI and UX | The design direction and component inventory are documented. [Desktop design direction](desktop-design-direction.md) · [Component inventory](component-inventory.md) | Implement and verify the final native navigation, component system, accessibility, and motion. |

The next technical delivery item is Linux distribution signing. First-run onboarding and local account setup, Docker container and localhost port visibility, and suites that coordinate related repositories and their agents remain later product work.
