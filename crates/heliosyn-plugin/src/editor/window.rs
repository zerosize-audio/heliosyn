//! The editor's window, as the host sees it.
//!
//! The window is the one of `nice_plug_egui`, made anew each time the host opens the editor. That one
//! counts egui's zoom as part of the display's scale, so on macOS, where hosts are told logical sizes,
//! it would name the size of the design. Here the host gets the size of the real window, which opens
//! at the size that was saved.

use std::error::Error;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::{LogicalSize, NativeSize, Size};
use nice_plug::editor::{
    Editor, HostMethods, ParentWindowHandle, ResizeHint, SizeConstraints, SpawnedEditor,
};
use nice_plug_egui::baseview::{HandlerError, WindowSize};
use nice_plug_egui::{
    EguiEditorHandle, EguiEditorState, EguiNiceSettings, Frame, NiceEguiApp, RepaintNotifier,
    create_egui_editor,
};

use super::EditorUi;
use crate::scale::{self, DESIGN_SIZE, EditorSize, MAX_SCALE, MIN_SCALE};

const fn logical(scale: f32) -> LogicalSize<f32> {
    LogicalSize::new(DESIGN_SIZE.0 as f32 * scale, DESIGN_SIZE.1 as f32 * scale)
}

const HINT: ResizeHint = ResizeHint {
    preserve_aspect_ratio: true,
    aspect_ratio_width: DESIGN_SIZE.0,
    aspect_ratio_height: DESIGN_SIZE.1,
    size_constraints: SizeConstraints::Logical {
        min_size: Some(logical(MIN_SCALE)),
        max_size: Some(logical(MAX_SCALE)),
    },
    ..ResizeHint::RESIZABLE
};

/// The frames that all editors drew, for `examples/window`.
pub static FRAMES: AtomicU32 = AtomicU32::new(0);

/// The window that is open, or was last.
struct Opened {
    state: Arc<EguiEditorState>,
    size: NativeSize<u32>,
    display: f64,
}

pub struct EditorWindow {
    ui: Arc<Mutex<EditorUi>>,
    size: Arc<EditorSize>,
    opened: Arc<Mutex<Option<Opened>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl EditorWindow {
    pub(super) fn new(ui: EditorUi) -> Self {
        Self {
            size: ui.params.editor_state.clone(),
            ui: Arc::new(Mutex::new(ui)),
            opened: Arc::default(),
        }
    }

    /// The size the next window opens at, on a display with this scale.
    fn next(&self, display: f64) -> Size {
        let (w, h) = scale::opening_size(self.size.size());
        let size = LogicalSize::new(w, h);
        // Until the window is there, egui's state takes the display's scale for 1.
        if cfg!(target_os = "macos") {
            size.into()
        } else {
            size.to_physical::<u32>(display).into()
        }
    }

    /// The scale of the display it was last on. An unknown one counts as 1, and the first frame then
    /// asks for the right size.
    fn display(&self) -> f64 {
        lock(&self.opened).as_ref().map_or(1.0, |o| o.display)
    }
}

impl Editor for EditorWindow {
    type Handle = EguiEditorHandle;

    fn spawn(
        &self,
        parent: Option<ParentWindowHandle>,
        wait_for_parent: bool,
        fallback_scale_factor: Option<f64>,
        gui: GuiContext,
        host: Option<HostMethods>,
    ) -> Result<SpawnedEditor<Self::Handle>, Box<dyn Error>> {
        let state = EguiEditorState::from_size(self.next(self.display()), 1.0);
        let mut settings = EguiNiceSettings::default().with_resize_hint(HINT);
        // egui does its own gamma, and the window does not open where the driver has no sRGB one.
        settings.graphics.gl_config.srgb = false;
        let page = Page {
            ui: self.ui.clone(),
            size: self.size.clone(),
            opened: self.opened.clone(),
            wanted: Some(scale::opening_size(self.size.size())),
            window: None,
        };
        let editor = create_egui_editor(state.clone(), RepaintNotifier::new(), settings, page)
            .ok_or("there is no editor")?;
        let spawned = editor.spawn(parent, wait_for_parent, fallback_scale_factor, gui, host)?;
        let real = spawned.window.size();
        *lock(&self.opened) = Some(Opened {
            state,
            size: native(real),
            display: real.scale_factor,
        });
        Ok(spawned)
    }

    fn size(&self) -> NativeSize<u32> {
        if let Some(opened) = &*lock(&self.opened)
            && opened.state.is_open()
        {
            return opened.size;
        }
        let display = self.display();
        NativeSize::from_size(self.next(display), display)
    }

    fn resize_hint(&self) -> ResizeHint {
        HINT
    }
}

/// In the pixels that hosts on this system count in.
fn native(size: WindowSize) -> NativeSize<u32> {
    NativeSize::from_logical_or_physical(size.logical, size.physical)
}

/// The editor in one window.
struct Page {
    ui: Arc<Mutex<EditorUi>>,
    size: Arc<EditorSize>,
    opened: Arc<Mutex<Option<Opened>>>,
    /// The size to ask for in the first frame, if the window has another.
    wanted: Option<(u32, u32)>,
    window: Option<(egui::Context, GuiContext)>,
}

impl NiceEguiApp for Page {
    fn build(
        &mut self,
        ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), HandlerError> {
        zerosize_ui::install(&ctx, crate::HELIOSYN_SKIN);
        lock(&self.ui).bg3d.reset_gl_context();
        self.window = Some((ctx, gui));
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let Some((_, gui)) = &self.window else { return };
        let real = frame.baseview_window().size().logical;
        let size = (real.width.round() as u32, real.height.round() as u32);
        self.size.opened_at(size, self.wanted.take());
        lock(&self.ui).draw(ui, &gui.param_setter());
        FRAMES.fetch_add(1, Ordering::Relaxed);
    }

    fn resized(&mut self, size: WindowSize) {
        // The scale here has egui's zoom in it.
        let zoom = self
            .window
            .as_ref()
            .map_or(1.0, |(ctx, _)| f64::from(ctx.zoom_factor()));
        let real = WindowSize::from_physical(size.physical, size.scale_factor / zoom);
        if let Some(opened) = &mut *lock(&self.opened) {
            (opened.size, opened.display) = (native(real), real.scale_factor);
        }
    }
}
