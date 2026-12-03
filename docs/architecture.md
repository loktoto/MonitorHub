# Architecture

Hardware Hub is a single-binary, zero-telemetry-upload Rust desktop application built on `eframe`/`egui` with strict separation between background hardware collection, UI rendering, and bounded manual verification workers.

## Data Flow & Threading

- **UI Thread (`src/main.rs`, `src/ui/`)**: Renders immutable `Arc<Snapshot>` and `Arc<SystemSpecs>` references each frame without blocking on OS, GPU, or storage I/O. Every hardware reading is routed to its owning subsystem page (`CPU`, `GPU`, `Memory`, `Storage`, `Board`, `Network`, `Bluetooth`, `Drivers`, `Thermals`).
- **Telemetry Sampler (`src/telemetry.rs`, `src/sensors/`)**: Runs on a dedicated worker with a user-configurable atomic interval (`250 ms`–`5000 ms`). It refreshes `sysinfo` load/memory/swap/disks/networks, reads platform sensors (AppleSMC via IOKit on macOS, `/sys/class/hwmon` on Linux, ACPI + optional local read-only bridges on Windows), queries NVIDIA NVML + dynamic `nvapi64.dll` (GPU Die, Hot Spot, fan RPM/duty, core voltage, VRAM specs, CUDA cores, PCIe link), reads Windows PDH live boost clocks, and polls zero-admin Windows Storage IOCTL (`IOCTL_STORAGE_QUERY_PROPERTY`) for live NVMe drive temperatures and S.M.A.R.T. Health Log (`0x02`). Every reading carries a `HardwareDomain` (`Cpu`, `Gpu`, `Memory`, `Storage`, `Motherboard`, `Battery`, `Network`, `Other`) and neutral provenance tag.
- **Static Hardware Inventory (`src/specs.rs`, `src/storage_db.rs`)**: Runs once at startup on a background thread (with versioned local JSON cache), combining direct x86/x86_64 CPUID probing (codename, lithography, L1I/L1D/L2/L3 caches, associativity, instruction sets), OS firmware/SMBIOS/EDID/driver queries, JEDEC RAM manufacturer decoding, EDID monitor PNP decoding, chipset inference, and verified storage flash/controller specs (`SLC`/`MLC`/`3D TLC`/`3D QLC`).
- **Bounded Stress & Benchmark Workers (`src/stress.rs`, `src/diskbench.rs`)**: Run only on explicit user action with atomic cancellation, strict memory/file ceilings, optional sustained thermal auto-stop, and an isolated subprocess for GPU compute verification.

## Data Honesty & Safety Boundaries

- Missing sensors or unsupported platform fields remain visibly omitted (`—` / unavailable) rather than estimated or zero-filled.
- No kernel drivers are installed, no hardware registers are written (read-only telemetry only — no fan curve, clock, or voltage overrides), and no data is sent over the network.
- Dependencies are pinned in `Cargo.lock`: `eframe`/`egui` (MIT OR Apache-2.0), `wgpu` (MIT OR Apache-2.0), `sysinfo` (MIT), `nvml-wrapper` (MIT), `pollster` (MIT OR Apache-2.0), `serde`/`serde_json` (MIT OR Apache-2.0), `csv` (MIT OR Unlicense), `ttf-parser` (MIT OR Apache-2.0).
