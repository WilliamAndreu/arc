# Arc native desktop prototype

This experiment evaluates eframe and egui with a native PTY. The preview uses Direct3D 12 on Windows and Glow on Linux and macOS. The Windows preview can start on systems that provide Direct3D 12 with only legacy OpenGL support.

Run the prototype from a repository directory:

```sh
cargo run --manifest-path /path/to/arc/prototypes/native-desktop/Cargo.toml --locked
```

Open a UTF-8 text file by path, edit it, and inspect the inline diff against the version opened. Save with the button or the platform save shortcut. Start a shell in the repository directory and click its pane to type. Press F6 to leave terminal focus.

The prototype accepts files up to 512 KiB and displays the current VT screen. Dynamic grid sizing, richer VT rendering, Git revision comparisons, and the Home dashboard are separate work.

Cross-platform verification includes an actual shell echo through the PTY and tests for file save and external changes. A toolkit decision also needs a packaged build, manual accessibility checks, and the reference hardware performance tests.
