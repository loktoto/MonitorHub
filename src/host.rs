//! Lean native desktop window & OpenGL host built directly on `winit` +
//! `glutin` + `egui_glow` + `egui-winit` (`default-features = false`).
//!
//! Replaces `eframe` to avoid linking `image`, `png`, `fdeflate`, `flate2`,
//! `crc32fast`, `arboard`, `webbrowser`, `url`, `idna`, and `icu_*` Unicode
//! tables (~500 KiB dead bloat) while keeping native OS clipboard, HiDPI,
//! IME, viewport commands, graceful close interception, and instant background
//! repaint wakeups across Windows, macOS, and Linux.

use ahash::HashSet;
use egui::{ViewportCommand, ViewportId, ViewportOutput};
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
    context::{
        ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext,
        PossiblyCurrentGlContext,
    },
    display::{Display, GetGlDisplay, GlDisplay},
    surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use std::{
    num::NonZeroU32,
    sync::Arc,
    time::{Duration, Instant},
};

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

impl GlutinSurface {
    unsafe fn create(
        event_loop: &ActiveEventLoop,
        cfg: &WindowConfig,
    ) -> Result<(Self, Arc<glow::Context>), String> {
        let mut attrs = WindowAttributes::default()
            .with_title(&cfg.title)
            .with_resizable(true)
            .with_inner_size(LogicalSize::new(
                f64::from(cfg.inner_size[0]),
                f64::from(cfg.inner_size[1]),
            ))
            .with_min_inner_size(LogicalSize::new(
                f64::from(cfg.min_inner_size[0]),
                f64::from(cfg.min_inner_size[1]),
            ))
            .with_visible(false);
        if let Ok(icon) = Icon::from_rgba(cfg.icon_rgba.clone(), cfg.icon_width, cfg.icon_height) {
            attrs = attrs.with_window_icon(Some(icon));
        }

        let template = ConfigTemplateBuilder::new()
            .prefer_hardware_accelerated(None)
            .with_depth_size(0)
            .with_stencil_size(0)
            .with_transparency(false);

        let (mut window, gl_config) = glutin_winit::DisplayBuilder::new()
            .with_window_attributes(Some(attrs.clone()))
            .build(event_loop, template, |mut configs| {
                configs
                    .next()
                    .expect("no compatible OpenGL framebuffer configuration found")
            })
            .map_err(|e| format!("Could not initialize OpenGL display: {e}"))?;

        let gl_display = gl_config.display();
        let raw_handle = window
            .as_ref()
            .and_then(|w| w.window_handle().ok())
            .map(|h| h.as_raw());

        let ctx_attrs = ContextAttributesBuilder::new().build(raw_handle);
        let gles_attrs = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::Gles(None))
            .build(raw_handle);

        let not_current = gl_display
            .create_context(&gl_config, &ctx_attrs)
            .or_else(|_| gl_display.create_context(&gl_config, &gles_attrs))
            .map_err(|e| format!("Could not create OpenGL context: {e}"))?;

        let window = match window.take() {
            Some(w) => w,
            None => glutin_winit::finalize_window(event_loop, attrs, &gl_config)
                .map_err(|e| format!("Could not finalize window: {e}"))?,
        };

        // Center window on primary monitor when monitor geometry is known.
        if let Some(monitor) = window
            .primary_monitor()
            .or_else(|| window.current_monitor())
        {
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
        let raw = window
            .window_handle()
            .map_err(|e| format!("Window handle unavailable: {e}"))?
            .as_raw();
        let surf_attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(raw, w, h);
        let gl_surface = gl_display
            .create_window_surface(&gl_config, &surf_attrs)
            .map_err(|e| format!("Could not create OpenGL window surface: {e}"))?;
        let gl_context = not_current
            .make_current(&gl_surface)
            .map_err(|e| format!("Could not activate OpenGL context: {e}"))?;
        let _ = gl_surface
            .set_swap_interval(&gl_context, SwapInterval::Wait(NonZeroU32::new(1).unwrap()));

        let gl = Arc::new(glow::Context::from_loader_function(|symbol| {
            let Ok(cstr) = std::ffi::CString::new(symbol) else {
                return std::ptr::null();
            };
            gl_display.get_proc_address(&cstr) as *const _
        }));

        Ok((
            Self {
                window,
                gl_context,
                _gl_display: gl_display,
                gl_surface,
            },
            gl,
        ))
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
    painter: Option<egui_glow::Painter>,
    viewport_info: egui::ViewportInfo,
    repaint_delay: Duration,
    pending_close: bool,
    pending_paste: Option<String>,
    visible_shown: bool,
    startup_error: Option<String>,
}

impl<A: DesktopApp, F: FnOnce(&egui::Context) -> A> HostState<A, F> {
    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(surface), Some(gl), Some(ctx), Some(ew), Some(painter), Some(app)) = (
            self.surface.as_ref(),
            self.gl.as_ref(),
            self.egui_ctx.as_ref(),
            self.egui_winit.as_mut(),
            self.painter.as_mut(),
            self.app.as_mut(),
        ) else {
            return;
        };

        let mut raw_input = ew.take_egui_input(&surface.window);
        if let Some(pasted) = self.pending_paste.take() {
            raw_input.events.push(egui::Event::Paste(pasted));
        }
        let close_requested_this_frame = self.pending_close;
        if close_requested_this_frame {
            self.pending_close = false;
            raw_input
                .viewports
                .entry(ViewportId::ROOT)
                .or_default()
                .events
                .push(egui::ViewportEvent::Close);
        }

        let egui::FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            viewport_output,
        } = ctx.run(raw_input, |ctx| app.update(ctx));

        let mut cancel_close = false;
        let mut explicit_close = false;
        let mut next_delay = Duration::MAX;
        for (
            id,
            ViewportOutput {
                commands,
                repaint_delay,
                ..
            },
        ) in viewport_output
        {
            if id == ViewportId::ROOT {
                next_delay = next_delay.min(repaint_delay);
                for cmd in &commands {
                    match cmd {
                        ViewportCommand::CancelClose => cancel_close = true,
                        ViewportCommand::Close => explicit_close = true,
                        _ => {}
                    }
                }
                let mut actions: HashSet<egui_winit::ActionRequested> = Default::default();
                egui_winit::process_viewport_commands(
                    ctx,
                    &mut self.viewport_info,
                    commands,
                    &surface.window,
                    &mut actions,
                );
            }
        }
        self.repaint_delay = next_delay;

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

        // Paint OpenGL frame
        unsafe {
            use glow::HasContext as _;
            let [r, g, b] = self.config.clear_color;
            gl.clear_color(r, g, b, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        for (id, image_delta) in &textures_delta.set {
            painter.set_texture(*id, image_delta);
        }
        let primitives = ctx.tessellate(shapes, pixels_per_point);
        let dims: [u32; 2] = surface.window.inner_size().into();
        painter.paint_primitives(dims, pixels_per_point, &primitives);
        for id in &textures_delta.free {
            painter.free_texture(*id);
        }
        surface.swap_buffers();

        if !self.visible_shown {
            surface.window.set_visible(true);
            self.visible_shown = true;
        }

        self.schedule_control_flow(event_loop);
    }

    fn schedule_control_flow(&self, event_loop: &ActiveEventLoop) {
        if self.repaint_delay.is_zero() {
            if let Some(surface) = self.surface.as_ref() {
                surface.window.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
        } else if let Some(at) = Instant::now().checked_add(self.repaint_delay) {
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

impl<A: DesktopApp, F: FnOnce(&egui::Context) -> A> ApplicationHandler<UserEvent>
    for HostState<A, F>
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.surface.is_some() {
            return;
        }
        match unsafe { GlutinSurface::create(event_loop, &self.config) } {
            Ok((surface, gl)) => {
                let painter = match egui_glow::Painter::new(gl.clone(), "", None, true) {
                    Ok(p) => p,
                    Err(e) => {
                        self.startup_error = Some(format!("OpenGL painter init failed: {e}"));
                        event_loop.exit();
                        return;
                    }
                };
                let ctx = egui::Context::default();
                let proxy = self.proxy.clone();
                ctx.set_request_repaint_callback(move |info| {
                    let _ = proxy.send_event(UserEvent::Repaint(info.delay));
                });
                let native_ppp = surface.window.scale_factor() as f32;
                let ew = egui_winit::State::new(
                    ctx.clone(),
                    ViewportId::ROOT,
                    event_loop,
                    Some(native_ppp),
                    event_loop.system_theme(),
                    Some(painter.max_texture_side()),
                );
                if let Some(factory) = self.factory.take() {
                    self.app = Some(factory(&ctx));
                }
                self.surface = Some(surface);
                self.gl = Some(gl);
                self.egui_ctx = Some(ctx);
                self.egui_winit = Some(ew);
                self.painter = Some(painter);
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

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match &event {
            WindowEvent::CloseRequested => {
                self.pending_close = true;
                if let Some(surface) = self.surface.as_ref() {
                    surface.window.request_redraw();
                }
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
            WindowEvent::KeyboardInput { event: key_ev, .. }
                if key_ev.state == winit::event::ElementState::Pressed =>
            {
                // Intercept Ctrl+V / Cmd+V for native clipboard paste when egui-winit
                // is compiled without arboard.
                if let winit::keyboard::Key::Character(ref ch) = key_ev.logical_key {
                    if ch.eq_ignore_ascii_case("v") {
                        let paste_mod = self
                            .egui_ctx
                            .as_ref()
                            .is_some_and(|ctx| ctx.input(|i| i.modifiers.command));
                        if paste_mod {
                            if let Some(text) = clipboard::get_text() {
                                self.pending_paste = Some(text);
                                if let Some(surface) = self.surface.as_ref() {
                                    surface.window.request_redraw();
                                }
                                return;
                            }
                        }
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
                    if let Some(surface) = self.surface.as_ref() {
                        surface.window.request_redraw();
                    }
                }
                self.schedule_control_flow(event_loop);
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.repaint_delay.is_zero() {
            if let Some(surface) = self.surface.as_ref() {
                surface.window.request_redraw();
            }
        }
        self.schedule_control_flow(event_loop);
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            if let Some(surface) = self.surface.as_ref() {
                surface.window.request_redraw();
            }
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(app) = self.app.as_mut() {
            app.on_exit();
        }
        if let Some(painter) = self.painter.as_mut() {
            painter.destroy();
        }
        if let Some(surface) = self.surface.as_ref() {
            // Dropping a wgpu GLES adapter may bind its own EGL context on this thread.
            // Release the window context after the painter has finished using it.
            let _ = surface.gl_context.make_not_current_in_place();
        }
        drop(self.app.take());
    }
}

pub fn run<A: DesktopApp>(
    config: WindowConfig,
    factory: impl FnOnce(&egui::Context) -> A,
) -> Result<(), String> {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| format!("Could not create window event loop: {e}"))?;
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
        painter: None,
        viewport_info: Default::default(),
        repaint_delay: Duration::MAX,
        pending_close: false,
        pending_paste: None,
        visible_shown: false,
        startup_error: None,
    };
    event_loop
        .run_app(&mut state)
        .map_err(|e| format!("Event loop failed: {e}"))?;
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

    #[cfg(target_os = "macos")]
    pub fn set_text(text: &str) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        if let Ok(mut child) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    #[cfg(target_os = "macos")]
    pub fn get_text() -> Option<String> {
        let out = std::process::Command::new("pbpaste").output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub fn set_text(text: &str) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        for (bin, args) in [
            ("wl-copy", &[][..]),
            ("xclip", &["-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--input"][..]),
        ] {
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

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub fn get_text() -> Option<String> {
        for (bin, args) in [
            ("wl-paste", &["--no-newline"][..]),
            ("xclip", &["-selection", "clipboard", "-o"][..]),
            ("xsel", &["--clipboard", "--output"][..]),
        ] {
            if let Ok(out) = std::process::Command::new(bin).args(args).output() {
                if out.status.success() {
                    return Some(String::from_utf8_lossy(&out.stdout).into_owned());
                }
            }
        }
        None
    }
}
