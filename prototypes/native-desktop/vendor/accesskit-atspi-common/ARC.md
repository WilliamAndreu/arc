# Arc patch for accesskit_atspi_common 0.18.1

Build inputs come from the crates.io distribution, SHA-256 `1e8c61bee90b42a772d39d06a740207dc71a4e780004ace1db8d99fb1baaa954`. The source revision and licenses come from [AccessKit f40dfc0](https://github.com/AccessKit/accesskit/tree/f40dfc01a0c0e76de535969f82fb35e19513737d).

The patch in `src/adapter.rs` unregisters the current tree's interfaces when the adapter is dropped. It uses the same filtered traversal as tree registration. Remove the Cargo patch once the upstream dependency resolves [AccessKit #877](https://github.com/AccessKit/accesskit/issues/877) and Arc's packaged D-Bus cleanup regression passes with that version.
