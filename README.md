<div align="center">

# Monitor Hub

**See what your hardware is doing. Find out why. Take action.**

A free, open-source desktop hardware monitor, system inspector and stability test bench for Windows, macOS and Linux. Live sensors, detailed hardware specifications, thermal history, manual stress checks and privacy-aware reports — in one native app.

[![Release](https://img.shields.io/github/v/release/loktoto/MonitorHub)](https://github.com/loktoto/MonitorHub/releases/latest)
[![CI](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)

[**Download**](#get-started) · [Why Monitor Hub?](#why-monitor-hub) · [Features](#features) · [Screenshots](#screenshots) · [Engineering](#how-its-built) · [Docs](docs/README.md)

[繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [Español](docs/i18n/es.md) · [Français](docs/i18n/fr.md) · [Deutsch](docs/i18n/de.md) · [日本語](docs/i18n/ja.md) · [한국어](docs/i18n/ko.md) · [Português (Brasil)](docs/i18n/pt-BR.md)

[![Monitor Hub v1.0.1 — Full Overview on Windows x64 (AMD Ryzen)](docs/images/monitor-hub/v1.0.1/windows-ryzen/full-overview.jpg)](docs/SCREENSHOTS.md#v101-windows-x64-app-captures)

<sub>Actual v1.0.1 Windows capture on Ryzen 7 8745HS · system-wide readings, not app resource usage.</sub>

</div>

## Why Monitor Hub?

| Advantage | What it means for you |
| --- | --- |
| **One app, from monitoring to troubleshooting** | See live readings, inspect hardware specifications, compare thermal history, run a supervised stability check and export the results without switching tools. |
| **Native on three operating systems** | Six portable builds cover Windows, macOS and Linux on x64 and ARM64, with a shared desktop workflow. |
| **Small, portable downloads** | v1.0.1 archives range from 2.8 to 4.1 MB (decimal, rounded). Extract and run; no account or browser wrapper required. |
| **Your hardware data stays local** | No telemetry upload. Generate Text or JSON reports with sensitive fields redacted by default in the CLI; existing files are protected from overwrite. |
| **Free, scriptable and open source** | MIT-licensed application code, no paid feature tier. Automate a system report from the terminal without launching the interface. |
| **Designed for trustworthy readings** | Hardware-specific collectors, background sampling, explicit unavailable readings and read-only monitoring rather than guessed values or clock/voltage tuning. |

[More about our advantages](docs/CHOOSING_A_TOOL.md)

## Get started

**[v1.0.1](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.1) · Portable packages · [SHA-256 checksums](https://github.com/loktoto/MonitorHub/releases/download/v1.0.1/SHA256SUMS.txt)**

| Operating system | Intel / AMD (x64) | ARM64 |
| --- | --- | --- |
| Windows | [x64 ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.0.1/monitor-hub-windows-x64.zip) | [ARM64 ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.0.1/monitor-hub-windows-arm64.zip) |
| macOS | [Intel tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.0.1/monitor-hub-macos-x64.tar.gz) | [Apple silicon tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.0.1/monitor-hub-macos-arm64.tar.gz) |
| Linux | [x64 tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.0.1/monitor-hub-linux-x64.tar.gz) | [ARM64 tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.0.1/monitor-hub-linux-arm64.tar.gz) |

1. Download the archive for your OS and CPU architecture. Verify its checksum using the [verification guide](docs/RELEASING.md#verify-a-downloaded-package).
2. Extract the archive. Run `monitor-hub.exe` on Windows or `./monitor-hub` from the extracted directory on macOS/Linux.
3. Open Overview. Switch to Full for detailed inspection or Compact for everyday monitoring.

Packages are unsigned and unnotarized; do not bypass OS security for an untrusted binary. Sensor and runtime coverage depend on hardware, drivers, OS and permissions. [Compatibility](docs/COMPATIBILITY.md) · [All releases](https://github.com/loktoto/MonitorHub/releases) · [Source builds](#build-from-source).

## Features

| Workspace | What you can do |
| --- | --- |
| Overview & Compact | Monitor key CPU, GPU, memory, storage and system metrics; inspect live history and session statistics. |
| Hardware inspection | Explore CPU architecture and caches, GPU clocks and VRAM, memory modules, storage health, motherboard, displays and network adapters. |
| Thermals & Alerts | Compare up to four temperature sensors, configure advisory alerts and inspect recent trends. |
| Stress Lab | Manually run bounded CPU, RAM, GPU, file I/O and combined checks, with cancellation and optional thermal auto-stop. |
| Reports & Tools | Export Text/JSON system reports and results, record telemetry CSVs, compare runs and check network reachability. |

[Complete user guide](docs/USER_GUIDE.md) · [Sensor and driver coverage](docs/COMPATIBILITY.md)

## Screenshots

**Windows x64 · v1.0.1** — actual app captures on Ryzen 7 8745HS.

<table>
<tr><th width="32%">Compact Overview</th><th>Thermals &amp; Alerts</th></tr>
<tr><td align="center" valign="top"><a href="docs/SCREENSHOTS.md#v101-windows-x64-app-captures"><img src="docs/images/monitor-hub/v1.0.1/windows-ryzen/compact-overview.jpg" alt="Live CPU, GPU, memory, storage and temperature readings in the compact Windows workspace" width="300"></a></td><td align="center" valign="top"><a href="docs/SCREENSHOTS.md#v101-windows-x64-app-captures"><img src="docs/images/monitor-hub/v1.0.1/windows-ryzen/thermals.jpg" alt="Windows temperature history and advisory alerts" width="650"></a><br><strong>Stress Lab (idle)</strong><br><a href="docs/SCREENSHOTS.md#v101-windows-x64-app-captures"><img src="docs/images/monitor-hub/v1.0.1/windows-ryzen/stress-lab-idle.jpg" alt="Windows Stress Lab configuration before a manual check" width="650"></a></td></tr>
</table>

**macOS Intel · v1.0.0** — actual native capture from [source `5b2897e`](https://github.com/loktoto/MonitorHub/commit/5b2897ec6cf1b5a202cb5a7e5a58048a52b50086).

[![Native macOS Full Overview](docs/images/monitor-hub/v1.0.0/macos-intel/full-overview.png)](docs/SCREENSHOTS.md#v100-intel-macos-app-captures)

[All screenshots, including additional macOS views and separately labeled sample-data renders](docs/SCREENSHOTS.md). System load shown in the captures is not Monitor Hub's process CPU usage; Stress Lab is idle, not a completed stress test. Sensor availability varies by device.

## Export a report without opening the app

```sh
monitor-hub --export-system hardware-audit.json
monitor-hub --export-system hardware-audit.txt
```

Use `monitor-hub.exe` on Windows, or prefix with `./` when invoking the extracted executable on macOS/Linux. The CLI redacts supported sensitive fields by default and refuses to overwrite an existing file.

## How it's built

| Engineering layer | Technology and design |
| --- | --- |
| Core | Rust 2021 (MSRV 1.88), modular collectors, background telemetry snapshots |
| Native UI | egui, egui_glow, winit, glutin; OS-specific graphics contexts |
| GPU diagnostics | Direct3D 11 on Windows; wgpu / Metal on macOS; wgpu Vulkan/GL paths on Linux |
| Hardware integrations | sysinfo, CPUID, WMI/PDH, DXGI, NVAPI/NVML, AppleSMC/IOKit, Linux sysfs/hwmon; availability varies by platform |
| Data and exports | Serde, serde_json, CSV; local reports, history and redaction |
| Build and quality | Cargo.lock, size-optimized release profile with LTO, rustfmt, strict Clippy, locked tests, minimum-Rust check, six-target release packaging and SHA-256 verification |

[Source manifest](Cargo.toml) · [Architecture & source map](docs/architecture.md) · [CI workflow](.github/workflows/ci.yml) · [Release workflow](.github/workflows/release.yml) · [Testing evidence](docs/TESTING.md)

### Build from source

Install Rust 1.88 or newer and the [platform prerequisites](docs/DEVELOPMENT.md).

```sh
git clone https://github.com/loktoto/MonitorHub.git
cd MonitorHub
cargo run --release --locked
```

## Documentation and contributions

| I want to… | Start here |
| --- | --- |
| Install and use the app | [User documentation](docs/use/README.md) |
| Check platform support or CLI commands | [Reference](docs/reference/README.md) |
| Understand the code or contribute | [Developer documentation](docs/development/README.md) |
| Review release quality or roadmap | [Project documentation](docs/project/README.md) |
| Report a bug or request a feature | [GitHub Issues](https://github.com/loktoto/MonitorHub/issues/new/choose) · [Contributing](CONTRIBUTING.md) |
| Report a security issue | [Security policy](SECURITY.md) |

Stress checks are opt-in; supervise them and stop on abnormal behavior. Review exported files before sharing. [Safety and usage](docs/USER_GUIDE.md).

[MIT License](LICENSE) · [Third-party module notices](assets/pawnio/README.md) · [Buy me a coffee (optional)](docs/support/README.md)
