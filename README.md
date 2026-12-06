# Arc

Arc is a native Rust desktop workspace for terminals, AI assistants, and code review across repositories. Prometheus is its optional engine for delegated work.

## Run the development preview

Clone the repository, check out `develop`, and install stable Rust and Git. Start Arc from the repository directory.

```sh
cargo run --release --locked --manifest-path prototypes/native-desktop/Cargo.toml
```

Attach local Git repositories to restore them at the next launch. Open a UTF-8 file to edit it and inspect the diff against the opened snapshot. Start a terminal session in the selected repository.

Arc restores repository associations and decisions separately from Git inspection. Choose **Trust and inspect** for each repository you want Arc to inspect in the current session. Approval applies to the canonical working-tree path and allows Git to use its configured helpers. Approve only repositories whose local Git configuration you trust.

The **Desktop preview artifacts** workflow publishes GitHub Actions downloads named `arc-preview-installer-*`. It currently builds a Debian package for Linux and a Windows x64 MSI. The macOS packaging code is retained for the later port, when macOS CI will be re-enabled. The workflow expands each installer and verifies the executable payload. Preview packages use development signing where the platform requires it. Distribution signing and packaged desktop smoke tests are first-release requirements. See [Linux distribution signing](docs/linux-distribution-signing.md) for the Debian package procedure.

## Development

Arc targets Windows, Linux, and macOS. The preview uses eframe with native rendering and a platform PTY. The component inventory maps the shadcn/ui and Affect UI references to native workflows.

- [Component inventory](docs/component-inventory.md)
- [Desktop preview notes](prototypes/native-desktop/README.md)
- [Branch and commit workflow](AGENTS.md)

Linux is the validation platform for the first product release. It requires packaged desktop smoke tests, performance evidence on modest hardware, and an end-to-end workflow across a persistent workspace, the local Home, and an assistant session. macOS porting and acceptance follow after the Linux product is complete.
