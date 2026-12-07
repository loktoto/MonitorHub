<div align="center">

# Monitor Hub

**See what your PC is doing, down to the component.**

Monitor CPU, GPU, memory and storage locally. Compare sensor history, run supervised stability checks and export a redacted diagnostic report from one desktop app. Built in Rust for Windows, macOS and Linux.

[![Interface](https://img.shields.io/badge/Interface-Carbon-10b981)](docs/TESTING.md)
[![License](https://img.shields.io/badge/License-MIT-blue)](LICENSE)
[![CI](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml)

[Get started](#get-started) · [Features](#what-you-can-do) · [Screenshots](#screenshots) · [繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [Support](#support-the-project)

[Español](docs/i18n/es.md) · [Français](docs/i18n/fr.md) · [Deutsch](docs/i18n/de.md) · [日本語](docs/i18n/ja.md) · [한국어](docs/i18n/ko.md) · [Português (Brasil)](docs/i18n/pt-BR.md)

[![Source ZIP](https://img.shields.io/badge/Download-Source%20ZIP-2563eb)](https://codeload.github.com/loktoto/MonitorHub/zip/refs/heads/main) [![Release downloads](https://img.shields.io/badge/Download-Releases-475569)](https://github.com/loktoto/MonitorHub/releases)

</div>

The Carbon interface gives you a compact view for everyday monitoring and an expanded view for diagnostics. Each reading stays with the component it describes. [Check what your platform can report](docs/COMPATIBILITY.md) and [verify build status for the revision you want](docs/TESTING.md).

## Choose your path

| I want to... | Start here |
| --- | --- |
| Find a ready-to-run build | [Releases](#get-started) |
| Export information for a support ticket | [Redacted CLI report](#headless-cli-hardware-audit-it-support--automation) |
| Download the source | [Source ZIP](https://codeload.github.com/loktoto/MonitorHub/zip/refs/heads/main) |
| Learn the interface | [Visual walkthrough](docs/SCREENSHOTS.md) |
| Build or contribute | [Developer guide](docs/DEVELOPMENT.md) |
| Check upcoming milestones | [Roadmap](docs/ROADMAP.md) |

## Screenshots

See the [user guide](docs/USER_GUIDE.md) and [visual walkthrough](docs/SCREENSHOTS.md) for the current Carbon navigation and per-component hardware views.

Captured from Monitor Hub on macOS. The Stability Checks screenshot shows the idle setup, not a running test.

![Monitor Hub overview screenshot](docs/images/monitor-hub/overview.jpg)

| Thermal monitoring | Manual checks |
| --- | --- |
| ![Thermals and sensor history](docs/images/monitor-hub/thermals.jpg) | ![Stability Checks setup](docs/images/monitor-hub/stability.jpg) |

## What you can do

| Feature | What it does |
| --- | --- |
| Live monitor | Hardware-grouped sensor tree (CPU, GPU, Memory, Storage, Motherboard, Battery, Network), 4-card vitals strip, liquid logical-core grid, and instant click-to-plot sensor inspector |
| Processor (CPU) | Direct CPUID microarchitecture codename & lithography, socket, stepping, BCLK, full L1I/L1D/L2/L3 cache hierarchy & associativity, all instruction sets, live per-core boost clocks, and per-core / die temperatures |
| Graphics (GPU) | Live GPU die temperature, **Hot Spot temperature**, fan tachometer RPM & duty %, core voltage (mV), power draw & limits, graphics/SM/memory/video clocks, live VRAM bar (NVML/NVAPI + native Windows PDH GPU Engine & Adapter Memory for AMD/Intel/NVIDIA), VRAM type (GDDR6/GDDR6X/GDDR7/HBM), bus width, VRAM vendor, bandwidth, CUDA cores, PCIe Gen/Width, VBIOS, and API limits |
| Memory (RAM) | Visual multi-DIMM topology, channel mode (Single/Dual/Quad), brand/manufacturer, model/part number, rank (1R/2R), rated vs. configured MT/s & real bus clock, configured voltage, ECC status, physical + swap usage, and DIMM thermal sensors |
| Storage | Physical drive brand, model, protocol (NVMe/SATA), NAND flash architecture (SLC/MLC/3D TLC/3D QLC), controller, DRAM cache, form factor, TRIM, firmware, live drive temperatures, zero-admin NVMe S.M.A.R.T. health (remaining life %, wear, spare, TBW, power-on hours, cycles, unsafe shutdowns, media errors), mounted volumes, drive benchmark, and optional `smartctl` reader |
| Motherboard & Peripherals | Mainboard vendor/model, chipset, BIOS/UEFI, TPM, EDID attached displays (brand, model, physical diagonal size), audio devices, motherboard/VRM/chassis cooling sensors, dedicated Network page with physical NICs + live RX/TX + TCP reachability, Bluetooth, and virtualized OS driver table |
| Thermals & Alerts | Current and session min/max/average readings grouped strictly by hardware domain, multi-sensor chart comparison (up to 4 sensors), sustained advisory thresholds, and CSV exports |
| Stress Lab | Manual supervised CPU (Integer ALU / FP64 FMA / Cache Blend), Memory, isolated GPU compute (native Direct3D 11 Compute on Windows, Metal/Vulkan on macOS/Linux), File I/O, and combined CPU + Memory verification checks with thermal auto-stop |
| Frame analysis | Offline frame-time CSV analysis for displayed FPS, 1% lows, 99th-percentile frame time, and CPU/GPU busy times |
| Reports, CLI & Localization | Full **English / 繁體中文 / 简体中文** UI, headless CLI hardware audit (`--export-system`), Text/JSON system and check reports with optional redaction, side-by-side run comparison, session CSV logging, compact/expanded layouts, and an optional always-on-top floating HUD |

Hardware coverage depends on OS, drivers, permissions, and physical sensors. Missing sensors are shown honestly as unavailable rather than invented. See [platform compatibility](docs/COMPATIBILITY.md).

## Get started

No account or cloud service is needed to run the app. No stress check starts automatically. Source archives are not ready-to-run packages: use a matching binary or build the source yourself.

Download the matching portable archive (`windows-x64`, `windows-arm64`, `macos-x64`, `macos-arm64`, `linux-x64`, or `linux-arm64`) from [GitHub Releases](https://github.com/loktoto/MonitorHub/releases), verify its digest against `SHA256SUMS.txt`, and extract it to run `monitor-hub` (`monitor-hub.exe` on Windows). Release packages are unsigned and unnotarized portable builds; see [release verification](docs/RELEASING.md#verify-a-downloaded-package). You can also build directly from source or inspect `verified-preview-bundle` artifacts on the [Preview packages workflow](https://github.com/loktoto/MonitorHub/actions/workflows/release-preview.yml).
Existing releases keep their original filenames. New builds use `monitor-hub` (`monitor-hub.exe` on Windows). Existing preferences are read if no Monitor Hub settings exist; the original settings file is left untouched.

### Build from source

Install Rust 1.88 or newer and the platform prerequisites in the [developer guide](docs/DEVELOPMENT.md).

```sh
git clone https://github.com/loktoto/MonitorHub.git
cd MonitorHub
cargo run --release --locked
```

### Headless CLI hardware audit (IT Support & automation)

Monitor Hub also supports non-interactive CLI hardware audits without opening a desktop window (reports never overwrite existing files):

```sh
# Export redacted JSON hardware & live sensor audit
monitor-hub --export-system hardware-audit.json

# Export redacted plain text instead
monitor-hub --export-system hardware-audit.txt

# Version & help
monitor-hub --version
monitor-hub --help
```

Use `--no-redact` only for a local report that needs full device details; review the file before sharing it.

### First session

1. Open **Overview** and let the hardware-grouped sensor tree and vitals populate.
2. Inspect **CPU**, **GPU**, **Memory**, **Storage**, **Board**, **Network**, and **Thermals** for full per-component specifications and live telemetry.
3. If needed, run a short manually supervised check in **Stress Lab** and stop anytime with `Esc`.
4. Export a redacted system report, check summary, or telemetry CSV from **Reports** or **Thermals**.

[Full user guide](docs/USER_GUIDE.md) · [Platform limitations](docs/COMPATIBILITY.md)

## How it works

```mermaid
flowchart LR
 A[Local OS, CPUID, NVAPI/NVML & Storage IOCTL] --> B[Hardware-Domain Telemetry & Specs]
 B --> C[Carbon Desktop UI / History / Alerts]
 D[User-Selected Manual Check] --> E[Bounded Verification Worker]
 E --> C
 C --> F[Local Reports & CSV Exports]
```

The native Rust/egui desktop application reads documented local OS, CPUID, GPU driver, and storage interfaces directly, classifies every reading under its owning hardware domain, and runs optional user-initiated stability checks separately from telemetry.

## Documentation

| I want to... | Start here |
| --- | --- |
| Learn the app | [User guide](docs/USER_GUIDE.md) |
| Check platform support | [Compatibility](docs/COMPATIBILITY.md) |
| Build or contribute | [Development](docs/DEVELOPMENT.md) · [Contributing](CONTRIBUTING.md) |
| Understand validation | [Testing and release status](docs/TESTING.md) |
| Browse the code | [Source](https://github.com/loktoto/MonitorHub) · [Architecture](docs/architecture.md) |
| Report a bug or request a feature | [Issues](https://github.com/loktoto/MonitorHub/issues/new/choose) |
| Report a security concern | [Security](SECURITY.md) |

## Support the project

If Monitor Hub helps you, consider a star, feedback, translation, code contribution, or voluntary donation.

☕ **[Buy me a coffee](docs/support/README.md)** — PayMe, FPS, Binance Pay, and network-specific cryptocurrency. Donations do not unlock features.

[Star on GitHub](https://github.com/loktoto/MonitorHub) · [Contribute](CONTRIBUTING.md)

## Safety and privacy

Stress tests generate heat, increase power usage, and can reveal system instability; storage benchmarks and write tests consume flash write endurance. Supervise checks and stop immediately if temperatures or system behavior are abnormal. Optional thermal auto-stop relies on reported readings and is not a substitute for firmware hardware protection. Reports may contain hardware IDs, serial numbers, or file paths; keep redaction enabled before sharing.

[Monitor Hub MIT License](LICENSE) · [Bundled PawnIO module notices](assets/pawnio/README.md) · [Project status](docs/TESTING.md) · [Community conduct](CODE_OF_CONDUCT.md) · [Release process](docs/RELEASING.md) · [Documentation index](docs/README.md)
