<div align="center">

# Monitor Hub

**Live hardware monitoring and local diagnostics, in one desktop app.**

See CPU, GPU, memory and storage at a glance. Expand into component details, sensor history and redacted reports when you need to troubleshoot. No account or cloud service required.

[![Latest release](https://img.shields.io/badge/Release-v1.0.0-16855b)](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)
[![CI](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml)

[**Download for Windows x64**](https://github.com/loktoto/MonitorHub/releases/download/v1.0.0/monitor-hub-windows-x64.zip) · [Get started](#get-started) · [Features](#what-you-can-do) · [Screenshots](#screenshots)

[繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [Español](docs/i18n/es.md) · [Français](docs/i18n/fr.md) · [Deutsch](docs/i18n/de.md) · [日本語](docs/i18n/ja.md) · [한국어](docs/i18n/ko.md) · [Português (Brasil)](docs/i18n/pt-BR.md)

</div>

**Compact** keeps the readings you check most within reach. **Full** opens the detailed hardware and diagnostics views. Both are built into the same desktop app; Carbon is the name of the interface design, not a separate download.

## Choose your path

| I want to... | Start here |
| --- | --- |
| Launch the portable Windows x64 build | [Download and verify](#get-started) |
| Export information for a support ticket | [Redacted CLI report](#headless-cli-hardware-audit-it-support--automation) |
| Download the source | [Source ZIP](https://codeload.github.com/loktoto/MonitorHub/zip/refs/heads/main) |
| Learn the interface | [Visual walkthrough](docs/SCREENSHOTS.md) |
| Build on macOS, Linux or Windows ARM64 | [Build from source](#build-from-source) |
| Check upcoming milestones | [Roadmap](docs/ROADMAP.md) |

## Screenshots

[![Monitor Hub Full Overview showing live CPU, GPU, memory and temperature readings on Intel macOS](docs/images/monitor-hub/v1.0.0/macos-intel/full-overview.png)](docs/SCREENSHOTS.md#v100-intel-macos-app-captures)

| Compact Overview | Thermals & Alerts |
| --- | --- |
| [![Compact Overview in the native Monitor Hub window on Intel macOS](docs/images/monitor-hub/v1.0.0/macos-intel/compact-overview.png)](docs/SCREENSHOTS.md#compact-overview) | [![Native Thermals view showing current temperature and sensor history on Intel macOS](docs/images/monitor-hub/v1.0.0/macos-intel/thermal.png)](docs/SCREENSHOTS.md#thermals--alerts) |

Captured from the running app built from [v1.0.0 source](https://github.com/loktoto/MonitorHub/commit/5b2897ec6cf1b5a202cb5a7e5a58048a52b50086) on Intel macOS. The [full gallery](docs/SCREENSHOTS.md) includes the idle Stress Lab and separately labeled interface renders with sample data. Sensor availability varies by device.

## What you can do

| Goal | What Monitor Hub gives you |
| --- | --- |
| Check load at a glance | Compact vitals, component-grouped readings and an optional floating HUD. |
| Find out what hardware is installed | CPU, GPU, memory, storage, motherboard, networking, Bluetooth and driver details where available. |
| Track a heat or performance issue | Compare up to four available sensors, review session history, set advisory alerts and record telemetry to CSV. |
| Run a supervised stability check | Manually start CPU, memory, GPU, file I/O or combined CPU + memory checks. Use Stop or Esc to end the check. Nothing starts automatically. |
| Review frame pacing | Import a frame-time CSV to inspect FPS, 1% lows and percentile frame times. This is offline analysis, not live in-game FPS capture. |
| Share a diagnostic report | Export local Text or JSON reports and telemetry CSV. CLI reports redact sensitive details by default and never overwrite existing files. |
| Change the interface language | English, 繁體中文 and 简体中文 for navigation and common UI. Detailed controls and reports may remain in English. |

[User guide](docs/USER_GUIDE.md) · [Per-platform sensor and driver support](docs/COMPATIBILITY.md)

## Get started

[v1.0.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0) currently publishes one ready-to-run asset: the **Windows x64 portable ZIP**. No installer or account is required. The source archives on GitHub are not executables.

1. Download [monitor-hub-windows-x64.zip](https://github.com/loktoto/MonitorHub/releases/download/v1.0.0/monitor-hub-windows-x64.zip) and [its SHA-256 checksum](https://github.com/loktoto/MonitorHub/releases/download/v1.0.0/SHA256SUMS-windows-x64.txt).
2. In PowerShell, run `Get-FileHash -Algorithm SHA256 .\monitor-hub-windows-x64.zip` and compare the result with the checksum file.
3. Extract the ZIP and run `monitor-hub.exe`. The portable build is unsigned; only use an archive you trust.

**macOS, Linux and Windows ARM64:** build from source below. These are build targets, not additional binaries published in the v1.0.0 release. For sensor limitations and verification evidence, see the [compatibility matrix](docs/COMPATIBILITY.md) and [testing notes](docs/TESTING.md).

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
2. Inspect **CPU**, **GPU**, **Memory**, **Storage**, **Board**, **Network**, and **Thermals** for the specifications and live readings your hardware exposes.
3. If needed, run a short manually supervised check in **Stress Lab** and stop anytime with `Esc`.
4. Export a redacted system report, check summary, or telemetry CSV from **Reports** or **Thermals**.

[Full user guide](docs/USER_GUIDE.md) · [Platform limitations](docs/COMPATIBILITY.md)

## How it works

```mermaid
flowchart LR
 A[Local OS, CPUID, NVAPI/NVML & Storage IOCTL] --> B[Hardware-Domain Telemetry & Specs]
 B --> C[Desktop UI / History / Alerts]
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
