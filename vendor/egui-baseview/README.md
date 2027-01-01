# egui-baseview

[![Documentation](https://docs.rs/egui-baseview/badge.svg)](https://docs.rs/egui-baseview)
[![Crates.io](https://img.shields.io/crates/v/egui-baseview.svg)](https://crates.io/crates/egui-baseview)
[![License](https://img.shields.io/crates/l/egui-baseview.svg)](https://codeberg.org/RustAudio/iced_baseview/src/branch/main/LICENSE-APACHE)

A [baseview](https://github.com/RustAudio/baseview) backend for [egui](https://github.com/emilk/egui)

This is used by the [nice-plug](https://codeberg.org/RustAudio/nice-plug) framework, but it can also be used in your own custom audio plugin framework (i.e. with [clack-plugin](https://crates.io/crates/clack-plugin)).

## Prerequisites

### Linux

Install dependencies, e.g.,

```sh
sudo apt-get install libx11-dev libxcursor-dev libxcb-dri2-0-dev libxcb-icccm4-dev libx11-xcb-dev mesa-common-dev libgl1-mesa-dev libglu1-mesa-dev
```

## Local patch

This is egui-baseview 0.9.0 from crates.io, without its examples, and with these changes:

- **A host that dispatches messages inside a frame.** A host that is told of a parameter change while
  the editor draws may dispatch the editor's own window messages before it returns, and so does a
  file dialog opened there. The app was borrowed then, so the second borrow panicked and ended the
  host. Such an event or resize now waits until the app is free, and a frame in a frame is skipped
  (`src/reentry.rs`).
- **When the next frame comes.** Only the earliest repaint that the last frame asked for counts, and
  the window's timer looks for it. Before, the requests of all frames added up, so an idle animation
  ran at the display's full rate once the mouse had moved, and on macOS a request for the next frame
  at once was lost (`src/repaint.rs`).
- A change of the zoom asks the window for the size it has, in whole points. On a display with a
  scale such as 150% that can be a pixel off, and the window moved against a host that resized it.
  A difference of less than a point is now left alone (`src/window.rs`).
- A button released outside the window is reported, the modifier keys are forgotten with the focus,
  and a window that cannot take the focus no longer panics (`src/window.rs`).
