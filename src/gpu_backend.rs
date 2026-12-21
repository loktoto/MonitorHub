//! Platform-native graphics adapter discovery and verified compute stress backend.
//!
//! - **Windows**: Native DXGI 1.1 (`dxgi.dll`) + Direct3D 11 Compute (`d3d11.dll`,
//!   `d3dcompiler_47.dll`) via dynamic loading. Eliminates heavy cross-API
//!   shader translation crates on Windows while keeping exact DXGI LUID/VRAM
//!   attribution and deterministic GPU compute verification.
//! - **macOS / Linux / other**: Uses `wgpu` (Metal on macOS, Vulkan/GL on Linux).

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct AdapterLimits {
    pub max_texture_dimension_2d: u32,
    pub max_compute_workgroup_size_x: u32,
    pub max_compute_workgroup_size_y: u32,
    pub max_compute_workgroup_size_z: u32,
    pub max_storage_buffer_binding_size: u64,
    pub optional_features_count: u32,
}

#[derive(Clone, Debug)]
pub struct AdapterInfo {
    pub name: String,
    pub backend: String,
    pub software: bool,
    pub driver: String,
    pub driver_info: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub native_id: Option<u64>,
    pub dedicated_video_memory: Option<u64>,
    pub shared_system_memory: Option<u64>,
}

pub(crate) struct ComputeOutcome {
    pub verified: u64,
    pub detail: String,
    pub mismatch: Option<(usize, u32, u32)>,
    /// Total mismatching dispatches (only exceeds 1 when not stopping on error).
    pub error_count: u64,
}

#[derive(Debug)]
pub(crate) enum ComputeError {
    Failed(String),
    Unavailable(String),
}

pub const fn preferred_backend_label() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "DX11"
    }
    #[cfg(target_os = "macos")]
    {
        "Metal"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "Vulkan"
    }
}

fn reached_deadline(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|d| Instant::now() >= d)
}

fn compute_expected_lcg(words: usize, steps: u32) -> Vec<u32> {
    let mut expected = Vec::with_capacity(words);
    for i in 0..words {
        let mut x = i as u32;
        for _ in 0..steps {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        }
        expected.push(x);
    }
    expected
}

/// Fixed allocator chunk for the VRAM sweep: pattern buffers of this size are
/// created (all of them, simultaneously) until the requested sweep total is
/// covered, then each is rewritten and read back once per sweep.
pub(crate) const VRAM_CHUNK_BYTES: u64 = 64 * 1024 * 1024;

/// One LCG step applied to a word's global index (the sweep shader's pattern).
fn vram_expected(global_index: u64) -> u32 {
    (global_index as u32).wrapping_mul(1664525).wrapping_add(1013904223)
}

/// Render-test frame size (square RGBA8 target verified pixel-for-pixel).
pub(crate) const RENDER_W: u32 = 1024;
pub(crate) const RENDER_H: u32 = 1024;

/// Expected RGBA8 pixel (packed little-endian word) for the render test's
/// integer hash at (`x`, `y`) after `steps` LCG iterations. The HLSL/WGSL
/// pixel shaders implement the identical u32 arithmetic, so the CPU can
/// verify every rendered pixel exactly.
/// Records one mismatching round: bumps the error count and keeps the
/// first mismatch for reporting.
fn note_mismatch(error_count: &mut u64, first: &mut Option<(usize, u32, u32)>, found: (usize, u32, u32)) {
    *error_count += 1;
    if first.is_none() {
        *first = Some(found);
    }
}

fn render_expected(x: u32, y: u32, steps: u32) -> u32 {
    let mut h = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263));
    for _ in 0..steps {
        h = h.wrapping_mul(1664525).wrapping_add(1013904223);
    }
    h ^= h >> 16;
    ((h >> 24) & 0xff) | (((h >> 16) & 0xff) << 8) | (((h >> 8) & 0xff) << 16) | (0xff << 24)
}

/// Adaptive pixel-loop counts cycled by the render test (rounds 0-29 low,
/// then rising complexity and transient spikes).
const RENDER_STEP_LEVELS: [u32; 4] = [8, 64, 256, 1024];

/// Adaptive-load dispatch plan for one round: (workgroups, repeats). The
/// load cycles full -> quarter -> half -> triple-dispatch transient.
fn adaptive_plan(rounds: u64, full_groups: u32) -> (u32, u32) {
    match (rounds / 600) % 4 {
        0 => (full_groups, 1),
        1 => ((full_groups / 4).max(1), 1),
        2 => ((full_groups / 2).max(1), 1),
        _ => (full_groups, 3),
    }
}

/// Largest word count dispatchable in a single wgpu compute dispatch:
/// one dispatch may span at most `max_groups` workgroups of 64 threads and
/// at most `binding_bytes` of storage binding and `max_buffer_bytes` of
/// buffer size. Rounded down to a whole workgroup (64 words). Returns
/// `None` when the reported limits cannot describe even one workgroup —
/// callers must fail as unavailable rather than dispatching or binding
/// beyond the device limits. Metal/Vulkan typically report 65535 groups,
/// so a flat 16 MiB dispatch (65536 groups) is invalid there even though
/// D3D11 accepts it.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn dispatch_chunk_words(max_groups: u32, binding_bytes: u64, max_buffer_bytes: u64) -> Option<usize> {
    let candidate = (u64::from(max_groups) * 64).min(binding_bytes / 4).min(max_buffer_bytes / 4);
    let rounded = candidate / 64 * 64;
    usize::try_from(rounded).ok().filter(|&words| words > 0)
}

/// VRAM-sweep chunk size: the largest power of two at most
/// [`VRAM_CHUNK_BYTES`] that fits the storage-binding cap, the
/// workgroup-width dispatch cap (`max_groups` workgroups of 64 words)
/// and `max_buffer_size`. Returns `None` when those caps cannot describe
/// even one 64-word workgroup (256 bytes) — callers must fail as
/// unavailable rather than creating a buffer beyond a reported cap.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn vram_chunk_bytes(binding_cap: u64, max_groups: u32, max_buffer_size: u64) -> Option<u64> {
    let capped = VRAM_CHUNK_BYTES.min(binding_cap).min(u64::from(max_groups) * 64 * 4).min(max_buffer_size);
    if capped == 0 {
        return None;
    }
    // Round down to a power of two so common totals (256 MiB, 1 GiB, ...)
    // divide evenly into whole chunks instead of overshooting by a
    // partial final chunk.
    let chunk_bytes = 1u64 << (63 - capped.leading_zeros());
    (chunk_bytes >= 256).then_some(chunk_bytes)
}

/// Words of a chunk actually covered by `dispatch_groups` workgroups of
/// 64 threads. Adaptive rounds may dispatch only a prefix of a chunk (or
/// none of it); only that prefix may be copied back and verified.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn dispatched_prefix_words(chunk_len: usize, dispatch_groups: usize) -> usize {
    dispatch_groups.saturating_mul(64).min(chunk_len)
}

/// Rejects compute sizes the 64-thread dispatch cannot cover exactly.
/// Callers supply multiples of 64; anything else would leave an
/// undispatched tail that reads back as stale data. Rejected before any
/// GPU work as a clean failure instead of rounding the dispatch up into
/// out-of-bounds writes.
fn validate_compute_words(words: usize) -> Result<(), ComputeError> {
    if words == 0 {
        return Err(ComputeError::Failed("GPU compute size is zero".into()));
    }
    if !words.is_multiple_of(64) {
        return Err(ComputeError::Failed(format!("GPU compute word count {words} is not a multiple of 64")));
    }
    Ok(())
}

const READBACK_TIMEOUT: Duration = Duration::from_secs(15);

struct VerifiedRun<'a> {
    name: &'a str,
    backend: &'a str,
    words: usize,
    steps: u32,
    intensity_label: &'static str,
    target_dispatches: Option<u64>,
    stop_on_error: bool,
    adaptive: bool,
    cancel: &'a AtomicBool,
    deadline: Option<Instant>,
}

enum RoundResult {
    Verified,
    Mismatch((usize, u32, u32)),
    Cancelled,
}

fn run_verified_compute(
    run: &VerifiedRun<'_>,
    on_progress: &mut dyn FnMut(u64, u64, &str),
    mut round: impl FnMut(u64, &[u32]) -> Result<RoundResult, ComputeError>,
) -> Result<ComputeOutcome, ComputeError> {
    let expected = compute_expected_lcg(run.words, run.steps);
    let mut rounds = 0u64;
    let mut error_count = 0u64;
    let mut first_mismatch: Option<(usize, u32, u32)> = None;
    let mut last_publish = Instant::now();
    while !reached_deadline(run.deadline) && !run.cancel.load(Ordering::Relaxed) && run.target_dispatches.is_none_or(|t| rounds < t) {
        match round(rounds, &expected)? {
            RoundResult::Verified => {
                rounds += 1;
                if last_publish.elapsed() >= Duration::from_millis(200) {
                    last_publish = Instant::now();
                    on_progress(rounds, error_count, run.intensity_label);
                }
            }
            RoundResult::Mismatch((index, want, got)) => {
                error_count += 1;
                if first_mismatch.is_none() {
                    first_mismatch = Some((index, want, got));
                }
                if run.stop_on_error {
                    on_progress(rounds, error_count, run.intensity_label);
                    return Ok(ComputeOutcome {
                        verified: rounds,
                        detail: format!("GPU result mismatch at word {index} after {rounds} verified dispatches"),
                        mismatch: Some((index, want, got)),
                        error_count,
                    });
                }
                rounds += 1;
                on_progress(rounds, error_count, run.intensity_label);
            }
            RoundResult::Cancelled => {
                on_progress(rounds, error_count, run.intensity_label);
                return Ok(ComputeOutcome {
                    verified: rounds,
                    detail: format!("{rounds} verified compute dispatches on {}; pending dispatch was not verified", run.name),
                    mismatch: first_mismatch,
                    error_count,
                });
            }
        }
    }
    on_progress(rounds, error_count, run.intensity_label);
    Ok(ComputeOutcome {
        verified: rounds,
        detail: if error_count > 0 {
            format!("{rounds} verified compute dispatches on {} ({}) with {}; {error_count} mismatch(es) detected", run.name, run.backend, run.intensity_label)
        } else {
            format!("{rounds} verified compute dispatches on {} ({}) with {}; no mismatches detected", run.name, run.backend, run.intensity_label)
        },
        mismatch: first_mismatch,
        error_count,
    })
}

// ============================================================================
// Windows native DXGI + D3D11 Compute backend
// ============================================================================
#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::{c_char, c_void};

    #[derive(Clone, Debug)]
    pub struct AdapterHandle {
        info: AdapterInfo,
        limits: AdapterLimits,
    }

    impl AdapterHandle {
        pub fn info(&self) -> AdapterInfo {
            self.info.clone()
        }

        pub fn limits(&self) -> AdapterLimits {
            self.limits.clone()
        }

        pub fn dxgi_details(&self) -> Option<(u64, u64, u64)> {
            Some((self.info.native_id?, self.info.dedicated_video_memory?, self.info.shared_system_memory?))
        }

        pub fn probe_device(&self) -> Result<(), String> {
            let luid = self.info.native_id.ok_or_else(|| "Adapter LUID unavailable".to_owned())?;
            let dxgi = DxgiLib::load()?;
            let d3d11 = D3d11Lib::load()?;
            let adapter = dxgi.find_adapter_by_luid(luid)?;
            let (_device, _ctx, _fl) = d3d11.create_device(&adapter)?;
            Ok(())
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IDXGI_FACTORY1: Guid = Guid { data1: 0x770a_ae78, data2: 0xf26f, data3: 0x4dba, data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87] };

    const IID_IDXGI_DEVICE: Guid = Guid { data1: 0x54ec_77fa, data2: 0x1377, data3: 0x44e6, data4: [0x8c, 0x32, 0x88, 0xfd, 0x5f, 0x44, 0xc8, 0x4c] };

    const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;
    const DXGI_ERROR_NOT_FOUND: i32 = 0x887A_0002u32 as i32;
    const DXGI_ERROR_WAS_STILL_DRAWING: i32 = 0x887A_000Au32 as i32;

    const D3D_DRIVER_TYPE_UNKNOWN: u32 = 0;
    const D3D_FEATURE_LEVEL_11_0: u32 = 0xb000;
    const D3D_FEATURE_LEVEL_11_1: u32 = 0xb100;
    const D3D11_SDK_VERSION: u32 = 7;

    const D3D11_USAGE_DEFAULT: u32 = 0;
    const D3D11_USAGE_IMMUTABLE: u32 = 1;
    const D3D11_USAGE_STAGING: u32 = 3;
    const D3D11_BIND_CONSTANT_BUFFER: u32 = 0x4;
    const D3D11_BIND_UNORDERED_ACCESS: u32 = 0x80;
    const D3D11_CPU_ACCESS_READ: u32 = 0x20000;
    const D3D11_RESOURCE_MISC_BUFFER_STRUCTURED: u32 = 0x40;
    const D3D11_UAV_DIMENSION_BUFFER: u32 = 1;
    const D3D11_MAP_READ: u32 = 1;
    const D3D11_MAP_FLAG_DO_NOT_WAIT: u32 = 0x100000;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Luid {
        low_part: u32,
        high_part: i32,
    }

    #[repr(C)]
    struct DxgiAdapterDesc1 {
        description: [u16; 128],
        vendor_id: u32,
        device_id: u32,
        sub_sys_id: u32,
        revision: u32,
        dedicated_video_memory: usize,
        dedicated_system_memory: usize,
        shared_system_memory: usize,
        adapter_luid: Luid,
        flags: u32,
    }

    #[repr(C)]
    struct D3d11BufferDesc {
        byte_width: u32,
        usage: u32,
        bind_flags: u32,
        cpu_access_flags: u32,
        misc_flags: u32,
        structure_byte_stride: u32,
    }

    #[repr(C)]
    struct D3d11SubresourceData {
        sys_mem: *const c_void,
        sys_mem_pitch: u32,
        sys_mem_slice_pitch: u32,
    }

    #[repr(C)]
    struct D3d11UavBufferDesc {
        format: u32,
        view_dimension: u32,
        first_element: u32,
        num_elements: u32,
        flags: u32,
    }

    #[repr(C)]
    struct D3d11MappedSubresource {
        data: *mut c_void,
        row_pitch: u32,
        depth_pitch: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
        fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *const c_void;
    }

    struct LibHandle(*mut c_void);

    impl LibHandle {
        fn load(name: &str) -> Result<Self, String> {
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let h = unsafe { LoadLibraryW(wide.as_ptr()) };
            if h.is_null() {
                Err(format!("Could not load {name}"))
            } else {
                Ok(Self(h))
            }
        }

        fn sym(&self, proc_name: &[u8]) -> Result<*const c_void, String> {
            debug_assert!(proc_name.ends_with(&[0]));
            let ptr = unsafe { GetProcAddress(self.0, proc_name.as_ptr() as *const c_char) };
            if ptr.is_null() {
                Err(format!("Missing symbol {}", String::from_utf8_lossy(&proc_name[..proc_name.len().saturating_sub(1)])))
            } else {
                Ok(ptr)
            }
        }
    }

    impl Drop for LibHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { FreeLibrary(self.0) };
            }
        }
    }

    /// Minimal RAII COM interface pointer calling `IUnknown::Release` on drop.
    struct ComPtr(*mut c_void);

    impl ComPtr {
        fn as_ptr(&self) -> *mut c_void {
            self.0
        }

        unsafe fn vtable_fn(&self, index: usize) -> *const c_void {
            let vtbl = *(self.0 as *const *const *const c_void);
            *vtbl.add(index)
        }
    }

    impl Drop for ComPtr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(self.vtable_fn(2));
                    release(self.0);
                }
            }
        }
    }

    type FnCreateDxgiFactory1 = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> i32;
    type FnD3d11CreateDevice =
        unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32, *const u32, u32, u32, *mut *mut c_void, *mut u32, *mut *mut c_void) -> i32;
    type FnD3dCompile = unsafe extern "system" fn(
        *const c_void,
        usize,
        *const c_char,
        *const c_void,
        *const c_void,
        *const c_char,
        *const c_char,
        u32,
        u32,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> i32;

    fn load_fn<T: Copy + Sized>(dll: &str, symbol: &[u8]) -> Result<(LibHandle, T), String> {
        let lib = LibHandle::load(dll)?;
        let sym = lib.sym(symbol)?;
        Ok((lib, unsafe { std::mem::transmute_copy(&sym) }))
    }

    struct DxgiLib {
        _lib: LibHandle,
        create_factory1: FnCreateDxgiFactory1,
    }

    impl DxgiLib {
        fn load() -> Result<Self, String> {
            let (lib, create_factory1) = load_fn("dxgi.dll", b"CreateDXGIFactory1\0")?;
            Ok(Self { _lib: lib, create_factory1 })
        }

        fn create_factory(&self) -> Result<ComPtr, String> {
            let mut factory: *mut c_void = std::ptr::null_mut();
            let hr = unsafe { (self.create_factory1)(&IID_IDXGI_FACTORY1, &mut factory) };
            if hr < 0 || factory.is_null() {
                return Err(format!("CreateDXGIFactory1 failed (HRESULT {hr:#010x})"));
            }
            Ok(ComPtr(factory))
        }

        fn enum_adapters(&self) -> Result<Vec<(ComPtr, DxgiAdapterDesc1)>, String> {
            let factory = self.create_factory()?;
            let mut out = Vec::new();
            let mut index = 0u32;
            loop {
                let mut adapter_ptr: *mut c_void = std::ptr::null_mut();
                let hr = unsafe {
                    let enum_fn: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 = std::mem::transmute(factory.vtable_fn(12));
                    enum_fn(factory.as_ptr(), index, &mut adapter_ptr)
                };
                if hr == DXGI_ERROR_NOT_FOUND {
                    break;
                }
                if hr < 0 || adapter_ptr.is_null() {
                    break;
                }
                let adapter = ComPtr(adapter_ptr);
                let mut desc: DxgiAdapterDesc1 = unsafe { std::mem::zeroed() };
                let hr_desc = unsafe {
                    let get_desc1: extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32 = std::mem::transmute(adapter.vtable_fn(10));
                    get_desc1(adapter.as_ptr(), &mut desc)
                };
                if hr_desc >= 0 {
                    out.push((adapter, desc));
                }
                index = index.saturating_add(1);
                if index >= 32 {
                    break;
                }
            }
            Ok(out)
        }

        fn find_adapter_by_luid(&self, target_luid: u64) -> Result<ComPtr, String> {
            for (adapter, desc) in self.enum_adapters()? {
                if pack_luid(desc.adapter_luid) == target_luid {
                    return Ok(adapter);
                }
            }
            Err("Selected DXGI adapter was not found".into())
        }
    }

    struct D3d11Lib {
        _lib: LibHandle,
        create_device: FnD3d11CreateDevice,
    }

    impl D3d11Lib {
        fn load() -> Result<Self, String> {
            let (lib, create_device) = load_fn("d3d11.dll", b"D3D11CreateDevice\0")?;
            Ok(Self { _lib: lib, create_device })
        }

        fn create_device(&self, adapter: &ComPtr) -> Result<(ComPtr, ComPtr, u32), String> {
            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device: *mut c_void = std::ptr::null_mut();
            let mut ctx: *mut c_void = std::ptr::null_mut();
            let mut fl = 0u32;
            let hr = unsafe {
                (self.create_device)(
                    adapter.as_ptr(),
                    D3D_DRIVER_TYPE_UNKNOWN,
                    std::ptr::null_mut(),
                    0,
                    levels.as_ptr(),
                    levels.len() as u32,
                    D3D11_SDK_VERSION,
                    &mut device,
                    &mut fl,
                    &mut ctx,
                )
            };
            if hr < 0 || device.is_null() || ctx.is_null() {
                return Err(format!("D3D11CreateDevice failed (HRESULT {hr:#010x})"));
            }
            Ok((ComPtr(device), ComPtr(ctx), fl))
        }
    }

    fn pack_luid(luid: Luid) -> u64 {
        (u64::from(luid.high_part as u32) << 32) | u64::from(luid.low_part)
    }

    fn umd_driver_version(adapter: &ComPtr) -> String {
        let mut version: i64 = 0;
        let hr = unsafe {
            let check_fn: extern "system" fn(*mut c_void, *const Guid, *mut i64) -> i32 = std::mem::transmute(adapter.vtable_fn(9));
            check_fn(adapter.as_ptr(), &IID_IDXGI_DEVICE, &mut version)
        };
        if hr < 0 || version == 0 {
            return String::new();
        }
        let v = version as u64;
        let p0 = (v >> 48) & 0xffff;
        let p1 = (v >> 32) & 0xffff;
        let p2 = (v >> 16) & 0xffff;
        let p3 = v & 0xffff;
        format!("{p0}.{p1}.{p2}.{p3}")
    }

    enum MapWait {
        Mapped(D3d11MappedSubresource),
        Cancelled,
    }

    /// Spin-then-sleep wait for a DO_NOT_WAIT staging map: tiny dispatches
    /// finish in tens of microseconds, far quicker than a sleep quantum.
    fn wait_mapped(ctx: &ComPtr, staging: &ComPtr, cancel: &AtomicBool, deadline: Option<Instant>, context: &str) -> Result<MapWait, ComputeError> {
        let map_fn: extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32, *mut D3d11MappedSubresource) -> i32 =
            unsafe { std::mem::transmute(ctx.vtable_fn(14)) };
        let mut mapped = D3d11MappedSubresource { data: std::ptr::null_mut(), row_pitch: 0, depth_pitch: 0 };
        let started = Instant::now();
        let mut spins = 0u32;
        loop {
            let hr = map_fn(ctx.as_ptr(), staging.as_ptr(), 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, &mut mapped);
            if hr >= 0 {
                return Ok(MapWait::Mapped(mapped));
            }
            if hr != DXGI_ERROR_WAS_STILL_DRAWING {
                return Err(ComputeError::Failed(format!("GPU readback failed (HRESULT {hr:#010x}) {context}")));
            }
            if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                return Ok(MapWait::Cancelled);
            }
            if started.elapsed() >= READBACK_TIMEOUT {
                return Err(ComputeError::Failed(format!("GPU readback timed out {context}")));
            }
            if spins < 2_000 {
                std::hint::spin_loop();
                spins += 1;
            } else {
                std::thread::sleep(Duration::from_micros(200));
            }
        }
    }

    fn create_buffer(device: &ComPtr, desc: &D3d11BufferDesc, init: Option<&D3d11SubresourceData>) -> Result<ComPtr, ComputeError> {
        let mut buf_ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let create_fn: extern "system" fn(*mut c_void, *const D3d11BufferDesc, *const D3d11SubresourceData, *mut *mut c_void) -> i32 =
                std::mem::transmute(device.vtable_fn(3));
            create_fn(device.as_ptr(), desc, init.map_or(std::ptr::null(), |d| d as *const _), &mut buf_ptr)
        };
        if hr < 0 || buf_ptr.is_null() {
            Err(ComputeError::Failed(format!("CreateBuffer failed (HRESULT {hr:#010x})")))
        } else {
            Ok(ComPtr(buf_ptr))
        }
    }

    fn bind_compute(ctx: &ComPtr, cs: &ComPtr, cbuf: &ComPtr, uav: &ComPtr) {
        unsafe {
            let cs_set_shader: extern "system" fn(*mut c_void, *mut c_void, *const *mut c_void, u32) = std::mem::transmute(ctx.vtable_fn(69));
            cs_set_shader(ctx.as_ptr(), cs.as_ptr(), std::ptr::null(), 0);
            let cb_arr = [cbuf.as_ptr()];
            let cs_set_cb: extern "system" fn(*mut c_void, u32, u32, *const *mut c_void) = std::mem::transmute(ctx.vtable_fn(71));
            cs_set_cb(ctx.as_ptr(), 0, 1, cb_arr.as_ptr());
            let uav_arr = [uav.as_ptr()];
            let cs_set_uav: extern "system" fn(*mut c_void, u32, u32, *const *mut c_void, *const u32) = std::mem::transmute(ctx.vtable_fn(68));
            cs_set_uav(ctx.as_ptr(), 0, 1, uav_arr.as_ptr(), std::ptr::null());
        }
    }

    fn create_shader(device: &ComPtr, vtable_idx: usize, source: &str, target: &[u8]) -> Result<ComPtr, ComputeError> {
        let bytecode = compile_hlsl(source, target).map_err(ComputeError::Failed)?;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let create: extern "system" fn(*mut c_void, *const c_void, usize, *mut c_void, *mut *mut c_void) -> i32 =
                std::mem::transmute(device.vtable_fn(vtable_idx));
            create(device.as_ptr(), bytecode.as_ptr() as *const c_void, bytecode.len(), std::ptr::null_mut(), &mut ptr)
        };
        if hr < 0 || ptr.is_null() {
            return Err(ComputeError::Failed(format!("CreateShader failed (HRESULT {hr:#010x})")));
        }
        Ok(ComPtr(ptr))
    }

    fn compile_hlsl(source: &str, target: &[u8]) -> Result<Vec<u8>, String> {
        let (_lib, d3d_compile) = load_fn::<FnD3dCompile>("d3dcompiler_47.dll", b"D3DCompile\0")?;
        let mut code_ptr: *mut c_void = std::ptr::null_mut();
        let mut err_ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            d3d_compile(
                source.as_ptr() as *const c_void,
                source.len(),
                c"verified_compute.hlsl".as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                c"main".as_ptr(),
                target.as_ptr() as *const c_char,
                0,
                0,
                &mut code_ptr,
                &mut err_ptr,
            )
        };
        let err_blob = (!err_ptr.is_null()).then_some(ComPtr(err_ptr));
        if hr < 0 || code_ptr.is_null() {
            let msg = err_blob
                .as_ref()
                .map(|b| String::from_utf8_lossy(blob_bytes(b)).trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("HRESULT {hr:#010x}"));
            return Err(format!("HLSL shader compile failed: {msg}"));
        }
        let code_blob = ComPtr(code_ptr);
        Ok(blob_bytes(&code_blob).to_vec())
    }

    fn blob_bytes(blob: &ComPtr) -> &[u8] {
        unsafe {
            let get_ptr: extern "system" fn(*mut c_void) -> *const u8 = std::mem::transmute(blob.vtable_fn(3));
            let get_size: extern "system" fn(*mut c_void) -> usize = std::mem::transmute(blob.vtable_fn(4));
            let ptr = get_ptr(blob.as_ptr());
            let size = get_size(blob.as_ptr());
            if ptr.is_null() || size == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(ptr, size)
            }
        }
    }

    fn utf16_z_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().to_owned()
    }

    pub fn discover_adapters() -> Vec<crate::telemetry::Adapter> {
        let Ok(dxgi) = DxgiLib::load() else {
            return Vec::new();
        };
        let Ok(raw_adapters) = dxgi.enum_adapters() else {
            return Vec::new();
        };
        raw_adapters
            .into_iter()
            .map(|(adapter, desc)| {
                let name = utf16_z_to_string(&desc.description);
                let software = (desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0 || (desc.vendor_id == 0x1414 && desc.device_id == 0x008c);
                let driver_info = umd_driver_version(&adapter);
                let luid = pack_luid(desc.adapter_luid);
                let dedicated = desc.dedicated_video_memory as u64;
                let shared = desc.shared_system_memory as u64;
                let info = AdapterInfo {
                    name: name.clone(),
                    backend: "DX11".into(),
                    software,
                    driver: "Direct3D 11 / DXGI".into(),
                    driver_info: driver_info.clone(),
                    vendor_id: desc.vendor_id,
                    device_id: desc.device_id,
                    native_id: Some(luid),
                    dedicated_video_memory: Some(dedicated),
                    shared_system_memory: Some(shared),
                };
                // Direct3D 11 Feature Level 11_0 guaranteed compute/resource limits.
                let limits = AdapterLimits {
                    max_texture_dimension_2d: 16_384,
                    max_compute_workgroup_size_x: 1024,
                    max_compute_workgroup_size_y: 1024,
                    max_compute_workgroup_size_z: 64,
                    max_storage_buffer_binding_size: 128 * 1024 * 1024,
                    optional_features_count: if software { 0 } else { 11 },
                };
                let handle = AdapterHandle { info, limits };
                crate::telemetry::Adapter {
                    handle,
                    name,
                    backend: "DX11".into(),
                    software,
                    driver: "Direct3D 11 / DXGI".into(),
                    driver_info,
                    vendor_id: desc.vendor_id,
                    device_id: desc.device_id,
                }
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_compute_stress(
        adapter: Option<&AdapterHandle>,
        words: usize,
        steps: u32,
        adaptive: bool,
        intensity_label: &'static str,
        target_dispatches: Option<u64>,
        stop_on_error: bool,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
        on_progress: &mut dyn FnMut(u64, u64, &str),
    ) -> Result<ComputeOutcome, ComputeError> {
        validate_compute_words(words)?;
        let adapter = adapter.ok_or_else(|| ComputeError::Unavailable("No GPU adapter was selected or discovered".into()))?;
        let info = adapter.info();
        if info.software {
            return Err(ComputeError::Unavailable("Only a software adapter was selected; GPU test unavailable".into()));
        }
        let luid = info.native_id.ok_or_else(|| ComputeError::Unavailable("Selected GPU has no DXGI adapter LUID".into()))?;

        let dxgi = DxgiLib::load().map_err(ComputeError::Unavailable)?;
        let d3d11 = D3d11Lib::load().map_err(ComputeError::Unavailable)?;
        let raw_adapter = dxgi.find_adapter_by_luid(luid).map_err(ComputeError::Unavailable)?;
        let (device, ctx, _feature_level) =
            d3d11.create_device(&raw_adapter).map_err(|e| ComputeError::Unavailable(format!("GPU device request failed: {e}")))?;

        const HLSL: &str = r#"
cbuffer Params : register(b0) {
    uint steps;
    uint pad0;
    uint pad1;
    uint pad2;
};
RWStructuredBuffer<uint> output : register(u0);
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint x = id.x;
    [loop]
    for (uint i = 0u; i < steps; i++) {
        x = x * 1664525u + 1013904223u;
    }
    output[id.x] = x;
}
"#;

        // CreateComputeShader (vtable[18])
        let cs = create_shader(&device, 18, HLSL, b"cs_5_0\0")?;

        let byte_width = (words * 4) as u32;
        let output_buf = create_buffer(
            &device,
            &D3d11BufferDesc {
                byte_width,
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_UNORDERED_ACCESS,
                cpu_access_flags: 0,
                misc_flags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED,
                structure_byte_stride: 4,
            },
            None,
        )?;
        let staging_buf = create_buffer(
            &device,
            &D3d11BufferDesc {
                byte_width,
                usage: D3D11_USAGE_STAGING,
                bind_flags: 0,
                cpu_access_flags: D3D11_CPU_ACCESS_READ,
                misc_flags: 0,
                structure_byte_stride: 0,
            },
            None,
        )?;
        let params: [u32; 4] = [steps, 0, 0, 0];
        let cbuf_init = D3d11SubresourceData { sys_mem: params.as_ptr() as *const c_void, sys_mem_pitch: 0, sys_mem_slice_pitch: 0 };
        let const_buf = create_buffer(
            &device,
            &D3d11BufferDesc {
                byte_width: 16,
                usage: D3D11_USAGE_IMMUTABLE,
                bind_flags: D3D11_BIND_CONSTANT_BUFFER,
                cpu_access_flags: 0,
                misc_flags: 0,
                structure_byte_stride: 0,
            },
            Some(&cbuf_init),
        )?;

        // CreateUnorderedAccessView (vtable[8])
        let uav_desc = D3d11UavBufferDesc {
            format: 0, // DXGI_FORMAT_UNKNOWN for structured buffer
            view_dimension: D3D11_UAV_DIMENSION_BUFFER,
            first_element: 0,
            num_elements: words as u32,
            flags: 0,
        };
        let mut uav_ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let create_uav: extern "system" fn(*mut c_void, *mut c_void, *const D3d11UavBufferDesc, *mut *mut c_void) -> i32 =
                std::mem::transmute(device.vtable_fn(8));
            create_uav(device.as_ptr(), output_buf.as_ptr(), &uav_desc, &mut uav_ptr)
        };
        if hr < 0 || uav_ptr.is_null() {
            return Err(ComputeError::Failed(format!("CreateUnorderedAccessView failed (HRESULT {hr:#010x})")));
        }
        let uav = ComPtr(uav_ptr);

        // Bind compute shader, constant buffer, and UAV once.
        bind_compute(&ctx, &cs, &const_buf, &uav);

        let dispatch_fn: extern "system" fn(*mut c_void, u32, u32, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(41)) };
        let copy_fn: extern "system" fn(*mut c_void, *mut c_void, *mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(47)) };
        let flush_fn: extern "system" fn(*mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(111)) };
        let unmap_fn: extern "system" fn(*mut c_void, *mut c_void, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(15)) };

        let groups_x = (words / 64) as u32;
        let run = VerifiedRun {
            name: &info.name,
            backend: &info.backend,
            words,
            steps,
            intensity_label,
            target_dispatches,
            stop_on_error,
            adaptive,
            cancel,
            deadline,
        };
        run_verified_compute(&run, on_progress, |rounds, expected| {
            let (groups, repeats) = if run.adaptive { adaptive_plan(rounds, groups_x) } else { (groups_x, 1) };
            for _ in 0..repeats {
                dispatch_fn(ctx.as_ptr(), groups, 1, 1);
            }
            copy_fn(ctx.as_ptr(), staging_buf.as_ptr(), output_buf.as_ptr());
            flush_fn(ctx.as_ptr());
            let mapped = match wait_mapped(&ctx, &staging_buf, cancel, deadline, &format!("after {rounds} verified dispatches"))? {
                MapWait::Mapped(m) => m,
                MapWait::Cancelled => return Ok(RoundResult::Cancelled),
            };
            let mut mismatch = None;
            if !mapped.data.is_null() {
                let actual = unsafe { std::slice::from_raw_parts(mapped.data as *const u32, words) };
                for (index, (&got, &want)) in actual.iter().zip(expected.iter()).enumerate() {
                    if got != want {
                        mismatch = Some((index, want, got));
                        break;
                    }
                }
            } else {
                unmap_fn(ctx.as_ptr(), staging_buf.as_ptr(), 0);
                return Err(ComputeError::Failed("GPU readback returned a null staging pointer".into()));
            }
            unmap_fn(ctx.as_ptr(), staging_buf.as_ptr(), 0);
            Ok(match mismatch {
                Some(found) => RoundResult::Mismatch(found),
                None => RoundResult::Verified,
            })
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_vram_sweep(
        adapter: Option<&AdapterHandle>,
        total_bytes: u64,
        intensity_label: &'static str,
        target_sweeps: Option<u64>,
        stop_on_error: bool,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
        on_progress: &mut dyn FnMut(u64, u64, &str),
    ) -> Result<ComputeOutcome, ComputeError> {
        let adapter = adapter.ok_or_else(|| ComputeError::Unavailable("No GPU adapter was selected or discovered".into()))?;
        let info = adapter.info();
        if info.software {
            return Err(ComputeError::Unavailable("Only a software adapter was selected; VRAM sweep unavailable".into()));
        }
        let luid = info.native_id.ok_or_else(|| ComputeError::Unavailable("Selected GPU has no DXGI adapter LUID".into()))?;
        if total_bytes == 0 {
            return Err(ComputeError::Failed("VRAM sweep size is zero".into()));
        }

        let dxgi = DxgiLib::load().map_err(ComputeError::Unavailable)?;
        let d3d11 = D3d11Lib::load().map_err(ComputeError::Unavailable)?;
        let raw_adapter = dxgi.find_adapter_by_luid(luid).map_err(ComputeError::Unavailable)?;
        let (device, ctx, _feature_level) =
            d3d11.create_device(&raw_adapter).map_err(|e| ComputeError::Unavailable(format!("GPU device request failed: {e}")))?;

        const HLSL: &str = r#"
cbuffer Params : register(b0) {
    uint steps;
    uint word_offset;
    uint pad1;
    uint pad2;
};
RWStructuredBuffer<uint> output : register(u0);
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint x = word_offset + id.x;
    [loop]
    for (uint i = 0u; i < steps; i++) {
        x = x * 1664525u + 1013904223u;
    }
    output[id.x] = x;
}
"#;
        let cs = create_shader(&device, 18, HLSL, b"cs_5_0\0")?;

        // All pattern buffers stay alive together so the sweep genuinely
        // covers distinct GPU memory; one staging chunk is reused for
        // readback. The total is rounded up to whole chunks.
        let chunk_words = (VRAM_CHUNK_BYTES / 4) as u32;
        let total_words = total_bytes.div_ceil(4);
        let chunks = total_words.div_ceil(u64::from(chunk_words)) as usize;
        let staging_buf = create_buffer(
            &device,
            &D3d11BufferDesc {
                byte_width: chunk_words * 4,
                usage: D3D11_USAGE_STAGING,
                bind_flags: 0,
                cpu_access_flags: D3D11_CPU_ACCESS_READ,
                misc_flags: 0,
                structure_byte_stride: 0,
            },
            None,
        )?;
        let mut buffers: Vec<(ComPtr, ComPtr, ComPtr)> = Vec::with_capacity(chunks);
        for idx in 0..chunks {
            let output_buf = create_buffer(
                &device,
                &D3d11BufferDesc {
                    byte_width: chunk_words * 4,
                    usage: D3D11_USAGE_DEFAULT,
                    bind_flags: D3D11_BIND_UNORDERED_ACCESS,
                    cpu_access_flags: 0,
                    misc_flags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED,
                    structure_byte_stride: 4,
                },
                None,
            )?;
            let offset_words = idx as u64 * u64::from(chunk_words);
            let params: [u32; 4] = [1, offset_words as u32, 0, 0];
            let cbuf_init = D3d11SubresourceData { sys_mem: params.as_ptr() as *const c_void, sys_mem_pitch: 0, sys_mem_slice_pitch: 0 };
            let const_buf = create_buffer(
                &device,
                &D3d11BufferDesc {
                    byte_width: 16,
                    usage: D3D11_USAGE_IMMUTABLE,
                    bind_flags: D3D11_BIND_CONSTANT_BUFFER,
                    cpu_access_flags: 0,
                    misc_flags: 0,
                    structure_byte_stride: 0,
                },
                Some(&cbuf_init),
            )?;
            let uav_desc = D3d11UavBufferDesc { format: 0, view_dimension: D3D11_UAV_DIMENSION_BUFFER, first_element: 0, num_elements: chunk_words, flags: 0 };
            let mut uav_ptr: *mut c_void = std::ptr::null_mut();
            let hr = unsafe {
                let create_uav: extern "system" fn(*mut c_void, *mut c_void, *const D3d11UavBufferDesc, *mut *mut c_void) -> i32 =
                    std::mem::transmute(device.vtable_fn(8));
                create_uav(device.as_ptr(), output_buf.as_ptr(), &uav_desc, &mut uav_ptr)
            };
            if hr < 0 || uav_ptr.is_null() {
                return Err(ComputeError::Failed(format!("VRAM sweep CreateUnorderedAccessView failed (HRESULT {hr:#010x})")));
            }
            buffers.push((output_buf, ComPtr(uav_ptr), const_buf));
        }

        let dispatch_fn: extern "system" fn(*mut c_void, u32, u32, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(41)) };
        let copy_fn: extern "system" fn(*mut c_void, *mut c_void, *mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(47)) };
        let flush_fn: extern "system" fn(*mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(111)) };
        let unmap_fn: extern "system" fn(*mut c_void, *mut c_void, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(15)) };

        let groups_x = chunk_words / 64;
        let effective_mib = chunks as u64 * VRAM_CHUNK_BYTES / (1024 * 1024);
        let cancelled = |on_progress: &mut dyn FnMut(u64, u64, &str), sweeps: u64, errors: u64, first: Option<(usize, u32, u32)>| {
            on_progress(sweeps, errors, intensity_label);
            ComputeOutcome {
                verified: sweeps,
                detail: format!("{sweeps} verified VRAM sweeps on {}; pending sweep was not verified", info.name),
                mismatch: first,
                error_count: errors,
            }
        };
        let mut sweeps = 0u64;
        let mut error_count = 0u64;
        let mut first_mismatch: Option<(usize, u32, u32)> = None;
        while !reached_deadline(deadline) && !cancel.load(Ordering::Relaxed) && target_sweeps.is_none_or(|t| sweeps < t) {
            for (idx, (output_buf, uav, const_buf)) in buffers.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                    return Ok(cancelled(on_progress, sweeps, error_count, first_mismatch));
                }
                bind_compute(&ctx, &cs, const_buf, uav);
                dispatch_fn(ctx.as_ptr(), groups_x, 1, 1);
                copy_fn(ctx.as_ptr(), staging_buf.as_ptr(), output_buf.as_ptr());
                flush_fn(ctx.as_ptr());
                let mapped = match wait_mapped(&ctx, &staging_buf, cancel, deadline, &format!("after {sweeps} verified VRAM sweeps"))? {
                    MapWait::Mapped(m) => m,
                    MapWait::Cancelled => return Ok(cancelled(on_progress, sweeps, error_count, first_mismatch)),
                };
                let base = idx as u64 * u64::from(chunk_words);
                let mut mismatch = None;
                if !mapped.data.is_null() {
                    let actual = unsafe { std::slice::from_raw_parts(mapped.data as *const u32, chunk_words as usize) };
                    for (local, &got) in actual.iter().enumerate() {
                        let want = vram_expected(base + local as u64);
                        if got != want {
                            mismatch = Some(((base + local as u64) as usize, want, got));
                            break;
                        }
                    }
                } else {
                    unmap_fn(ctx.as_ptr(), staging_buf.as_ptr(), 0);
                    return Err(ComputeError::Failed("GPU readback returned a null staging pointer".into()));
                }
                unmap_fn(ctx.as_ptr(), staging_buf.as_ptr(), 0);
                if let Some(found) = mismatch {
                    note_mismatch(&mut error_count, &mut first_mismatch, found);
                    if stop_on_error {
                        on_progress(sweeps, error_count, intensity_label);
                        return Ok(ComputeOutcome {
                            verified: sweeps,
                            detail: format!("GPU result mismatch at word {} after {sweeps} verified VRAM sweeps", found.0),
                            mismatch: Some(found),
                            error_count,
                        });
                    }
                }
            }
            sweeps += 1;
            on_progress(sweeps, error_count, intensity_label);
        }
        on_progress(sweeps, error_count, intensity_label);
        Ok(ComputeOutcome {
            verified: sweeps,
            detail: if error_count > 0 {
                format!("{sweeps} verified VRAM sweeps over {effective_mib} MiB on {} ({}); {error_count} mismatch(es) detected", info.name, info.backend)
            } else {
                format!("{sweeps} verified VRAM sweeps over {effective_mib} MiB on {} ({}); no mismatches detected", info.name, info.backend)
            },
            mismatch: first_mismatch,
            error_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_render_stress(
        adapter: Option<&AdapterHandle>,
        intensity_label: &'static str,
        target_rounds: Option<u64>,
        stop_on_error: bool,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
        on_progress: &mut dyn FnMut(u64, u64, &str),
    ) -> Result<ComputeOutcome, ComputeError> {
        let adapter = adapter.ok_or_else(|| ComputeError::Unavailable("No GPU adapter was selected or discovered".into()))?;
        let info = adapter.info();
        if info.software {
            return Err(ComputeError::Unavailable("Only a software adapter was selected; 3D render test unavailable".into()));
        }
        let luid = info.native_id.ok_or_else(|| ComputeError::Unavailable("Selected GPU has no DXGI adapter LUID".into()))?;
        let dxgi = DxgiLib::load().map_err(ComputeError::Unavailable)?;
        let d3d11 = D3d11Lib::load().map_err(ComputeError::Unavailable)?;
        let raw_adapter = dxgi.find_adapter_by_luid(luid).map_err(ComputeError::Unavailable)?;
        let (device, ctx, _fl) = d3d11.create_device(&raw_adapter).map_err(|e| ComputeError::Unavailable(format!("GPU device request failed: {e}")))?;

        const VS_HLSL: &str = r#"
float4 main(uint id : SV_VertexID) : SV_POSITION {
    float2 p = float2(id == 2u ? 3.0 : -1.0, id == 1u ? 3.0 : -1.0);
    return float4(p, 0.0, 1.0);
}
"#;
        const PS_HLSL: &str = r#"
cbuffer Params : register(b0) {
    uint steps;
    uint width;
    uint height;
    uint pad;
};
float4 main(float4 pos : SV_POSITION) : SV_TARGET {
    uint x = (uint)pos.x;
    uint y = (uint)pos.y;
    uint h = x * 374761393u + y * 668265263u;
    [loop]
    for (uint i = 0u; i < steps; i++) {
        h = h * 1664525u + 1013904223u;
    }
    h ^= h >> 16;
    return float4(float((h >> 24) & 255u) / 255.0, float((h >> 16) & 255u) / 255.0, float((h >> 8) & 255u) / 255.0, 1.0);
}
"#;
        let vs = create_shader(&device, 12, VS_HLSL, b"vs_5_0\0")?;
        let ps = create_shader(&device, 15, PS_HLSL, b"ps_5_0\0")?;

        #[repr(C)]
        struct Texture2DDesc {
            width: u32,
            height: u32,
            mip_levels: u32,
            array_size: u32,
            format: u32,
            sample_count: u32,
            sample_quality: u32,
            usage: u32,
            bind_flags: u32,
            cpu_access_flags: u32,
            misc_flags: u32,
        }
        let create_texture = |desc: &Texture2DDesc| -> Result<ComPtr, ComputeError> {
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let hr = unsafe {
                let create: extern "system" fn(*mut c_void, *const Texture2DDesc, *const c_void, *mut *mut c_void) -> i32 =
                    std::mem::transmute(device.vtable_fn(5));
                create(device.as_ptr(), desc, std::ptr::null(), &mut ptr)
            };
            if hr < 0 || ptr.is_null() {
                return Err(ComputeError::Failed(format!("CreateTexture2D failed (HRESULT {hr:#010x})")));
            }
            Ok(ComPtr(ptr))
        };
        let base_desc = Texture2DDesc {
            width: RENDER_W,
            height: RENDER_H,
            mip_levels: 1,
            array_size: 1,
            format: 28,
            sample_count: 1,
            sample_quality: 0,
            usage: 0,
            bind_flags: 0x20,
            cpu_access_flags: 0,
            misc_flags: 0,
        };
        let rt_texture = create_texture(&base_desc)?;
        let staging_desc = Texture2DDesc { usage: D3D11_USAGE_STAGING, bind_flags: 0, cpu_access_flags: D3D11_CPU_ACCESS_READ, ..base_desc };
        let staging_tex = create_texture(&staging_desc)?;
        #[repr(C)]
        struct RtvDesc {
            format: u32,
            view_dimension: u32,
            mip_slice: u32,
            first_array_slice: u32,
        }
        let mut rtv_ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let create_rtv: extern "system" fn(*mut c_void, *mut c_void, *const RtvDesc, *mut *mut c_void) -> i32 = std::mem::transmute(device.vtable_fn(9));
            create_rtv(device.as_ptr(), rt_texture.as_ptr(), &RtvDesc { format: 28, view_dimension: 4, mip_slice: 0, first_array_slice: 0 }, &mut rtv_ptr)
        };
        if hr < 0 || rtv_ptr.is_null() {
            return Err(ComputeError::Failed(format!("CreateRenderTargetView failed (HRESULT {hr:#010x})")));
        }
        let rtv = ComPtr(rtv_ptr);

        let mut const_buffers = Vec::with_capacity(RENDER_STEP_LEVELS.len());
        for &steps in &RENDER_STEP_LEVELS {
            let params: [u32; 4] = [steps, RENDER_W, RENDER_H, 0];
            let init = D3d11SubresourceData { sys_mem: params.as_ptr() as *const c_void, sys_mem_pitch: 0, sys_mem_slice_pitch: 0 };
            const_buffers.push(create_buffer(
                &device,
                &D3d11BufferDesc {
                    byte_width: 16,
                    usage: D3D11_USAGE_IMMUTABLE,
                    bind_flags: D3D11_BIND_CONSTANT_BUFFER,
                    cpu_access_flags: 0,
                    misc_flags: 0,
                    structure_byte_stride: 0,
                },
                Some(&init),
            )?);
        }

        let vs_set: extern "system" fn(*mut c_void, *mut c_void, *const *mut c_void, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(11)) };
        let ps_set: extern "system" fn(*mut c_void, *mut c_void, *const *mut c_void, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(9)) };
        let ps_set_cb: extern "system" fn(*mut c_void, u32, u32, *const *mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(16)) };
        let om_set: extern "system" fn(*mut c_void, u32, *const *mut c_void, *mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(33)) };
        let draw_fn: extern "system" fn(*mut c_void, u32, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(13)) };
        let clear_rtv: extern "system" fn(*mut c_void, *mut c_void, *const f32) = unsafe { std::mem::transmute(ctx.vtable_fn(50)) };
        let copy_fn: extern "system" fn(*mut c_void, *mut c_void, *mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(47)) };
        let flush_fn: extern "system" fn(*mut c_void) = unsafe { std::mem::transmute(ctx.vtable_fn(111)) };
        let unmap_fn: extern "system" fn(*mut c_void, *mut c_void, u32) = unsafe { std::mem::transmute(ctx.vtable_fn(15)) };
        vs_set(ctx.as_ptr(), vs.as_ptr(), std::ptr::null(), 0);
        ps_set(ctx.as_ptr(), ps.as_ptr(), std::ptr::null(), 0);
        let rtv_arr = [rtv.as_ptr()];
        om_set(ctx.as_ptr(), 1, rtv_arr.as_ptr(), std::ptr::null_mut());
        #[repr(C)]
        struct Viewport {
            x: f32,
            y: f32,
            width: f32,
            height: f32,
            min_depth: f32,
            max_depth: f32,
        }
        let rs_set_viewports: extern "system" fn(*mut c_void, u32, *const Viewport) = unsafe { std::mem::transmute(ctx.vtable_fn(44)) };
        rs_set_viewports(ctx.as_ptr(), 1, &Viewport { x: 0.0, y: 0.0, width: RENDER_W as f32, height: RENDER_H as f32, min_depth: 0.0, max_depth: 1.0 });

        let cancelled = |on_progress: &mut dyn FnMut(u64, u64, &str), rounds: u64, errors: u64, first: Option<(usize, u32, u32)>| {
            on_progress(rounds, errors, intensity_label);
            ComputeOutcome {
                verified: rounds,
                detail: format!("{rounds} verified 3D render rounds on {}; pending round was not verified", info.name),
                mismatch: first,
                error_count: errors,
            }
        };
        let mut rounds = 0u64;
        let mut error_count = 0u64;
        let mut first_mismatch: Option<(usize, u32, u32)> = None;
        let mut last_publish = Instant::now();
        while !reached_deadline(deadline) && !cancel.load(Ordering::Relaxed) && target_rounds.is_none_or(|t| rounds < t) {
            let phase = ((rounds / 30) % RENDER_STEP_LEVELS.len() as u64) as usize;
            let steps = RENDER_STEP_LEVELS[phase];
            let cb_arr = [const_buffers[phase].as_ptr()];
            ps_set_cb(ctx.as_ptr(), 0, 1, cb_arr.as_ptr());
            let red = [1.0f32, 0.0, 0.0, 1.0];
            clear_rtv(ctx.as_ptr(), rtv.as_ptr(), red.as_ptr());
            draw_fn(ctx.as_ptr(), 3, 0);
            copy_fn(ctx.as_ptr(), staging_tex.as_ptr(), rt_texture.as_ptr());
            flush_fn(ctx.as_ptr());
            let mapped = match wait_mapped(&ctx, &staging_tex, cancel, deadline, &format!("after {rounds} verified 3D render rounds"))? {
                MapWait::Mapped(m) => m,
                MapWait::Cancelled => return Ok(cancelled(on_progress, rounds, error_count, first_mismatch)),
            };
            let mut mismatch = None;
            if !mapped.data.is_null() {
                let pitch = mapped.row_pitch as usize;
                'pixels: for y in 0..RENDER_H as usize {
                    let row = unsafe { std::slice::from_raw_parts(mapped.data.add(y * pitch) as *const u8, (RENDER_W * 4) as usize) };
                    for x in 0..RENDER_W as usize {
                        let got = u32::from_le_bytes(row[x * 4..x * 4 + 4].try_into().unwrap());
                        let want = render_expected(x as u32, y as u32, steps);
                        if got != want {
                            mismatch = Some((y * RENDER_W as usize + x, want, got));
                            break 'pixels;
                        }
                    }
                }
            } else {
                unmap_fn(ctx.as_ptr(), staging_tex.as_ptr(), 0);
                return Err(ComputeError::Failed("GPU readback returned a null staging pointer".into()));
            }
            unmap_fn(ctx.as_ptr(), staging_tex.as_ptr(), 0);
            if let Some(found) = mismatch {
                note_mismatch(&mut error_count, &mut first_mismatch, found);
                if stop_on_error {
                    on_progress(rounds, error_count, intensity_label);
                    return Ok(ComputeOutcome {
                        verified: rounds,
                        detail: format!("GPU result mismatch at pixel {} after {rounds} verified 3D render rounds", found.0),
                        mismatch: Some(found),
                        error_count,
                    });
                }
                rounds += 1;
                on_progress(rounds, error_count, intensity_label);
                continue;
            }
            rounds += 1;
            if last_publish.elapsed() >= Duration::from_millis(200) {
                last_publish = Instant::now();
                on_progress(rounds, error_count, intensity_label);
            }
        }
        on_progress(rounds, error_count, intensity_label);
        Ok(ComputeOutcome {
            verified: rounds,
            detail: if error_count > 0 {
                format!("{rounds} verified 3D render rounds at {RENDER_W}x{RENDER_H} on {} ({}); {error_count} mismatch(es) detected", info.name, info.backend)
            } else {
                format!("{rounds} verified 3D render rounds at {RENDER_W}x{RENDER_H} on {} ({}); no mismatches detected", info.name, info.backend)
            },
            mismatch: first_mismatch,
            error_count,
        })
    }
}

// ============================================================================
// macOS / Linux / other wgpu backend
// ============================================================================
#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    pub struct AdapterHandle(wgpu::Adapter);

    impl AdapterHandle {
        pub fn info(&self) -> AdapterInfo {
            let info = self.0.get_info();
            AdapterInfo {
                name: info.name,
                backend: format!("{:?}", info.backend),
                software: info.device_type == wgpu::DeviceType::Cpu,
                driver: info.driver,
                driver_info: info.driver_info,
                vendor_id: info.vendor,
                device_id: info.device,
                native_id: None,
                dedicated_video_memory: None,
                shared_system_memory: None,
            }
        }

        pub fn limits(&self) -> AdapterLimits {
            let limits = self.0.limits();
            AdapterLimits {
                max_texture_dimension_2d: limits.max_texture_dimension_2d,
                max_compute_workgroup_size_x: limits.max_compute_workgroup_size_x,
                max_compute_workgroup_size_y: limits.max_compute_workgroup_size_y,
                max_compute_workgroup_size_z: limits.max_compute_workgroup_size_z,
                max_storage_buffer_binding_size: u64::from(limits.max_storage_buffer_binding_size),
                optional_features_count: self.0.features().bits().count_ones(),
            }
        }

        pub fn dxgi_details(&self) -> Option<(u64, u64, u64)> {
            None
        }

        pub fn probe_device(&self) -> Result<(), String> {
            pollster::block_on(self.0.request_device(&wgpu::DeviceDescriptor::default(), None)).map(|_| ()).map_err(|e| e.to_string())
        }
    }

    const fn preferred_backends() -> wgpu::Backends {
        #[cfg(target_os = "macos")]
        {
            wgpu::Backends::METAL
        }
        #[cfg(not(target_os = "macos"))]
        {
            wgpu::Backends::VULKAN
        }
    }

    pub fn discover_adapters() -> Vec<crate::telemetry::Adapter> {
        std::panic::catch_unwind(|| {
            let preferred = preferred_backends();
            let enumerate = |backend| wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: backend, ..Default::default() }).enumerate_adapters(backend);
            let mut found = enumerate(preferred);
            if wgpu::Instance::enabled_backend_features().contains(wgpu::Backends::GL)
                && found.iter().all(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
            {
                let fallback = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| enumerate(wgpu::Backends::GL))).unwrap_or_default();
                if found.is_empty() || fallback.iter().any(|a| a.get_info().device_type != wgpu::DeviceType::Cpu) {
                    found = fallback;
                }
            }
            found
                .into_iter()
                .map(|raw| {
                    let info = raw.get_info();
                    crate::telemetry::Adapter {
                        name: info.name,
                        backend: format!("{:?}", info.backend),
                        software: info.device_type == wgpu::DeviceType::Cpu,
                        driver: info.driver,
                        driver_info: info.driver_info,
                        vendor_id: info.vendor,
                        device_id: info.device,
                        handle: AdapterHandle(raw),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
    }

    #[allow(clippy::type_complexity)]
    fn wgpu_setup(
        adapter: Option<&AdapterHandle>,
        label: &str,
    ) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue, Arc<Mutex<Option<String>>>), ComputeError> {
        let adapter = adapter.ok_or_else(|| ComputeError::Unavailable("No GPU adapter was selected or discovered".into()))?.0.clone();
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return Err(ComputeError::Unavailable(format!("Only a software adapter was selected; {label} unavailable")));
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
            .map_err(|e| ComputeError::Unavailable(format!("GPU device request failed: {e}")))?;
        let errors = Arc::new(Mutex::new(None::<String>));
        let error_out = errors.clone();
        device.on_uncaptured_error(Box::new(move |e| {
            if let Ok(mut value) = error_out.lock() {
                *value = Some(e.to_string());
            }
        }));
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        Ok((adapter, device, queue, errors))
    }

    fn take_gpu_error(errors: &Arc<Mutex<Option<String>>>) -> Result<(), ComputeError> {
        match errors.lock() {
            Ok(mut slot) => match slot.take() {
                Some(e) => Err(ComputeError::Failed(format!("GPU error: {e}"))),
                None => Ok(()),
            },
            Err(_) => Err(ComputeError::Failed("GPU error state unavailable".into())),
        }
    }

    /// Polls a staging-map callback until ready; Ok(false) means cancelled.
    fn wgpu_wait_mapped(
        device: &wgpu::Device,
        staging: &wgpu::Buffer,
        errors: &Arc<Mutex<Option<String>>>,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
        context: &str,
    ) -> Result<bool, ComputeError> {
        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let started = Instant::now();
        let mut spins = 0u32;
        loop {
            device.poll(wgpu::Maintain::Poll);
            match rx.try_recv() {
                Ok(result) => {
                    result.map_err(|e| ComputeError::Failed(format!("GPU readback failed: {e}")))?;
                    return Ok(true);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err(ComputeError::Failed("GPU readback callback disconnected".into())),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
            take_gpu_error(errors)?;
            if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                return Ok(false);
            }
            if started.elapsed() >= READBACK_TIMEOUT {
                return Err(ComputeError::Failed(format!("GPU readback timed out {context}")));
            }
            if spins < 500 {
                spins += 1;
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_compute_stress(
        adapter: Option<&AdapterHandle>,
        words: usize,
        steps: u32,
        adaptive: bool,
        intensity_label: &'static str,
        target_dispatches: Option<u64>,
        stop_on_error: bool,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
        on_progress: &mut dyn FnMut(u64, u64, &str),
    ) -> Result<ComputeOutcome, ComputeError> {
        use wgpu::util::DeviceExt;
        validate_compute_words(words)?;
        let (adapter, device, queue, errors) = wgpu_setup(adapter, "VRAM sweep")?;
        let info = adapter.get_info();
        // Metal/Vulkan cap dispatch width (max_compute_workgroups_per_dimension,
        // typically 65535); the D3D11 path has no such limit. Split the output
        // into chunks that fit one dispatch each, holding all chunk buffers
        // simultaneously (same total GPU memory as one big buffer). Size from
        // the device actually created (DeviceDescriptor::default()), not the
        // adapter's advertised limits, which the device may not carry.
        let limits = device.limits();
        let Some(cap_words) =
            dispatch_chunk_words(limits.max_compute_workgroups_per_dimension, u64::from(limits.max_storage_buffer_binding_size), limits.max_buffer_size)
        else {
            return Err(ComputeError::Unavailable(format!(
                "GPU device limits cannot describe a compute dispatch: max_compute_workgroups_per_dimension={}, max_storage_buffer_binding_size={}, max_buffer_size={}",
                limits.max_compute_workgroups_per_dimension, limits.max_storage_buffer_binding_size, limits.max_buffer_size
            )));
        };
        let shader_source = format!(
            r#"
struct Params {{ word_offset: u32, pad0: u32, pad1: u32, pad2: u32 }}
@group(0) @binding(0) var<storage, read_write> output: array<u32>;
@group(0) @binding(1) var<uniform> params: Params;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
    var x = params.word_offset + id.x;
    for (var i = 0u; i < {steps}u; i = i + 1u) {{ x = x * 1664525u + 1013904223u; }}
    output[id.x] = x;
}}
"#
        );
        let shader = device
            .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("verified compute"), source: wgpu::ShaderSource::Wgsl(shader_source.into()) });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("verified compute"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let mut chunks: Vec<(wgpu::Buffer, wgpu::BindGroup, usize)> = Vec::new();
        let mut offset = 0usize;
        while offset < words {
            let len = cap_words.min(words - offset);
            let output = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("compute output"),
                contents: &vec![0u8; len * 4],
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            });
            let params: [u32; 4] = [offset as u32, 0, 0, 0];
            let mut param_bytes = [0u8; 16];
            for (i, value) in params.iter().enumerate() {
                param_bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("compute chunk offset"),
                contents: &param_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: output.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() },
                ],
            });
            chunks.push((output, bind, len));
            offset += len;
        }
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            // Only ever holds one chunk prefix, and never more than the
            // whole (possibly sub-chunk-sized) output.
            size: (cap_words.min(words) * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(e) = pollster::block_on(device.pop_error_scope()) {
            return Err(ComputeError::Failed(format!("GPU setup failed: {e}")));
        }
        let run = VerifiedRun {
            name: &info.name,
            backend: &format!("{:?}", info.backend),
            words,
            steps,
            intensity_label,
            target_dispatches,
            stop_on_error,
            adaptive,
            cancel,
            deadline,
        };
        run_verified_compute(&run, on_progress, |rounds, expected| {
            let (total_groups, repeats) = if run.adaptive { adaptive_plan(rounds, (words / 64) as u32) } else { ((words / 64) as u32, 1) };
            let mut budget = total_groups as usize;
            let mut offset = 0usize;
            for (output, bind, len) in &chunks {
                let dispatch_groups = budget.min(len / 64);
                budget = budget.saturating_sub(dispatch_groups);
                // Adaptive rounds may cover only a prefix of this chunk (or
                // none of it): only dispatched words are copied back and
                // verified. Copying or verifying the rest would compare
                // stale buffer contents from earlier rounds.
                let verified_words = dispatched_prefix_words(*len, dispatch_groups);
                if verified_words == 0 {
                    offset += len;
                    continue;
                }
                let mut encoder = device.create_command_encoder(&Default::default());
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, bind, &[]);
                    for _ in 0..repeats {
                        pass.dispatch_workgroups(dispatch_groups as u32, 1, 1);
                    }
                }
                encoder.copy_buffer_to_buffer(output, 0, &staging, 0, (verified_words * 4) as u64);
                queue.submit(Some(encoder.finish()));
                if !wgpu_wait_mapped(&device, &staging, &errors, cancel, deadline, &format!("after {rounds} verified dispatches"))? {
                    return Ok(RoundResult::Cancelled);
                }
                let slice = staging.slice(..);
                let mut mismatch: Option<(usize, u32, u32)> = None;
                {
                    let data = slice.get_mapped_range();
                    let (chunk, _) = data.as_chunks::<4>();
                    for (local, word) in chunk[..verified_words].iter().enumerate() {
                        let value = u32::from_le_bytes(*word);
                        let want = expected[offset + local];
                        if value != want {
                            mismatch = Some((offset + local, want, value));
                            break;
                        }
                    }
                }
                staging.unmap();
                // Surface a GPU validation/limits error before reporting a
                // value mismatch, as the VRAM-sweep and render paths do.
                take_gpu_error(&errors)?;
                if let Some(found) = mismatch {
                    return Ok(RoundResult::Mismatch(found));
                }
                offset += len;
            }
            take_gpu_error(&errors)?;
            Ok(RoundResult::Verified)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_vram_sweep(
        adapter: Option<&AdapterHandle>,
        total_bytes: u64,
        intensity_label: &'static str,
        target_sweeps: Option<u64>,
        stop_on_error: bool,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
        on_progress: &mut dyn FnMut(u64, u64, &str),
    ) -> Result<ComputeOutcome, ComputeError> {
        let (adapter, device, queue, errors) = wgpu_setup(adapter, "3D render test")?;
        if total_bytes == 0 {
            return Err(ComputeError::Failed("VRAM sweep size is zero".into()));
        }
        let info = adapter.get_info();

        // Chunk size must fit the storage-binding limit, the maximum buffer
        // size and one dispatch's workgroup-width limit (Metal/Vulkan cap
        // at typically 65535), as reported by the device actually created
        // (DeviceDescriptor::default()) rather than the adapter; all chunk
        // buffers stay allocated together so the sweep covers distinct GPU
        // memory.
        let limits = device.limits();
        let Some(chunk_bytes) =
            vram_chunk_bytes(u64::from(limits.max_storage_buffer_binding_size), limits.max_compute_workgroups_per_dimension, limits.max_buffer_size)
        else {
            return Err(ComputeError::Unavailable(format!(
                "GPU device limits cannot describe a VRAM sweep chunk: max_compute_workgroups_per_dimension={}, max_storage_buffer_binding_size={}, max_buffer_size={}",
                limits.max_compute_workgroups_per_dimension, limits.max_storage_buffer_binding_size, limits.max_buffer_size
            )));
        };
        let chunk_words = (chunk_bytes / 4) as u32;
        let chunks = total_bytes.div_ceil(chunk_bytes) as usize;
        let effective_mib = chunks as u64 * chunk_bytes / (1024 * 1024);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("VRAM sweep"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct Params { steps: u32, word_offset: u32, pad0: u32, pad1: u32 }
@group(0) @binding(0) var<storage, read_write> output: array<u32>;
@group(0) @binding(1) var<uniform> params: Params;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    var x = params.word_offset + id.x;
    for (var i = 0u; i < params.steps; i = i + 1u) { x = x * 1664525u + 1013904223u; }
    output[id.x] = x;
}
"#
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("VRAM sweep"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sweep params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut buffers: Vec<(wgpu::Buffer, wgpu::BindGroup)> = Vec::with_capacity(chunks);
        for _ in 0..chunks {
            let output = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("VRAM sweep chunk"),
                size: chunk_bytes,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: output.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() },
                ],
            });
            buffers.push((output, bind));
        }
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sweep readback"),
            size: chunk_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(e) = pollster::block_on(device.pop_error_scope()) {
            return Err(ComputeError::Failed(format!("GPU setup failed: {e}")));
        }

        let mut sweeps = 0u64;
        let mut error_count = 0u64;
        let mut first_mismatch: Option<(usize, u32, u32)> = None;
        'sweeps: while !reached_deadline(deadline) && !cancel.load(Ordering::Relaxed) && target_sweeps.is_none_or(|t| sweeps < t) {
            for (idx, (output, bind)) in buffers.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                    break 'sweeps;
                }
                let offset_words = idx as u64 * u64::from(chunk_words);
                let params: [u32; 4] = [1, offset_words as u32, 0, 0];
                let mut param_bytes = [0u8; 16];
                for (i, value) in params.iter().enumerate() {
                    param_bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
                }
                queue.write_buffer(&uniform, 0, &param_bytes);
                let mut encoder = device.create_command_encoder(&Default::default());
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, bind, &[]);
                    pass.dispatch_workgroups(chunk_words / 64, 1, 1);
                }
                encoder.copy_buffer_to_buffer(output, 0, &staging, 0, chunk_bytes);
                queue.submit(Some(encoder.finish()));
                if !wgpu_wait_mapped(&device, &staging, &errors, cancel, deadline, &format!("after {sweeps} verified VRAM sweeps"))? {
                    break 'sweeps;
                }
                let slice = staging.slice(..);
                let mut mismatch = None;
                {
                    let data = slice.get_mapped_range();
                    let (words, _) = data.as_chunks::<4>();
                    for (local, word) in words.iter().enumerate() {
                        let want = vram_expected(offset_words + local as u64);
                        let got = u32::from_le_bytes(*word);
                        if got != want {
                            mismatch = Some(((offset_words + local as u64) as usize, want, got));
                            break;
                        }
                    }
                }
                staging.unmap();
                take_gpu_error(&errors)?;
                if let Some(found) = mismatch {
                    note_mismatch(&mut error_count, &mut first_mismatch, found);
                    if stop_on_error {
                        on_progress(sweeps, error_count, intensity_label);
                        return Ok(ComputeOutcome {
                            verified: sweeps,
                            detail: format!("GPU result mismatch at word {} after {sweeps} verified VRAM sweeps", found.0),
                            mismatch: Some(found),
                            error_count,
                        });
                    }
                }
            }
            sweeps += 1;
            on_progress(sweeps, error_count, intensity_label);
        }
        on_progress(sweeps, error_count, intensity_label);
        Ok(ComputeOutcome {
            verified: sweeps,
            detail: if error_count > 0 {
                format!("{sweeps} verified VRAM sweeps over {effective_mib} MiB on {}; {error_count} mismatch(es) detected", info.name)
            } else {
                format!("{sweeps} verified VRAM sweeps over {effective_mib} MiB on {}; no mismatches detected", info.name)
            },
            mismatch: first_mismatch,
            error_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_render_stress(
        adapter: Option<&AdapterHandle>,
        intensity_label: &'static str,
        target_rounds: Option<u64>,
        stop_on_error: bool,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
        on_progress: &mut dyn FnMut(u64, u64, &str),
    ) -> Result<ComputeOutcome, ComputeError> {
        let adapter = adapter.ok_or_else(|| ComputeError::Unavailable("No GPU adapter was selected or discovered".into()))?.0.clone();
        let info = adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu {
            return Err(ComputeError::Unavailable("Only a software adapter was selected; 3D render test unavailable".into()));
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
            .map_err(|e| ComputeError::Unavailable(format!("GPU device request failed: {e}")))?;
        let errors = Arc::new(Mutex::new(None::<String>));
        let error_out = errors.clone();
        device.on_uncaptured_error(Box::new(move |e| {
            if let Ok(mut value) = error_out.lock() {
                *value = Some(e.to_string());
            }
        }));
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("3d render"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct Params { steps: u32, width: u32, height: u32, pad: u32 }
@group(0) @binding(0) var<uniform> params: Params;
@vertex fn vs(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let pts = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(-1.0, 3.0), vec2<f32>(3.0, -1.0));
    return vec4<f32>(pts[id], 0.0, 1.0);
}
@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let x = u32(pos.x);
    let y = u32(pos.y);
    var h: u32 = x * 374761393u + y * 668265263u;
    for (var i = 0u; i < params.steps; i = i + 1u) { h = h * 1664525u + 1013904223u; }
    h = h ^ (h >> 16u);
    return vec4<f32>(f32((h >> 24u) & 255u) / 255.0, f32((h >> 16u) & 255u) / 255.0, f32((h >> 8u) & 255u) / 255.0, 1.0);
}
"#
                .into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("3d render"),
            layout: None,
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            multiview: None,
            cache: None,
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render target"),
            size: wgpu::Extent3d { width: RENDER_W, height: RENDER_H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bytes_per_row = RENDER_W * 4;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render readback"),
            size: u64::from(bytes_per_row * RENDER_H),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        if let Some(e) = pollster::block_on(device.pop_error_scope()) {
            return Err(ComputeError::Failed(format!("GPU setup failed: {e}")));
        }

        let mut rounds = 0u64;
        let mut error_count = 0u64;
        let mut first_mismatch: Option<(usize, u32, u32)> = None;
        let mut last_publish = Instant::now();
        'rounds: while !reached_deadline(deadline) && !cancel.load(Ordering::Relaxed) && target_rounds.is_none_or(|t| rounds < t) {
            let steps = RENDER_STEP_LEVELS[((rounds / 30) % RENDER_STEP_LEVELS.len() as u64) as usize];
            let params: [u32; 4] = [steps, RENDER_W, RENDER_H, 0];
            let mut param_bytes = [0u8; 16];
            for (i, value) in params.iter().enumerate() {
                param_bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
            queue.write_buffer(&uniform, 0, &param_bytes);
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("3d render"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.draw(0..3, 0..1);
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(RENDER_H) },
                },
                wgpu::Extent3d { width: RENDER_W, height: RENDER_H, depth_or_array_layers: 1 },
            );
            queue.submit(Some(encoder.finish()));
            if !wgpu_wait_mapped(&device, &staging, &errors, cancel, deadline, &format!("after {rounds} verified 3D render rounds"))? {
                break 'rounds;
            }
            let slice = staging.slice(..);
            let mut mismatch = None;
            {
                let data = slice.get_mapped_range();
                let (words, _) = data.as_chunks::<4>();
                for (index, word) in words.iter().enumerate() {
                    let got = u32::from_le_bytes(*word);
                    let want = render_expected((index as u32) % RENDER_W, (index as u32) / RENDER_W, steps);
                    if got != want {
                        mismatch = Some((index, want, got));
                        break;
                    }
                }
            }
            staging.unmap();
            take_gpu_error(&errors)?;
            if let Some(found) = mismatch {
                note_mismatch(&mut error_count, &mut first_mismatch, found);
                if stop_on_error {
                    on_progress(rounds, error_count, intensity_label);
                    return Ok(ComputeOutcome {
                        verified: rounds,
                        detail: format!("GPU result mismatch at pixel {} after {rounds} verified 3D render rounds", found.0),
                        mismatch: Some(found),
                        error_count,
                    });
                }
                rounds += 1;
                on_progress(rounds, error_count, intensity_label);
                continue;
            }
            rounds += 1;
            if last_publish.elapsed() >= Duration::from_millis(200) {
                last_publish = Instant::now();
                on_progress(rounds, error_count, intensity_label);
            }
        }
        on_progress(rounds, error_count, intensity_label);
        Ok(ComputeOutcome {
            verified: rounds,
            detail: if error_count > 0 {
                format!("{rounds} verified 3D render rounds at {RENDER_W}x{RENDER_H} on {}; {error_count} mismatch(es) detected", info.name)
            } else {
                format!("{rounds} verified 3D render rounds at {RENDER_W}x{RENDER_H} on {}; no mismatches detected", info.name)
            },
            mismatch: first_mismatch,
            error_count,
        })
    }
}

pub use platform::AdapterHandle;

pub(crate) fn discover_adapters() -> Vec<crate::telemetry::Adapter> {
    platform::discover_adapters()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_compute_stress(
    adapter: Option<&AdapterHandle>,
    words: usize,
    steps: u32,
    adaptive: bool,
    intensity_label: &'static str,
    target_dispatches: Option<u64>,
    stop_on_error: bool,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    on_progress: &mut dyn FnMut(u64, u64, &str),
) -> Result<ComputeOutcome, ComputeError> {
    // Both backends dispatch 64-thread workgroups over the word count;
    // a non-multiple would leave an unverifiable stale tail, so reject
    // it before any GPU work (see `validate_compute_words`).
    validate_compute_words(words)?;
    platform::run_compute_stress(adapter, words, steps, adaptive, intensity_label, target_dispatches, stop_on_error, cancel, deadline, on_progress)
}

/// Sweeps `total_bytes` of GPU memory: chunk buffers summing to at least that
/// many bytes stay allocated simultaneously, and every sweep rewrites the
/// deterministic index pattern into each chunk and reads it back for exact
/// comparison. `verified` counts completed sweeps.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_vram_sweep(
    adapter: Option<&AdapterHandle>,
    total_bytes: u64,
    intensity_label: &'static str,
    target_sweeps: Option<u64>,
    stop_on_error: bool,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    on_progress: &mut dyn FnMut(u64, u64, &str),
) -> Result<ComputeOutcome, ComputeError> {
    platform::run_vram_sweep(adapter, total_bytes, intensity_label, target_sweeps, stop_on_error, cancel, deadline, on_progress)
}

/// Adaptive 3D render test: a fullscreen-triangle pixel shader renders a
/// deterministic per-pixel hash into an RGBA8 target whose complexity cycles
/// through [`RENDER_STEP_LEVELS`]; every round reads the whole frame back and
/// verifies each pixel exactly. `verified` counts completed rounds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_render_stress(
    adapter: Option<&AdapterHandle>,
    intensity_label: &'static str,
    target_rounds: Option<u64>,
    stop_on_error: bool,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    on_progress: &mut dyn FnMut(u64, u64, &str),
) -> Result<ComputeOutcome, ComputeError> {
    platform::run_render_stress(adapter, intensity_label, target_rounds, stop_on_error, cancel, deadline, on_progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn hardware_adapter_verifies_a_vram_sized_buffer() {
        // 16 MiB output (+16 MiB staging readback): the VRAM-pattern shape.
        let words = 16 * 1024 * 1024 / 4;
        let Some(adapter) = discover_adapters().into_iter().find(|a| !a.software) else {
            return; // CI runners without a GPU: nothing to verify.
        };
        let mut progress = |_units: u64, _errors: u64, _phase: &str| {};
        let outcome = run_compute_stress(
            Some(&adapter.handle),
            words,
            1,
            false,
            "VRAM pattern",
            Some(1),
            true,
            &AtomicBool::new(false),
            Some(Instant::now() + Duration::from_secs(60)),
            &mut progress,
        );
        match outcome {
            Ok(outcome) => {
                assert_eq!(outcome.verified, 1, "{}", outcome.detail);
                assert_eq!(outcome.error_count, 0, "{}", outcome.detail);
                assert!(outcome.mismatch.is_none(), "{}", outcome.detail);
            }
            Err(ComputeError::Unavailable(reason)) => {
                // Software/virtualized adapters may legitimately refuse.
                assert!(!reason.is_empty());
            }
            Err(ComputeError::Failed(reason)) => panic!("VRAM-sized dispatch failed: {reason}"),
        }
    }

    #[test]
    fn adaptive_plan_cycles_load_phases() {
        assert_eq!(adaptive_plan(0, 400), (400, 1));
        assert_eq!(adaptive_plan(599, 400), (400, 1));
        assert_eq!(adaptive_plan(600, 400), (100, 1));
        assert_eq!(adaptive_plan(1200, 400), (200, 1));
        assert_eq!(adaptive_plan(1800, 400), (400, 3));
        assert_eq!(adaptive_plan(600, 2), (1, 1));
        assert_eq!(adaptive_plan(2400, 400), (400, 1));
    }

    #[test]
    fn dispatch_chunk_words_respects_backend_dispatch_limits() {
        // Metal/Vulkan-typical: 65535 groups x 64 threads, large binding cap.
        // A flat 16 MiB buffer needs 65536 groups and must split in two.
        assert_eq!(dispatch_chunk_words(65535, 128 * 1024 * 1024, 256 * 1024 * 1024), Some(65535 * 64));
        // Tiny reported binding limit wins over the group limit.
        assert_eq!(dispatch_chunk_words(65535, 4096, 256 * 1024 * 1024), Some(1024));
        // The max_buffer_size cap wins over both.
        assert_eq!(dispatch_chunk_words(65535, 128 * 1024 * 1024, 1024), Some(256));
        // Exactly one workgroup fits when every limit allows 256 bytes.
        assert_eq!(dispatch_chunk_words(1, 256, 256), Some(64));
        // Degenerate/insufficient limits yield no dispatch instead of a
        // fabricated workgroup beyond the reported caps.
        assert_eq!(dispatch_chunk_words(0, 128 * 1024 * 1024, 256 * 1024 * 1024), None);
        assert_eq!(dispatch_chunk_words(65535, 0, 256 * 1024 * 1024), None);
        assert_eq!(dispatch_chunk_words(65535, 255, 256 * 1024 * 1024), None);
        assert_eq!(dispatch_chunk_words(65535, 128 * 1024 * 1024, 0), None);
        assert_eq!(dispatch_chunk_words(65535, 128 * 1024 * 1024, 255), None);
        // Result is always a whole number of workgroups within every limit.
        for (groups, binding, max_buffer) in [(1u32, 256u64, 256u64), (16, 1u64 << 20, 1u64 << 20), (65535, 1u64 << 27, 1u64 << 28), (1024, 9999, 8192)] {
            let chunk = dispatch_chunk_words(groups, binding, max_buffer).expect("limits allow a workgroup");
            assert_eq!(chunk % 64, 0);
            assert!(chunk > 0);
            assert!((chunk / 64) as u32 <= groups);
            assert!((chunk * 4) as u64 <= binding);
            assert!((chunk * 4) as u64 <= max_buffer);
        }
    }

    #[test]
    fn vram_chunk_bytes_respects_device_limits_without_floors() {
        // Metal/Vulkan-typical dispatch cap: 65535 groups x 256 bytes is
        // just under 16 MiB, so the power-of-two chunk drops to 8 MiB.
        assert_eq!(vram_chunk_bytes(128 * 1024 * 1024, 65535, 256 * 1024 * 1024), Some(8 * 1024 * 1024));
        // A binding cap below the old 4 MiB floor is honoured, not overridden.
        assert_eq!(vram_chunk_bytes(3 * 1024 * 1024, 65535, 256 * 1024 * 1024), Some(2 * 1024 * 1024));
        // The max_buffer_size cap wins.
        assert_eq!(vram_chunk_bytes(128 * 1024 * 1024, 65535, 1024 * 1024), Some(1024 * 1024));
        // One workgroup exactly.
        assert_eq!(vram_chunk_bytes(256, 1, 256), Some(256));
        // Insufficient caps yield no chunk instead of a fabricated one.
        assert_eq!(vram_chunk_bytes(0, 65535, 256 * 1024 * 1024), None);
        assert_eq!(vram_chunk_bytes(128 * 1024 * 1024, 0, 256 * 1024 * 1024), None);
        assert_eq!(vram_chunk_bytes(128 * 1024 * 1024, 65535, 0), None);
        assert_eq!(vram_chunk_bytes(255, 65535, 256 * 1024 * 1024), None);
        assert_eq!(vram_chunk_bytes(256, 65535, 255), None);
    }

    #[test]
    fn compute_word_count_must_be_a_workgroup_multiple() {
        assert!(validate_compute_words(64).is_ok());
        assert!(validate_compute_words(1024).is_ok());
        for words in [0usize, 1, 63, 65, 100, 1023] {
            assert!(matches!(validate_compute_words(words), Err(ComputeError::Failed(_))), "{words}");
        }
    }

    #[test]
    fn dispatched_prefix_words_covers_only_dispatched_workgroups() {
        assert_eq!(dispatched_prefix_words(1024, 0), 0);
        assert_eq!(dispatched_prefix_words(1024, 1), 64);
        assert_eq!(dispatched_prefix_words(1024, 4), 256);
        assert_eq!(dispatched_prefix_words(1024, 16), 1024);
        // Never beyond the chunk, even if the budget overshoots it.
        assert_eq!(dispatched_prefix_words(1024, 100), 1024);
        assert_eq!(dispatched_prefix_words(192, 2), 128);
    }

    #[test]
    fn hardware_adapter_sweeps_multiple_vram_chunks() {
        // 256 MiB held as simultaneous chunks (the sweep shape), one pass.
        let Some(adapter) = discover_adapters().into_iter().find(|a| !a.software) else {
            return; // CI runners without a GPU: nothing to verify.
        };
        let mut progress = |_units: u64, _errors: u64, _phase: &str| {};
        let zero = run_vram_sweep(
            Some(&adapter.handle),
            0,
            "VRAM sweep",
            Some(1),
            true,
            &AtomicBool::new(false),
            Some(Instant::now() + Duration::from_secs(5)),
            &mut progress,
        );
        assert!(matches!(zero, Err(ComputeError::Failed(_))), "zero-size sweep must fail cleanly");
        let outcome = run_vram_sweep(
            Some(&adapter.handle),
            256 * 1024 * 1024,
            "VRAM sweep",
            Some(1),
            true,
            &AtomicBool::new(false),
            Some(Instant::now() + Duration::from_secs(60)),
            &mut progress,
        );
        match outcome {
            Ok(outcome) => {
                assert_eq!(outcome.verified, 1, "{}", outcome.detail);
                assert_eq!(outcome.error_count, 0, "{}", outcome.detail);
                assert!(outcome.mismatch.is_none(), "{}", outcome.detail);
                assert!(outcome.detail.contains("256 MiB"), "{}", outcome.detail);
            }
            Err(ComputeError::Unavailable(reason)) => {
                assert!(!reason.is_empty());
            }
            Err(ComputeError::Failed(reason)) => panic!("VRAM sweep failed: {reason}"),
        }
    }

    #[test]
    fn hardware_adapter_renders_and_verifies_frames() {
        let Some(adapter) = discover_adapters().into_iter().find(|a| !a.software) else {
            return; // CI runners without a GPU: nothing to verify.
        };
        let mut progress = |_units: u64, _errors: u64, _phase: &str| {};
        let outcome = run_render_stress(
            Some(&adapter.handle),
            "3D Render · adaptive",
            Some(2),
            true,
            &AtomicBool::new(false),
            Some(Instant::now() + Duration::from_secs(60)),
            &mut progress,
        );
        match outcome {
            Ok(outcome) => {
                assert_eq!(outcome.verified, 2, "{} mismatch={:?}", outcome.detail, outcome.mismatch);
                assert_eq!(outcome.error_count, 0, "{}", outcome.detail);
                assert!(outcome.mismatch.is_none(), "{} mismatch={:?}", outcome.detail, outcome.mismatch);
                assert!(outcome.detail.contains("3D render"), "{}", outcome.detail);
            }
            Err(ComputeError::Unavailable(reason)) => {
                assert!(!reason.is_empty());
            }
            Err(ComputeError::Failed(reason)) => panic!("3D render failed: {reason}"),
        }
    }
}
