# Architecture

[Project home](../README.md) · [Documentation](README.md) · [Developer guide](DEVELOPMENT.md)

Monitor Hub is a native Rust desktop application. Telemetry collection, interface rendering and manual checks have separate paths. The reporting CLI can run without starting a graphical window.

```mermaid
flowchart LR
  OS[OS and hardware interfaces] --> S[Background telemetry and inventory]
  S --> D[Local snapshots]
  D --> UI[Compact and Full views]
  D --> H[History, alerts and CSV]
  D --> R[Text and JSON reports]
  User[User starts a check] --> W[Bounded verification worker]
  W --> UI
  W --> R
```

## Stack and source map

| Area | Implementation | Start reading |
| --- | --- | --- |
| Native interface | Rust 2021; egui and egui_glow, with winit and glutin for windows and graphics contexts | [Cargo.toml](../Cargo.toml) · [src/main.rs](../src/main.rs) · [src/ui/](../src/ui/) |
| Live readings | sysinfo covers common system metrics. Platform collectors add available OS and device readings. Background sampling publishes snapshots for the UI. | [src/telemetry.rs](../src/telemetry.rs) · [sensor adapters](../src/sensors/) |
| Hardware inventory | CPU and platform-specific inventory queries are kept separate from live sampling. A local cache can retain discovered inventory. | [src/specs.rs](../src/specs.rs) · [src/settings.rs](../src/settings.rs) |
| Manual checks | CPU, memory, GPU and file I/O checks start on explicit user action. Workers support cancellation; thermal auto-stop is optional and depends on available readings. | [src/stress.rs](../src/stress.rs) · [src/diskbench.rs](../src/diskbench.rs) |
| GPU check backends | Native Direct3D 11 compute on Windows; wgpu Metal on macOS and Vulkan/GL paths on Linux, subject to adapter support. These are separate from the desktop rendering backend. | [src/gpu_backend.rs](../src/gpu_backend.rs) |
| Files, reports and CLI | Serde/serde_json for structured data, csv for telemetry and import, Text/JSON reports with default CLI redaction and no overwrite | [src/system_report.rs](../src/system_report.rs) · [src/logging.rs](../src/logging.rs) · [src/frames.rs](../src/frames.rs) |

## Local data and boundaries

- Missing or unsupported sensor readings are marked unavailable. Platform integrations depend on hardware, drivers and permissions.
- Monitoring does not tune clocks, fans or voltages. Some optional Windows sensor integrations rely on [user-installed drivers](../assets/pawnio/README.md); the app does not install them as part of routine monitoring.
- There is no telemetry upload. If you explicitly run the [TCP reachability check](../src/netcheck.rs), it opens a connection to the selected destination. Reports and CSV files are local until you share them.
- A successful build, a rendered example, a supervised stress check and a native button-by-button test each prove different things. See the [testing record](TESTING.md) for the scope of the available evidence.

## Build and release engineering

[Cargo.lock](../Cargo.lock) pins dependency resolution. The [CI workflow](../.github/workflows/ci.yml) is configured for formatting, strict Clippy, locked tests on its OS matrix, and a check with the declared minimum Rust version (1.88). The [production packaging workflow](../.github/workflows/release.yml) builds and verifies artifacts separately. [Release verification](RELEASING.md) explains checksums and what the published assets actually contain.
