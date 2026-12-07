<div align="center">

# Monitor Hub

**From a live hardware reading to a report you can share.**

Monitor CPU, GPU, memory and storage locally. Keep a compact view open, dig into a suspicious reading in Full, and export a redacted report without creating an account.

[![Latest release](https://img.shields.io/badge/Release-v1.0.0-16855b)](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)
[![CI](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml)

[**Download for Windows x64**](https://github.com/loktoto/MonitorHub/releases/download/v1.0.0/monitor-hub-windows-x64.zip) · [Quick start](#get-started) · [Why Monitor Hub?](#why-monitor-hub) · [Documentation](docs/README.md)

[繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [Español](docs/i18n/es.md) · [Français](docs/i18n/fr.md) · [Deutsch](docs/i18n/de.md) · [日本語](docs/i18n/ja.md) · [한국어](docs/i18n/ko.md) · [Português (Brasil)](docs/i18n/pt-BR.md)

</div>

## Why Monitor Hub?

**Our clearest win: script a redacted Windows support report without a paid tier.** Run `monitor-hub --export-system triage.json` without opening a window. Monitor Hub redacts supported sensitive fields by default and refuses to overwrite an existing file. [HWiNFO’s Windows 64/ARM64 license matrix](https://www.hwinfo.com/licenses/) puts automatic command-line reports in Pro; HWiNFO still has strong manual reporting and hardware inventory.

**Use it when you need to explain what happened, not just watch a number change.** For example, if the machine slows down under load, start with Compact, open Full to compare the relevant sensor history, and then share a local diagnostic report. You don't need to switch apps to go from observation to evidence.

| What you're doing | Where to start |
| --- | --- |
| Watch temperatures or utilization without taking up the screen | **Compact** shows key readings; **Full** opens component details, history and comparisons. |
| Troubleshoot a machine or collect details for a support request | Export redacted **Text or JSON**, from the app or from the command line without opening a window. Export sensor telemetry to **CSV** when you need a time series. |
| Check stability or review frame pacing | Run a **supervised, manual check** only when needed, or inspect an existing frame-time CSV. Monitor Hub does not capture FPS in-game. |

[Where Monitor Hub wins, and when to pick another tool](docs/CHOOSING_A_TOOL.md) · [Explore all features](docs/USER_GUIDE.md)

## Get started

[v1.0.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0) ships a **Windows x64 portable ZIP** (about 1.6 MB). No installer or account is required. The source archives on GitHub are not executables.

1. Download [monitor-hub-windows-x64.zip](https://github.com/loktoto/MonitorHub/releases/download/v1.0.0/monitor-hub-windows-x64.zip) and [its SHA-256 checksum](https://github.com/loktoto/MonitorHub/releases/download/v1.0.0/SHA256SUMS-windows-x64.txt).
2. In PowerShell, run `Get-FileHash -Algorithm SHA256 .\monitor-hub-windows-x64.zip` and compare the result with the checksum file.
3. Extract the ZIP and run `monitor-hub.exe`. The portable build is unsigned; only use an archive you trust.

**macOS, Linux and Windows ARM64:** [build from source](#build-from-source). No v1.0.0 binaries for those targets are published alongside the Windows x64 ZIP. Sensor coverage depends on [hardware, OS and permissions](docs/COMPATIBILITY.md). See [platform availability](docs/reference/README.md) for what is published and what still requires a source build.

### Build from source

Install Rust 1.88 or newer and the platform prerequisites in the [developer guide](docs/DEVELOPMENT.md).

```sh
git clone https://github.com/loktoto/MonitorHub.git
cd MonitorHub
cargo run --release --locked
```

### Export a report without opening the app

```sh
monitor-hub --export-system hardware-audit.json
monitor-hub --export-system hardware-audit.txt
```

The CLI redacts sensitive fields by default and refuses to overwrite an existing file. Use `monitor-hub.exe` on Windows.

## Screenshots

[![Monitor Hub Full Overview showing live CPU, GPU, memory and temperature readings on Intel macOS](docs/images/monitor-hub/v1.0.0/macos-intel/full-overview.png)](docs/SCREENSHOTS.md#v100-intel-macos-app-captures)

| Compact Overview | Thermals & Alerts |
| --- | --- |
| [![Compact Overview in the native Monitor Hub window on Intel macOS](docs/images/monitor-hub/v1.0.0/macos-intel/compact-overview.png)](docs/SCREENSHOTS.md#compact-overview) | [![Native Thermals view showing current temperature and sensor history on Intel macOS](docs/images/monitor-hub/v1.0.0/macos-intel/thermal.png)](docs/SCREENSHOTS.md#thermals--alerts) |

Captured from the running app built from [v1.0.0 source](https://github.com/loktoto/MonitorHub/commit/5b2897ec6cf1b5a202cb5a7e5a58048a52b50086) on Intel macOS. The [full gallery](docs/SCREENSHOTS.md) includes the idle Stress Lab and separately labeled interface renders with sample data. Sensor availability varies by device.

## How it’s built

- **Native desktop:** Rust (minimum 1.88), [egui](https://github.com/emilk/egui) for the interface, and platform-specific windowing and graphics backends. No browser wrapper is required.
- **Local data path:** background jobs collect sensor and inventory data; the UI consumes snapshots. Unavailable readings stay marked as unavailable instead of being estimated.
- **Reproducible build inputs:** [Cargo.lock](Cargo.lock), [CI format and lint checks, locked tests, and minimum-Rust checks](.github/workflows/ci.yml), plus a [separate release workflow](.github/workflows/release.yml) for building and verifying packages. Configured targets are not the same as published packages or tested hardware.

[Architecture and source map](docs/architecture.md) · [Testing evidence](docs/TESTING.md) · [How releases are verified](docs/RELEASING.md)

## Documentation and contributions

[Use Monitor Hub](docs/use/README.md) · [Platform reference](docs/reference/README.md) · [Develop](docs/development/README.md) · [Release evidence](docs/project/README.md) · [Report a bug](https://github.com/loktoto/MonitorHub/issues/new/choose) · [Security](SECURITY.md)

Stress checks are opt-in. Supervise them, stop if readings or system behavior are abnormal, and review exported files before sharing. [Safety and limits](docs/USER_GUIDE.md)

[MIT License](LICENSE) · [Bundled module notices](assets/pawnio/README.md) · [Buy me a coffee (optional)](docs/support/README.md)
