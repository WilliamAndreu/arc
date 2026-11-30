# Arc native desktop prototype

This experiment evaluates eframe and egui with the Glow renderer and a native PTY. It opens a native desktop window on Windows, Linux, or macOS.

Run the prototype from a repository directory:

```sh
cargo run --manifest-path /path/to/arc/prototypes/native-desktop/Cargo.toml --locked
```

Open a UTF-8 text file by path, edit it, and inspect the inline diff against the version opened. Save with the button or the platform save shortcut. Start a shell in the repository directory and send a line from the input field.

The prototype accepts files up to 512 KiB and displays the current VT screen. Line input is intended for the early PTY test. Full terminal keyboard handling, dynamic grid sizing, Git revision comparisons, and the Home dashboard are separate work.

Cross-platform verification includes an actual shell echo through the PTY and tests for file save and external changes. A toolkit decision also needs a packaged build, manual accessibility checks, and the reference hardware performance tests.
