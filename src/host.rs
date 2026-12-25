//! Lean native desktop window & OpenGL host built directly on `winit` +
//! `glutin` + `egui_glow` + `egui-winit` (`default-features = false`).
//!
//! Replaces `eframe` to avoid linking `image`, `png`, `fdeflate`, `flate2`,
//! `crc32fast`, `arboard`, `webbrowser`, `url`, `idna`, and `icu_*` Unicode
//! tables (~500 KiB dead bloat) while keeping native OS clipboard, HiDPI,
//! IME, viewport commands, graceful close interception, and instant background
//! repaint wakeups across Windows, macOS, and Linux.

use ahash::HashSet;
use egui::{ImmediateViewport, ViewportBuilder, ViewportCommand, ViewportId, ViewportInfo, ViewportOutput};
use egui_winit::winit::{
    self,
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize, PhysicalSize},
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    raw_window_handle::HasWindowHandle,
    window::{Icon, Window, WindowAttributes, WindowId},
};
use glutin::{
    config::ConfigTemplateBuilder,
    context::{ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext, PossiblyCurrentGlContext},
    display::{Display, GetGlDisplay, GlDisplay},
    surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// Shared state of the native secondary windows used by immediate viewports.
/// Held in `Rc<RefCell<...>>` because egui's immediate-viewport renderer is a
/// `'static` callback invoked synchronously from inside `ctx.run`.
#[derive(Default)]
struct ImmediateViewports {
    surfaces: ahash::HashMap<ViewportId, ImmediateViewportSurface>,
    by_window: ahash::HashMap<WindowId, ViewportId>,
    repaint_delays: ahash::HashMap<ViewportId, Duration>,
    /// Set when a secondary viewport's close button was pressed.
    close_requested: ahash::HashSet<ViewportId>,
    /// Set once a close event is consumed so the host immediately runs the
    /// follow-up pass that removes the closed native window from egui's output.
    close_pending_removal: bool,
}

impl ImmediateViewports {
    fn viewport_id_for(&self, window_id: WindowId) -> Option<ViewportId> {
        self.by_window.get(&window_id).copied()
    }

    fn repaint_delay(&self) -> Duration {
        self.repaint_delays.values().copied().min().unwrap_or(Duration::MAX)
    }

    fn remove(&mut self, viewport_id: ViewportId, root: Option<&GlutinSurface>) {
        if !self.surfaces.contains_key(&viewport_id) {
            return;
        }
        rebind_root_context(root);
        if let Some(surface) = self.surfaces.remove(&viewport_id) {
            self.by_window.remove(&surface.window.id());
        }
        self.repaint_delays.remove(&viewport_id);
        self.close_requested.remove(&viewport_id);
    }
}

/// Ensure the shared root GL context is attached to the root surface (and not to
/// a secondary window that is about to be closed or dropped).
fn rebind_root_context(root: Option<&GlutinSurface>) {
    if let Some(root) = root {
        if root.gl_context.is_current() {
            // Never rely on `Surface::is_current` here: on WGL it ignores the
            // current HDC. Re-attaching the root surface explicitly guarantees
            // the context is not still attached to a secondary window on drop.
            let _ = root.gl_context.make_current(&root.gl_surface);
            CURRENT_GL_SURFACE_ID.with(|cell| cell.set(Some(ViewportId::ROOT)));
        }
    }
}

pub trait DesktopApp {
    fn update(&mut self, ctx: &egui::Context);
    fn on_exit(&mut self) {}
}

pub struct WindowConfig {
    pub title: String,
    pub inner_size: [f32; 2],
    pub min_inner_size: [f32; 2],
    pub icon_rgba: Vec<u8>,
    pub icon_width: u32,
    pub icon_height: u32,
    pub clear_color: [f32; 3],
}

#[derive(Debug)]
enum UserEvent {
    Repaint(Duration),
}

struct GlutinSurface {
    window: Window,
    gl_context: PossiblyCurrentContext,
    _gl_display: Display,
    gl_surface: Surface<WindowSurface>,
}

/// A secondary native window created for an egui immediate viewport (e.g. the HUD).
struct ImmediateViewportSurface {
    window: Window,
    egui_winit: egui_winit::State,
    info: ViewportInfo,
    gl_surface: Surface<WindowSurface>,
    visible_shown: bool,
}

impl ImmediateViewportSurface {
    fn create(
        event_loop: &ActiveEventLoop,
        ctx: &egui::Context,
        viewport_id: ViewportId,
        parent_id: ViewportId,
        builder: ViewportBuilder,
        gl_config: &glutin::config::Config,
        max_texture_side: usize,
    ) -> Result<Self, String> {
        // Keep the native window hidden until its first OpenGL frame is painted,
        // avoiding a blank flash and configuring any surface layer before reveal.
        let attrs = egui_winit::create_winit_window_attributes(ctx, event_loop, builder.clone()).with_visible(false);
        let window = glutin_winit::finalize_window(event_loop, attrs, gl_config).map_err(|e| format!("Could not create secondary viewport window: {e}"))?;
        egui_winit::apply_viewport_builder_to_window(ctx, &window, &builder);
        window.set_visible(false);
        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, ctx, &window, true);
        info.parent = Some(parent_id);
        let egui_winit =
            egui_winit::State::new(ctx.clone(), viewport_id, event_loop, Some(window.scale_factor() as f32), event_loop.system_theme(), Some(max_texture_side));
        let (w, h): (u32, u32) = window.inner_size().into();
        let raw = window.window_handle().map_err(|e| format!("Secondary viewport handle unavailable: {e}"))?.as_raw();
        let surf_attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(raw, NonZeroU32::new(w.max(1)).unwrap(), NonZeroU32::new(h.max(1)).unwrap());
        let gl_surface = unsafe { gl_config.display().create_window_surface(gl_config, &surf_attrs) }
            .map_err(|e| format!("Could not create secondary viewport surface: {e}"))?;
        Ok(Self { window, egui_winit, info, gl_surface, visible_shown: false })
    }

    #[cfg(not(target_os = "macos"))]
    fn resize(&self, size: PhysicalSize<u32>, context: &PossiblyCurrentContext) {
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            self.gl_surface.resize(context, w, h);
        }
    }

    fn apply_commands(&mut self, ctx: &egui::Context, commands: &[ViewportCommand]) {
        if commands.is_empty() {
            return;
        }
        let mut actions: HashSet<egui_winit::ActionRequested> = Default::default();
        egui_winit::process_viewport_commands(ctx, &mut self.info, commands.to_vec(), &self.window, &mut actions);
    }
}

/// Render an immediate viewport into its own native window on the UI thread.
/// Called synchronously from inside `ctx.run`, so the active `ActiveEventLoop`
/// is passed in via a thread-local guard and no `RefCell` is held across the
/// user's viewport UI callback.
#[allow(clippy::too_many_arguments)]
fn render_immediate_viewport(
    ctx: &egui::Context,
    gl: &Arc<glow::Context>,
    painter: &mut egui_glow::Painter,
    viewports: &mut ImmediateViewports,
    gl_config: &glutin::config::Config,
    mut immediate: ImmediateViewport<'_>,
) {
    let viewport_id = immediate.ids.this;
    let max_texture_side = MAX_TEXTURE_SIDE.with(|cell| *cell.borrow());
    let created = viewports.surfaces.contains_key(&viewport_id);
    if !created {
        // `event_loop` is only needed for the initial window creation; it is
        // passed through the thread-local guard set by `EventLoopGuard`.
        let event_loop = CURRENT_EVENT_LOOP.with(|cell| *cell.borrow()).and_then(|ptr| unsafe { ptr.as_ref() });
        let Some(event_loop) = event_loop else {
            run_fallback_viewport_pass(ctx, immediate);
            return;
        };
        match ImmediateViewportSurface::create(event_loop, ctx, viewport_id, immediate.ids.parent, immediate.builder.clone(), gl_config, max_texture_side) {
            Ok(surface) => {
                let window_id = surface.window.id();
                viewports.by_window.insert(window_id, viewport_id);
                viewports.surfaces.insert(viewport_id, surface);
            }
            Err(err) => {
                // Consume the callback inside its own viewport pass so egui's
                // `show_viewport_immediate` invariant holds and its `CentralPanel`
                // never paints over the root window, while surfacing the error.
                eprintln!("monitor-hub: {err}");
                run_fallback_viewport_pass(ctx, immediate);
                egui::Window::new("Monitor Hub · HUD").collapsible(false).resizable(false).show(ctx, |ui| {
                    ui.label(format!("Could not create native HUD window:\n{err}"));
                });
                return;
            }
        }
    }

    let mut viewport = viewports.surfaces.remove(&viewport_id).expect("secondary viewport just created");
    // Do not re-apply `inner_size` from `builder` every frame: that would fight
    // user-driven window resizing. Size changes from egui arrive via `ViewportCommand`.
    egui_winit::update_viewport_info(&mut viewport.info, ctx, &viewport.window, false);
    let mut input = viewport.egui_winit.take_egui_input(&viewport.window);
    input.viewports = viewports.surfaces.iter().map(|(id, vp)| (*id, vp.info.clone())).collect();
    input.viewports.insert(viewport_id, viewport.info.clone());
    if viewports.close_requested.remove(&viewport_id) {
        viewports.close_pending_removal = true;
        input.viewports.entry(viewport_id).or_default().events.push(egui::ViewportEvent::Close);
    }
    let egui::FullOutput { platform_output, textures_delta, shapes, pixels_per_point, .. } = ctx.run(input, |ctx| (immediate.viewport_ui_cb)(ctx));
    viewport.info.events.clear();
    for cmd in &platform_output.commands {
        if let egui::OutputCommand::CopyText(text) = cmd {
            clipboard::set_text(text);
        }
    }
    viewport.egui_winit.handle_platform_output(&viewport.window, platform_output);

    let root_context = ROOT_GL_CONTEXT.with(|cell| cell.get());
    let Some(root_context) = (unsafe { root_context.as_ref() }) else {
        // Should never happen: the renderer is only invoked synchronously from
        // `render_frame` while `RootGlContextGuard` holds a valid pointer.
        viewports.surfaces.insert(viewport_id, viewport);
        return;
    };
    let dims: [u32; 2] = viewport.window.inner_size().into();
    let physical_size = viewport.window.inner_size();
    if make_surface_current(root_context, &viewport.gl_surface, viewport_id, physical_size) {
        for (id, delta) in &textures_delta.set {
            painter.set_texture(*id, delta);
        }
        unsafe {
            use glow::HasContext as _;
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        let primitives = ctx.tessellate(shapes, pixels_per_point);
        painter.paint_primitives(dims, pixels_per_point, &primitives);
        for id in &textures_delta.free {
            painter.free_texture(*id);
        }
        // Do not block HUD swaps on vsync: two vsynced swaps per frame on one
        // shared context would halve frame rate. Root restores `Wait(1)` below.
        let _ = viewport.gl_surface.set_swap_interval(root_context, SwapInterval::DontWait);
        let _ = viewport.gl_surface.swap_buffers(root_context);
        if !viewport.visible_shown {
            viewport.window.set_visible(true);
            viewport.visible_shown = true;
        }
    } else {
        // Still upload texture/font deltas into the shared context so glyph
        // changes consumed by this pass are not lost if surface binding failed.
        for (id, delta) in &textures_delta.set {
            painter.set_texture(*id, delta);
        }
        for id in &textures_delta.free {
            painter.free_texture(*id);
        }
    }
    viewports.surfaces.insert(viewport_id, viewport);
}

thread_local! {
    static CURRENT_EVENT_LOOP: RefCell<Option<*const ActiveEventLoop>> = const { RefCell::new(None) };
    static ROOT_PAINTER: RefCell<Option<egui_glow::Painter>> = const { RefCell::new(None) };
    static MAX_TEXTURE_SIDE: RefCell<usize> = const { RefCell::new(2048) };
    static ROOT_GL_CONTEXT: Cell<*const PossiblyCurrentContext> = const { Cell::new(std::ptr::null()) };
    static CURRENT_GL_SURFACE_ID: Cell<Option<ViewportId>> = const { Cell::new(None) };
}

/// Make the shared root GL context current on the given surface.
/// `make_current` takes `&self`, so the same GL context (and texture namespace)
/// is reused across all viewports without swapping contexts.
/// Tracks the active target via `CURRENT_GL_SURFACE_ID` rather than
/// `Surface::is_current`, which on WGL only compares the HGLRC and ignores the
/// current HDC (and would therefore skip switching between two windows).
fn make_surface_current(context: &PossiblyCurrentContext, surface: &Surface<WindowSurface>, surface_id: ViewportId, size: PhysicalSize<u32>) -> bool {
    if context.is_current() && CURRENT_GL_SURFACE_ID.with(|cell| cell.get()) == Some(surface_id) {
        return true;
    }
    if let Err(err) = context.make_current(surface) {
        eprintln!("monitor-hub: could not activate OpenGL surface for viewport: {err}");
        return false;
    }
    CURRENT_GL_SURFACE_ID.with(|cell| cell.set(Some(surface_id)));
    #[cfg(target_os = "macos")]
    {
        // glutin's CGL `make_current` calls `NSOpenGLContext::update()` before
        // `setView(...)`. Re-run `update()` once attached to the target view so
        // CGL picks up this window's drawable size (and never touches the old view).
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            surface.resize(context, w, h);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = size;
    true
}

fn run_fallback_viewport_pass(ctx: &egui::Context, mut immediate: ImmediateViewport<'_>) {
    let viewport_id = immediate.ids.this;
    let mut input = egui::RawInput { viewport_id, ..Default::default() };
    input.viewports.insert(viewport_id, ViewportInfo { parent: Some(immediate.ids.parent), ..Default::default() });
    let _ = ctx.run(input, |ctx| (immediate.viewport_ui_cb)(ctx));
}

/// Temporarily takes ownership of `ROOT_PAINTER` so the `RefCell` is not held
/// borrowed across user viewport callbacks (re-entrancy-safe).
struct RootPainterSlotGuard(Option<egui_glow::Painter>);

impl Drop for RootPainterSlotGuard {
    fn drop(&mut self) {
        if let Some(painter) = self.0.take() {
            ROOT_PAINTER.with(|cell| *cell.borrow_mut() = Some(painter));
        }
    }
}

struct EventLoopGuard;

impl EventLoopGuard {
    fn new(event_loop: &ActiveEventLoop) -> Self {
        CURRENT_EVENT_LOOP.with(|cell| {
            *cell.borrow_mut() = Some(std::ptr::from_ref(event_loop));
        });
        Self
    }
}

impl Drop for EventLoopGuard {
    fn drop(&mut self) {
        CURRENT_EVENT_LOOP.with(|cell| *cell.borrow_mut() = None);
    }
}

/// Exposes the live root GL context to immediate viewports rendered synchronously
/// inside `ctx.run`. Using a scoped pointer avoids `&'static` references into
/// `HostState`/`resumed` locals that move when stored into `self.surface`.
struct RootGlContextGuard(*const PossiblyCurrentContext);

impl RootGlContextGuard {
    fn new(context: &PossiblyCurrentContext) -> Self {
        let prev = ROOT_GL_CONTEXT.with(|cell| cell.replace(std::ptr::from_ref(context)));
        Self(prev)
    }
}

impl Drop for RootGlContextGuard {
    fn drop(&mut self) {
        ROOT_GL_CONTEXT.with(|cell| cell.set(self.0));
    }
}

impl GlutinSurface {
    unsafe fn create(event_loop: &ActiveEventLoop, cfg: &WindowConfig) -> Result<(Self, Arc<glow::Context>, glutin::config::Config), String> {
        let mut attrs = WindowAttributes::default()
            .with_title(&cfg.title)
            .with_resizable(true)
            .with_inner_size(LogicalSize::new(f64::from(cfg.inner_size[0]), f64::from(cfg.inner_size[1])))
            .with_min_inner_size(LogicalSize::new(f64::from(cfg.min_inner_size[0]), f64::from(cfg.min_inner_size[1])))
            .with_visible(false);
        if let Ok(icon) = Icon::from_rgba(cfg.icon_rgba.clone(), cfg.icon_width, cfg.icon_height) {
            attrs = attrs.with_window_icon(Some(icon));
        }

        let template = ConfigTemplateBuilder::new().prefer_hardware_accelerated(None).with_depth_size(0).with_stencil_size(0).with_transparency(false);

        let (mut window, gl_config) = glutin_winit::DisplayBuilder::new()
            .with_window_attributes(Some(attrs.clone()))
            .build(event_loop, template, |mut configs| configs.next().expect("no compatible OpenGL framebuffer configuration found"))
            .map_err(|e| format!("Could not initialize OpenGL display: {e}"))?;

        let gl_display = gl_config.display();
        let raw_handle = window.as_ref().and_then(|w| w.window_handle().ok()).map(|h| h.as_raw());

        let ctx_attrs = ContextAttributesBuilder::new().build(raw_handle);
        let gles_attrs = ContextAttributesBuilder::new().with_context_api(ContextApi::Gles(None)).build(raw_handle);

        let not_current = gl_display
            .create_context(&gl_config, &ctx_attrs)
            .or_else(|_| gl_display.create_context(&gl_config, &gles_attrs))
            .map_err(|e| format!("Could not create OpenGL context: {e}"))?;

        let window = match window.take() {
            Some(w) => w,
            None => glutin_winit::finalize_window(event_loop, attrs, &gl_config).map_err(|e| format!("Could not finalize window: {e}"))?,
        };

        // Center window on primary monitor when monitor geometry is known.
        if let Some(monitor) = window.primary_monitor().or_else(|| window.current_monitor()) {
            let scale = monitor.scale_factor().max(1.0);
            let mon_pos = monitor.position().to_logical::<f64>(scale);
            let mon_size = monitor.size().to_logical::<f64>(scale);
            let x = mon_pos.x + ((mon_size.width - f64::from(cfg.inner_size[0])) * 0.5).max(0.0);
            let y = mon_pos.y + ((mon_size.height - f64::from(cfg.inner_size[1])) * 0.5).max(0.0);
            window.set_outer_position(LogicalPosition::new(x, y));
        }

        let (w, h): (u32, u32) = window.inner_size().into();
        let w = NonZeroU32::new(w.max(1)).unwrap();
        let h = NonZeroU32::new(h.max(1)).unwrap();
        let raw = window.window_handle().map_err(|e| format!("Window handle unavailable: {e}"))?.as_raw();
        let surf_attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(raw, w, h);
        let gl_surface = gl_display.create_window_surface(&gl_config, &surf_attrs).map_err(|e| format!("Could not create OpenGL window surface: {e}"))?;
        let gl_context = not_current.make_current(&gl_surface).map_err(|e| format!("Could not activate OpenGL context: {e}"))?;
        let _ = gl_surface.set_swap_interval(&gl_context, SwapInterval::Wait(NonZeroU32::new(1).unwrap()));

        let gl = Arc::new(glow::Context::from_loader_function(|symbol| {
            let Ok(cstr) = std::ffi::CString::new(symbol) else {
                return std::ptr::null();
            };
            gl_display.get_proc_address(&cstr) as *const _
        }));

        Ok((Self { window, gl_context, _gl_display: gl_display, gl_surface }, gl, gl_config))
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            self.gl_surface.resize(&self.gl_context, w, h);
        }
    }

    fn swap_buffers(&self) {
        let _ = self.gl_surface.swap_buffers(&self.gl_context);
    }
}

struct HostState<A: DesktopApp, F: FnOnce(&egui::Context) -> A> {
    config: WindowConfig,
    proxy: EventLoopProxy<UserEvent>,
    factory: Option<F>,
    app: Option<A>,
    surface: Option<GlutinSurface>,
    gl: Option<Arc<glow::Context>>,
    egui_ctx: Option<egui::Context>,
    egui_winit: Option<egui_winit::State>,
    viewport_info: egui::ViewportInfo,
    immediate_viewports: Rc<RefCell<ImmediateViewports>>,
    repaint_delay: Duration,
    pending_close: bool,
    pending_paste: Option<String>,
    native_modifiers: egui::Modifiers,
    visible_shown: bool,
    startup_error: Option<String>,
}

impl<A: DesktopApp, F: FnOnce(&egui::Context) -> A> HostState<A, F> {
    fn request_redraw(&self) {
        if let Some(surface) = self.surface.as_ref() {
            surface.window.request_redraw();
        }
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(surface), Some(gl), Some(ctx), Some(ew), Some(app)) =
            (self.surface.as_ref(), self.gl.as_ref(), self.egui_ctx.as_ref(), self.egui_winit.as_mut(), self.app.as_mut())
        else {
            return;
        };

        egui_winit::update_viewport_info(&mut self.viewport_info, ctx, &surface.window, false);
        let mut raw_input = ew.take_egui_input(&surface.window);
        // Populate root `ViewportInfo` (inner/outer rect, monitor size, focus, ...)
        // so `ctx.input(|i| i.viewport())` reflects the actual root window.
        self.viewport_info.events.clear();
        raw_input.viewports.insert(ViewportId::ROOT, self.viewport_info.clone());
        {
            let viewports = self.immediate_viewports.borrow();
            for (id, vp) in &viewports.surfaces {
                raw_input.viewports.insert(*id, vp.info.clone());
            }
        }
        if let Some(pasted) = self.pending_paste.take() {
            raw_input.events.push(egui::Event::Paste(pasted));
        }
        let close_requested_this_frame = self.pending_close;
        if close_requested_this_frame {
            self.pending_close = false;
            raw_input.viewports.entry(ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        }

        let _guard = EventLoopGuard::new(event_loop);
        let root_gl_guard = RootGlContextGuard::new(&surface.gl_context);
        let egui::FullOutput { platform_output, textures_delta, shapes, pixels_per_point, viewport_output } = ctx.run(raw_input, |ctx| app.update(ctx));
        drop(root_gl_guard);

        let mut cancel_close = false;
        let mut explicit_close = false;
        let mut actions: HashSet<egui_winit::ActionRequested> = Default::default();
        let close_pending_removal = {
            let mut viewports = self.immediate_viewports.borrow_mut();
            viewports.repaint_delays.clear();
            for (id, ViewportOutput { commands, repaint_delay, .. }) in &viewport_output {
                viewports.repaint_delays.insert(*id, *repaint_delay);
                if *id == ViewportId::ROOT {
                    for cmd in commands {
                        match cmd {
                            ViewportCommand::CancelClose => cancel_close = true,
                            ViewportCommand::Close => explicit_close = true,
                            _ => {}
                        }
                    }
                    egui_winit::process_viewport_commands(ctx, &mut self.viewport_info, commands.clone(), &surface.window, &mut actions);
                } else if let Some(vp) = viewports.surfaces.get_mut(id) {
                    // Nested immediate passes leave `commands` queued until the
                    // outer (root) pass finishes, so apply them here.
                    vp.apply_commands(ctx, commands);
                }
            }
            // Close native windows whose viewport is no longer active.
            let active: HashSet<ViewportId> = viewport_output.keys().copied().collect();
            let closed: Vec<ViewportId> = viewports.surfaces.keys().copied().filter(|id| !active.contains(id)).collect();
            for id in closed {
                viewports.remove(id, self.surface.as_ref());
            }
            std::mem::take(&mut viewports.close_pending_removal)
        };
        self.repaint_delay = self.immediate_viewports.borrow().repaint_delay();
        if close_pending_removal {
            // Ensure the immediate follow-up frame runs right away so the closed
            // native HUD window is removed even when the root window is idle.
            self.repaint_delay = Duration::ZERO;
        }

        // Handle clipboard text copy natively (egui-winit built without arboard/image bloat).
        for cmd in &platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = cmd {
                clipboard::set_text(text);
            }
        }
        ew.handle_platform_output(&surface.window, platform_output);

        if (close_requested_this_frame && !cancel_close) || explicit_close {
            event_loop.exit();
            return;
        }

        // Paint OpenGL frame; make the root surface current again in case an
        // immediate viewport switched the shared GL context during ctx.run.
        let root_painted = if make_surface_current(&surface.gl_context, &surface.gl_surface, ViewportId::ROOT, surface.window.inner_size()) {
            unsafe {
                use glow::HasContext as _;
                let [r, g, b] = self.config.clear_color;
                gl.clear_color(r, g, b, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
            }
            ROOT_PAINTER.with(|cell| {
                let mut painter = cell.borrow_mut();
                if let Some(painter) = painter.as_mut() {
                    for (id, image_delta) in &textures_delta.set {
                        painter.set_texture(*id, image_delta);
                    }
                    let primitives = ctx.tessellate(shapes, pixels_per_point);
                    let dims: [u32; 2] = surface.window.inner_size().into();
                    painter.paint_primitives(dims, pixels_per_point, &primitives);
                    for id in &textures_delta.free {
                        painter.free_texture(*id);
                    }
                }
            });
            let _ = surface.gl_surface.set_swap_interval(&surface.gl_context, SwapInterval::Wait(NonZeroU32::MIN));
            surface.swap_buffers();
            true
        } else {
            false
        };

        if root_painted && !self.visible_shown {
            surface.window.set_visible(true);
            self.visible_shown = true;
        }

        self.schedule_control_flow(event_loop);
    }

    fn schedule_control_flow(&self, event_loop: &ActiveEventLoop) {
        if self.repaint_delay.is_zero() {
            self.request_redraw();
            event_loop.set_control_flow(ControlFlow::Poll);
        } else if let Some(at) = Instant::now().checked_add(self.repaint_delay) {
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

impl<A: DesktopApp, F: FnOnce(&egui::Context) -> A> ApplicationHandler<UserEvent> for HostState<A, F> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.surface.is_some() {
            return;
        }
        match unsafe { GlutinSurface::create(event_loop, &self.config) } {
            Ok((surface, gl, gl_config)) => {
                let painter = match egui_glow::Painter::new(gl.clone(), "", None, true) {
                    Ok(p) => p,
                    Err(e) => {
                        self.startup_error = Some(format!("OpenGL painter init failed: {e}"));
                        event_loop.exit();
                        return;
                    }
                };
                let ctx = egui::Context::default();
                ctx.set_embed_viewports(false);
                let root_gl = gl.clone();
                let root_config = gl_config.clone();
                let max_texture_side = painter.max_texture_side();
                MAX_TEXTURE_SIDE.with(|cell| *cell.borrow_mut() = max_texture_side);
                let render_viewports = self.immediate_viewports.clone();
                // Immediate viewports render synchronously inside `ctx.run`, which
                // exposes `surface.gl_context` via `RootGlContextGuard`.
                egui::Context::set_immediate_viewport_renderer(move |egui_ctx, immediate| {
                    let taken = ROOT_PAINTER.with(|cell| cell.borrow_mut().take());
                    let Some(painter) = taken else {
                        run_fallback_viewport_pass(egui_ctx, immediate);
                        return;
                    };
                    let mut painter_slot = RootPainterSlotGuard(Some(painter));
                    if let Ok(mut viewports) = render_viewports.try_borrow_mut() {
                        if let Some(painter_ref) = painter_slot.0.as_mut() {
                            render_immediate_viewport(egui_ctx, &root_gl, painter_ref, &mut viewports, &root_config, immediate);
                        }
                    } else {
                        // Re-entered from inside a viewport callback: run the
                        // callback in its own pass without re-borrowing state.
                        run_fallback_viewport_pass(egui_ctx, immediate);
                    }
                });
                let proxy = self.proxy.clone();
                ctx.set_request_repaint_callback(move |info| {
                    let _ = proxy.send_event(UserEvent::Repaint(info.delay));
                });
                ROOT_PAINTER.with(|cell| *cell.borrow_mut() = Some(painter));
                let native_ppp = surface.window.scale_factor() as f32;
                let ew = egui_winit::State::new(ctx.clone(), ViewportId::ROOT, event_loop, Some(native_ppp), event_loop.system_theme(), Some(max_texture_side));
                if let Some(factory) = self.factory.take() {
                    self.app = Some(factory(&ctx));
                }
                self.surface = Some(surface);
                self.gl = Some(gl);
                self.egui_ctx = Some(ctx);
                self.egui_winit = Some(ew);
                // Render the initial frame directly while hidden, then reveal the window
                // (on Windows, WM_PAINT / RedrawRequested does not fire for hidden windows).
                self.render_frame(event_loop);
            }
            Err(err) => {
                self.startup_error = Some(err);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        let viewport_id = self.immediate_viewports.borrow().viewport_id_for(window_id);
        if let Some(viewport_id) = viewport_id {
            match &event {
                WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                    // Let the immediate viewport consume the close event on its next
                    // pass so `app.update` can clear `show_widget`; `render_frame`'s
                    // inactive-viewport diff then drops the native window/surface.
                    let mut viewports = self.immediate_viewports.borrow_mut();
                    if viewports.surfaces.contains_key(&viewport_id) {
                        viewports.close_requested.insert(viewport_id);
                        drop(viewports);
                        self.request_redraw();
                    }
                    return;
                }
                WindowEvent::Resized(physical) => {
                    #[cfg(not(target_os = "macos"))]
                    if let (Some(surface), Some(root)) = (self.immediate_viewports.borrow().surfaces.get(&viewport_id), self.surface.as_ref()) {
                        surface.resize(*physical, &root.gl_context);
                    }
                    #[cfg(target_os = "macos")]
                    let _ = physical;
                }
                _ => {}
            }
            let should_redraw = {
                let mut viewports = self.immediate_viewports.borrow_mut();
                if let Some(surface) = viewports.surfaces.get_mut(&viewport_id) {
                    surface.egui_winit.on_window_event(&surface.window, &event).repaint
                } else {
                    false
                }
            };
            if should_redraw {
                self.request_redraw();
            }
            return;
        }

        // Ignore late events (such as `Destroyed`) from secondary windows that
        // have already been removed from `by_window`. Never treat them as root
        // window close/destroy, which would terminate the whole app.
        if self.surface.as_ref().map(|s| s.window.id()) != Some(window_id) {
            return;
        }

        match &event {
            WindowEvent::CloseRequested => {
                self.pending_close = true;
                self.request_redraw();
                return;
            }
            WindowEvent::Destroyed => {
                event_loop.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
                return;
            }
            WindowEvent::Resized(physical) => {
                if let Some(surface) = self.surface.as_ref() {
                    surface.resize(*physical);
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                // Track modifier state from the latest winit event (delivered before
                // `KeyboardInput`) rather than reading `egui_ctx` from the previous
                // rendered frame, which can still report `command=true` right after
                // shortcuts such as Cmd+K and mis-trigger paste on a fast "v" keypress.
                let state = mods.state();
                let super_down = state.super_key();
                let ctrl_down = state.control_key();
                self.native_modifiers = egui::Modifiers {
                    alt: state.alt_key(),
                    ctrl: ctrl_down,
                    shift: state.shift_key(),
                    mac_cmd: super_down,
                    command: if cfg!(target_os = "macos") { super_down } else { ctrl_down },
                };
            }
            WindowEvent::KeyboardInput { event: key_ev, .. } => {
                // Intercept Ctrl+V / Cmd+V for native clipboard paste when egui-winit
                // is compiled without arboard, using live modifier state.
                let pressed = key_ev.state == winit::event::ElementState::Pressed;
                if should_intercept_paste(pressed, self.native_modifiers.command, &key_ev.logical_key) {
                    if let Some(text) = clipboard::get_text() {
                        self.pending_paste = Some(text);
                        self.request_redraw();
                        return;
                    }
                }
            }
            _ => {}
        }

        if let (Some(surface), Some(ew)) = (self.surface.as_ref(), self.egui_winit.as_mut()) {
            let response = ew.on_window_event(&surface.window, &event);
            if response.repaint {
                surface.window.request_redraw();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Repaint(delay) => {
                self.repaint_delay = self.repaint_delay.min(delay);
                if delay.is_zero() {
                    self.request_redraw();
                }
                self.schedule_control_flow(event_loop);
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.repaint_delay.is_zero() {
            self.request_redraw();
        }
        self.schedule_control_flow(event_loop);
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            self.request_redraw();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(app) = self.app.as_mut() {
            app.on_exit();
        }
        if let Some(surface) = self.surface.as_ref() {
            // Attach the shared context to the root surface BEFORE dropping any
            // secondary windows/views and before deleting painter GL resources.
            make_surface_current(&surface.gl_context, &surface.gl_surface, ViewportId::ROOT, surface.window.inner_size());
        }
        *self.immediate_viewports.borrow_mut() = ImmediateViewports::default();
        ROOT_PAINTER.with(|cell| {
            if let Some(mut painter) = cell.borrow_mut().take() {
                painter.destroy();
            }
        });
        if let Some(surface) = self.surface.as_ref() {
            // Dropping a wgpu GLES adapter may bind its own EGL context on this thread.
            // Release the window context after the painter has finished using it.
            let _ = surface.gl_context.make_not_current_in_place();
            CURRENT_GL_SURFACE_ID.with(|cell| cell.set(None));
        }
        drop(self.app.take());
    }
}

fn should_intercept_paste(pressed: bool, command_mod: bool, logical_key: &winit::keyboard::Key) -> bool {
    pressed && command_mod && matches!(logical_key, winit::keyboard::Key::Character(ch) if ch.eq_ignore_ascii_case("v"))
}

pub fn run<A: DesktopApp>(config: WindowConfig, factory: impl FnOnce(&egui::Context) -> A) -> Result<(), String> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().map_err(|e| format!("Could not create window event loop: {e}"))?;
    let proxy = event_loop.create_proxy();
    let mut state = HostState {
        config,
        proxy,
        factory: Some(factory),
        app: None,
        surface: None,
        gl: None,
        egui_ctx: None,
        egui_winit: None,
        viewport_info: Default::default(),
        immediate_viewports: Rc::new(RefCell::new(ImmediateViewports::default())),
        repaint_delay: Duration::MAX,
        pending_close: false,
        pending_paste: None,
        native_modifiers: egui::Modifiers::NONE,
        visible_shown: false,
        startup_error: None,
    };
    event_loop.run_app(&mut state).map_err(|e| format!("Event loop failed: {e}"))?;
    if let Some(err) = state.startup_error {
        return Err(err);
    }
    Ok(())
}

// ============================================================================
// Minimal zero-dependency native OS text clipboard
// ============================================================================
mod clipboard {
    #[cfg(target_os = "windows")]
    pub fn set_text(text: &str) {
        use std::ffi::c_void;
        const CF_UNICODETEXT: u32 = 13;
        const GMEM_MOVEABLE: u32 = 0x0002;

        #[link(name = "user32")]
        extern "system" {
            fn OpenClipboard(hwnd: *mut c_void) -> i32;
            fn EmptyClipboard() -> i32;
            fn SetClipboardData(format: u32, handle: *mut c_void) -> *mut c_void;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
            fn GlobalLock(mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
            fn GlobalFree(mem: *mut c_void) -> *mut c_void;
        }

        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return;
            }
            let _ = EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if !hmem.is_null() {
                let dst = GlobalLock(hmem) as *mut u16;
                if !dst.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                    GlobalUnlock(hmem);
                    if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                        GlobalFree(hmem);
                    }
                } else {
                    GlobalFree(hmem);
                }
            }
            CloseClipboard();
        }
    }

    #[cfg(target_os = "windows")]
    pub fn get_text() -> Option<String> {
        use std::ffi::c_void;
        const CF_UNICODETEXT: u32 = 13;

        #[link(name = "user32")]
        extern "system" {
            fn OpenClipboard(hwnd: *mut c_void) -> i32;
            fn GetClipboardData(format: u32) -> *mut c_void;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalLock(mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
        }

        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let mut out = None;
            let hmem = GetClipboardData(CF_UNICODETEXT);
            if !hmem.is_null() {
                let src = GlobalLock(hmem) as *const u16;
                if !src.is_null() {
                    let mut len = 0usize;
                    while len < 1_048_576 && *src.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(src, len);
                    out = Some(String::from_utf16_lossy(slice));
                    GlobalUnlock(hmem);
                }
            }
            CloseClipboard();
            out
        }
    }

    #[cfg(not(target_os = "windows"))]
    pub fn set_text(text: &str) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        #[cfg(target_os = "macos")]
        const TOOLS: &[(&str, &[&str])] = &[("pbcopy", &[])];
        #[cfg(not(target_os = "macos"))]
        const TOOLS: &[(&str, &[&str])] = &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"]), ("xsel", &["--clipboard", "--input"])];
        for &(bin, args) in TOOLS {
            if let Ok(mut child) = Command::new(bin).args(args).stdin(Stdio::piped()).spawn() {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                if child.wait().is_ok_and(|s| s.success()) {
                    return;
                }
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    pub fn get_text() -> Option<String> {
        #[cfg(target_os = "macos")]
        const TOOLS: &[(&str, &[&str])] = &[("pbpaste", &[])];
        #[cfg(not(target_os = "macos"))]
        const TOOLS: &[(&str, &[&str])] =
            &[("wl-paste", &["--no-newline"]), ("xclip", &["-selection", "clipboard", "-o"]), ("xsel", &["--clipboard", "--output"])];
        for &(bin, args) in TOOLS {
            if let Ok(out) = std::process::Command::new(bin).args(args).output() {
                if out.status.success() {
                    return Some(String::from_utf8_lossy(&out.stdout).into_owned());
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::should_intercept_paste;
    use egui_winit::winit::keyboard::{Key, NamedKey};

    #[test]
    fn paste_intercept_requires_pressed_command_and_v() {
        assert!(should_intercept_paste(true, true, &Key::Character("v".into())));
        assert!(should_intercept_paste(true, true, &Key::Character("V".into())));
        assert!(!should_intercept_paste(true, false, &Key::Character("v".into())));
        assert!(!should_intercept_paste(false, true, &Key::Character("v".into())));
        assert!(!should_intercept_paste(true, true, &Key::Named(NamedKey::Enter)));
    }
}
