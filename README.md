# Arc

Arc is a native Rust desktop workspace for terminals, AI assistants, and code review across repositories. Prometheus is its optional engine for delegated work.

## Run the development preview

Clone the repository, check out `develop`, and install stable Rust and Git. Start Arc from the repository directory.

```sh
cargo run --release --locked --manifest-path prototypes/native-desktop/Cargo.toml
```

Attach local Git repositories to restore them at the next launch. Open a UTF-8 file to edit it and inspect the diff against the opened snapshot. Start a terminal session in the selected repository.

The **Desktop preview artifacts** workflow publishes GitHub Actions downloads named `arc-preview-installer-*`. It builds a Debian package for Linux, a macOS installer package, and a Windows x64 MSI. The workflow expands each installer and verifies the executable payload. Preview packages use development signing where the platform requires it. Distribution signing and packaged desktop smoke tests are first-release requirements.

## Development

Arc targets Windows, Linux, and macOS. The preview uses eframe with native rendering and a platform PTY. The component inventory maps the shadcn/ui and Affect UI references to native workflows.

- [Component inventory](docs/component-inventory.md)
- [Desktop preview notes](prototypes/native-desktop/README.md)
- [Branch and commit workflow](AGENTS.md)

The first release requires packaged desktop smoke tests, performance evidence on modest hardware, and an end-to-end workflow across a persistent workspace, the local Home, and an assistant session.
