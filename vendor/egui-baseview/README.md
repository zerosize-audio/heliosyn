# egui-baseview
![Test](https://github.com/BillyDM/egui-baseview/workflows/Rust/badge.svg)
[![License](https://img.shields.io/crates/l/egui-baseview.svg)](https://github.com/BillyDM/egui-baseview/blob/main/LICENSE)

A [`baseview`](https://github.com/RustAudio/baseview) backend for [`egui`](https://github.com/emilk/egui).

<div align="center">
    <img src="screenshot.png">
</div>

## Audio Plugins

This backend is officially supported by [`nih-plug`](https://github.com/robbert-vdh/nih-plug). The nih-plug example plugin can be found [here](https://github.com/robbert-vdh/nih-plug/tree/master/plugins/examples/gain_gui_egui).

There is also an (outdated) vst2 example plugin [here](https://github.com/DGriffin91/egui_baseview_test_vst2).

## Prerequisites

### Linux

Install dependencies, e.g.,

```sh
sudo apt-get install libx11-dev libxcursor-dev libxcb-dri2-0-dev libxcb-icccm4-dev libx11-xcb-dev mesa-common-dev libgl1-mesa-dev libglu1-mesa-dev
```


## Vendored copy

This is egui-baseview at commit ec70c3fe, kept in this repository with changes for the
Bluebox editor: egui's zoom factor is honoured. The screen rectangle and pointer positions
are given to egui in zoomed points, and the frame is drawn at egui's own pixels per point
(native times zoom), so an editor can scale its whole UI to the window through the
zoom factor. Upstream draws at the native pixels per point and ignores the zoom.

A repaint asked for after a delay is counted from the last painted pass. Every frame runs a
pass that asks anew, and upstream starts the delay over each time, so on a display faster than
the delay the repaint never comes and an idle animation stands still.

Port to egui 0.37 (the `wgpu` renderer was not ported and is not built):

- egui learns the modifier keys from `ModifiersChanged` events, which the window now sends.
  It forgets them when the window loses focus, and so does the window.
- A frame is run with `Context::run_ui`; the update callback takes `&mut egui::Ui`.
- `ViewportCommand::InnerSize` is in zoomed points, as egui counts it, and is scaled by the zoom
  factor before the window is resized.
- A frame with texture changes is painted even if no repaint is due, so that they are not lost.

Resizing is steadied by `zerosize_ui::window::apply_zoom`. For that the window keeps the pointer's
position, unzoomed, when the pointer leaves, so that a button released outside is still reported.
