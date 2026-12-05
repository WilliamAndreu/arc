# Arc patch for eframe 0.34.3

This directory contains the build inputs from the crates.io distribution of eframe 0.34.3, SHA-256 `f98fe83b2589105b69dd25ca1e0fa2135a6e864d502fd8e08978f937e128cfef`. Its source revision is [65cb282](https://github.com/emilk/egui/tree/65cb282a198d2dd72b6ca2346cc73eba45b7a830/crates/eframe). The upstream MIT and Apache 2.0 licenses are included.

Arc's functional patch is in `src/native/glow_integration.rs`. The upstream icon bytes are stored in a Rust include file for text transport and decode to the same PNG. On Linux, it retains the native event-loop proxy and registers AccessKit when a secondary native window initializes its input bridge. The root window keeps its upstream registration path. On Wayland, the Glow backend uses nonblocking EGL swaps and winit frame callbacks. It skips frame callbacks on the root while a secondary window is open so an immediate viewport can still drive root UI updates when the root surface is covered.

Remove the Cargo patch once an upstream release passes Arc's secondary AT-SPI and covered-window checks.
