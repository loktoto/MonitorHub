<div align="center">

<img src="assets/logo.svg" alt="Monitor Hub logo" width="96" height="96">

# Monitor Hub

**See what your hardware is doing. Find out why. Take action.**

A free, open-source desktop hardware monitor, system inspector and stability test bench for Windows, macOS and Linux — live sensors, deep hardware specifications, thermal history and *verified* stress tests in one native app. No account, no telemetry upload, no paid tier.

[![Release](https://img.shields.io/github/v/release/loktoto/MonitorHub)](https://github.com/loktoto/MonitorHub/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/loktoto/MonitorHub/total)](https://github.com/loktoto/MonitorHub/releases)
[![CI](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.89+](https://img.shields.io/badge/rust-1.89%2B-orange.svg)](Cargo.toml)

[Download](#download) · [Screenshots](#screenshots) · [Features](#features) · [Stress Lab](#stress-lab-verified-workloads) · [Performance](#performance) · [CLI](#headless-cli) · [Build from source](#build-from-source) · [Docs](docs/README.md)

[繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [Español](docs/i18n/es.md) · [Français](docs/i18n/fr.md) · [Deutsch](docs/i18n/de.md) · [日本語](docs/i18n/ja.md) · [한국어](docs/i18n/ko.md) · [Português (Brasil)](docs/i18n/pt-BR.md) · [Русский](docs/i18n/ru.md)

[![Monitor Hub — System overview with live CPU, GPU, memory and sensor readings](docs/images/monitor-hub/main/overview-full.png)](docs/SCREENSHOTS.md#current-main-build-december-2026)

<sub>Current <code>main</code> build on Windows · AMD Ryzen 7 3700X + NVIDIA RTX 2080 Ti · system-wide readings, not app resource usage. <a href="docs/SCREENSHOTS.md">All screenshots</a></sub>

</div>

## Why Monitor Hub?

| | |
| --- | --- |
| **One app, from monitoring to troubleshooting** | Live readings, detailed specs, thermal history, supervised stability checks and exportable reports — without switching between five tools. |
| **Verified, not vibes** | Stress workloads check every result against expected values and report exact mismatches (offset, expected vs actual), so a "pass" actually means something. |
| **Fast native collectors** | Hardware inventory and drivers are collected natively (WMI/SetupAPI on Windows) — a full collect in under a second on our test machine, no PowerShell round-trips. |
| **Native on three operating systems** | Six portable builds cover Windows, macOS and Linux on x64 and ARM64 with one shared desktop workflow (10 interface languages). |
| **Small and local** | Portable archives are a few MB. Everything runs locally: no telemetry upload, sensitive fields redacted by default in CLI reports, existing files protected from overwrite. |
| **Read-only by design** | We never write clocks or voltages. Missing readings are shown as unavailable — never guessed, never faked as zero. |

[Compare with other tools](docs/CHOOSING_A_TOOL.md) · [Compatibility & sensor coverage](docs/COMPATIBILITY.md)

## Screenshots

Captured from the current `main` build (December 2026) on a Ryzen 7 3700X + RTX 2080 Ti desktop. Stress Lab is shown idle; system load in the captures is the machine's, not Monitor Hub's. [Full gallery, including the published v1.0.1 captures](docs/SCREENSHOTS.md).

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/images/monitor-hub/main/thermals.png" alt="Thermals page with peak temperature, headroom to the alert threshold and multi-sensor history graph" width="100%"><br>
<sub><b>Thermals &amp; Alerts</b> — peak/headroom chips, advisory threshold, gap-aware history graph with CSV/PNG export.</sub>
</td>
<td width="50%" valign="top">
<img src="docs/images/monitor-hub/main/stress-lab.png" alt="Stress Lab configuration: worker threads, test selection, run mode, duration presets, thermal auto-stop and scheduled start" width="100%"><br>
<sub><b>Stress Lab</b> — CPU/GPU/Memory/File I/O/CPU+RAM/VRAM/Power/Combined+ workloads, timed/continuous/pass modes, thermal auto-stop, delayed and scheduled starts.</sub>
</td>
</tr>
<tr>
<td valign="top">
<img src="docs/images/monitor-hub/main/cpu.png" alt="CPU dive page: architecture, clocks, cache hierarchy and per-logical-processor thread activity" width="100%"><br>
<sub><b>CPU dive page</b> — CPUID architecture, live clocks, cache hierarchy and per-thread activity.</sub>
</td>
<td valign="top">
<img src="docs/images/monitor-hub/main/gpu.png" alt="GPU dive page: RTX 2080 Ti temperatures, clocks, power and voltage, VRAM usage and full adapter specifications" width="100%"><br>
<sub><b>GPU dive page</b> — die/hot-spot temps, clocks, power limits, VRAM, driver and adapter specs.</sub>
</td>
</tr>
<tr>
<td valign="top" colspan="2" align="center">
<img src="docs/images/monitor-hub/main/overview-compact.png" alt="Compact overview with CPU load, GPU temperature, memory usage, hottest sensor and temperature sensor list" width="46%"><br>
<sub><b>Compact mode</b> — a small, always-readable overview for everyday monitoring.</sub>
</td>
</tr>
</table>

## Features

| Workspace | What you can do |
| --- | --- |
| **Overview & Compact** | Key CPU, GPU, memory, storage and network metrics with live sparklines, a hardware-grouped sensor tree (temps, fans, voltages, clocks, power), session statistics and a copyable rig summary. |
| **Hardware inspection** | Drill-down pages for CPU (architecture, caches, per-thread load), GPU (clocks, VRAM, throttle reasons, driver), memory DIMMs, storage & S.M.A.R.T., motherboard & displays, network adapters, Bluetooth and OS drivers. |
| **Thermals & Alerts** | Compare up to four temperature sensors on one graph, configure advisory alerts with hold time, export history to CSV or PNG, and auto-stop stress tests on sustained heat. |
| **Diagnostics** | Process list with filtering, frame-time analysis, and reports with side-by-side run comparison. |
| **Reports & certificates** | Text/JSON system reports, text and HTML test certificates, telemetry CSV recording — sensitives redacted by default. |
| **One-click Windows exe** | Windows x64 ships a standalone executable: download and double-click, no extraction or installer. |
| **10 interface languages** | Switch instantly via View → Language: English, 繁體中文, 简体中文, Español, Français, Deutsch, 日本語, 한국어, Português (Brasil), Русский — saved across launches. |

[User guide](docs/USER_GUIDE.md) · [CLI reference](docs/reference/README.md)

## Stress Lab: verified workloads

Every workload verifies its output against expected values; failures report the first mismatches with offsets. All runs are bounded, cancellable (Esc), and can stop on first error or on sustained over-temperature.

| Test | Workloads & verification |
| --- | --- |
| **CPU** | Blend (CPU+cache), integer verify, floating-point FMA, vector FMA (AVX-512 → AVX2 → scalar, runtime-detected), Linpack FP64 — with dataset size (S/M/L), thread count and optional per-core pinning. |
| **Memory** | 16 structured patterns (walking bits, checkerboard, march, ramp, address-derived, hashed, …) plus your own custom pattern sequence saved as a preset. |
| **GPU** | Verified compute dispatches and an adaptive 3D render test (D3D11/wgpu, per-round pixel readback), selectable intensity and adapter — hardware-adapter only. |
| **VRAM** | Pattern sweeps from 16 MiB to a full-VRAM sweep (e.g. 21,120 MiB on a 22,528 MiB RTX 2080 Ti in ~7 s, 0 mismatches). |
| **Power / Combined / Combined+** | CPU+GPU maximum power, CPU+RAM combined, and a custom mode running any CPU/RAM/GPU/VRAM combination in parallel. |
| **File I/O** | Owned scratch-file write/readback verification with a configurable write limit. |
| **Scheduling** | Start now, after a delay (up to 24 h), at the next `HH:MM`, or on a specific `YYYY-MM-DD HH:MM` — validated, cancellable before start. |
| **Multi-GPU** | Run the same verified GPU/VRAM workload on all hardware adapters at once (results merged); single-GPU machines fall back automatically. |

> All of the above is included in v1.2.0 — [download](#download) below or [build from source](#build-from-source). Feature-by-feature status versus a well-known stability tool is documented in [docs/OCCT_PARITY.md](docs/OCCT_PARITY.md).

## Performance

Measured on the screenshot machine (Ryzen 7 3700X, RTX 2080 Ti, Windows 11, release build, December 2026):

| Benchmark | Result |
| --- | --- |
| CPU Blend verify | **88,543 rounds/s** (177,086 verified rounds in 2.000 s, 0 errors) — 10.7× the 8,277 rounds/s measured from the previous implementation on the same PC |
| CPU bench CLI | Integer verify 165,897 rounds/s · Float FMA 130,316 rounds/s · Linpack 230 rounds/s (2 s each, no mismatches) |
| GPU compute | ~19,900 verified dispatches/s (40,029 in 2.016 s, 0 errors) |
| Full VRAM sweep | 21,120 MiB verified in 7.8 s, 0 mismatches |
| Hardware inventory (`specs::collect`) | 0.76–0.92 s for CPU/GPU/memory/storage/drivers/network — native collectors, no script round-trips |
| Memory latency probe | 32 KiB–64 MiB pointer-chase latency and bandwidth (`--latency-bench`) |

The release profile targets speed (`opt-level = 3`, fat LTO, one codegen unit) while distribution archives stay a few MB.

## Headless CLI

No GUI needed for audits and benchmarks:

```sh
monitor-hub --export-system hardware-audit.json   # redacted by default, never overwrites
monitor-hub --export-system hardware-audit.txt
monitor-hub --cpu-bench                            # integer / FMA / Linpack rounds per second (--json too)
monitor-hub --latency-bench                        # memory latency & bandwidth by working-set size
monitor-hub --version
```

```text
$ monitor-hub --cpu-bench
CPU benchmark (single worker, 2 s each, deterministic verified rounds):
Integer verify (ALU)                       165897 rounds/s  (331812 in 2.00s, no mismatches)
Floating-point FMA                         130316 rounds/s  (260645 in 2.00s, no mismatches)
Linpack (FP64 matrix)                         230 rounds/s  (460 in 2.00s, no mismatches)
```

On Windows use `monitor-hub.exe`; on macOS/Linux run `./monitor-hub` from the extracted folder. [All flags](docs/reference/README.md).

## Download

**Latest release: [v1.2.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.2.0)** · portable archives · [SHA-256 checksums](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/SHA256SUMS.txt) · [release manifest](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/release-manifest.json)

### One-click: download and double-click (Windows x64)

**[Download monitor-hub-windows-x64.exe](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-windows-x64.exe)** — a single standalone executable. Save it anywhere (Desktop, Downloads, a USB stick — no `assets/` or `docs/` folders needed) and double-click. It uses your OS fonts and reads hardware directly; no installer, no extraction, no account, no first-run setup. [UAT proof](docs/images/monitor-hub/uat-standalone-exe.png) shows the app running correctly from a fresh folder containing only the exe.

The standalone exe is byte-identical to the `monitor-hub.exe` inside the verified ZIP (the release workflow compares SHA-256 before publishing). If Windows SmartScreen warns on an unsigned download, verify the checksum against `SHA256SUMS.txt` and choose "More info → Run anyway" only if you trust the binary — or build from source.

| | x64 (Intel/AMD) | ARM64 |
| --- | --- | --- |
| **Windows** | [Standalone EXE](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-windows-x64.exe) · [ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-windows-x64.zip) | [ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-windows-arm64.zip) |
| **macOS** | [tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-macos-x64.tar.gz) | [tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-macos-arm64.tar.gz) |
| **Linux** | [tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-linux-x64.tar.gz) | [tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-linux-arm64.tar.gz) |

1. Windows x64: download the standalone EXE and double-click — done. The ZIP archives are for people who also want the bundled documentation and screenshots.
2. Other platforms: download the archive for your OS and CPU architecture, extract it, and run `monitor-hub` (macOS/Linux). No installer, no account. On macOS, because packages are unsigned/unnotarized, after verifying `SHA256SUMS.txt` you can either right-click → **Open** in Finder or run `xattr -d com.apple.quarantine monitor-hub` only if you trust the binary (or build from source below).
3. Packages are unsigned/unnotarized — only run binaries you trust (verify the checksum, or build from source). Sensor coverage depends on hardware, drivers, OS and permissions.

[Standalone UAT evidence](docs/images/monitor-hub/uat-standalone-exe.png) · [Browse all releases](https://github.com/loktoto/MonitorHub/releases) · [Release process](docs/RELEASING.md)

## Build from source

Requires Rust **1.89 or newer** and the [platform prerequisites](docs/DEVELOPMENT.md) (OpenGL/Wayland/X11 dev libraries on Linux).

```sh
git clone https://github.com/loktoto/MonitorHub.git
cd MonitorHub
cargo run --release --locked
```

Development checks (the same gates CI runs):

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --all-targets
```

## How it's built

| Layer | Technology |
| --- | --- |
| Core | Rust 2021 (MSRV 1.89), modular collectors, background telemetry sampling |
| UI | egui + egui_glow on winit/glutin — one codebase, native windows on Windows/macOS/Linux |
| GPU diagnostics | Direct3D 11 on Windows; wgpu (Metal/Vulkan) elsewhere; isolated worker process so a driver fault can't take down the UI |
| Hardware data | Zero-crate WMI COM reader, SetupAPI, PDH, DXGI, NVML/NVAPI, AMD ADL2, sysinfo/CPUID, PawnIO ring-0 sensors (opt-in elevation), AppleSMC/IOKit, Linux sysfs/hwmon |
| Data & exports | Serde/JSON, CSV, built-in PNG encoder, local reports with redaction |
| Quality | `Cargo.lock`, rustfmt + strict Clippy (`-D warnings`), locked test suite on Windows/Linux/ARM, MSRV check, six-target release packaging with SHA-256 |

[Architecture & source map](docs/architecture.md) · [Testing evidence](docs/TESTING.md) · [CI](.github/workflows/ci.yml) · [Release workflow](.github/workflows/release.yml)

## Documentation

| I want to… | Start here |
| --- | --- |
| Install and use the app | [User documentation](docs/use/README.md) · [User guide](docs/USER_GUIDE.md) |
| Check support or CLI commands | [Reference](docs/reference/README.md) · [Compatibility](docs/COMPATIBILITY.md) |
| Understand the code / contribute | [Developer docs](docs/development/README.md) · [CONTRIBUTING](CONTRIBUTING.md) |
| Review releases, tests, roadmap | [Project docs](docs/project/README.md) · [Changelog](CHANGELOG.md) |

## Community

- 🐛 [Report a bug](https://github.com/loktoto/MonitorHub/issues/new?template=bug_report.md) or 💡 [request a feature](https://github.com/loktoto/MonitorHub/issues/new?template=feature_request.md)
- 🔒 [Security policy](SECURITY.md) — please report vulnerabilities privately
- 📜 [Code of Conduct](CODE_OF_CONDUCT.md) · 🤝 [Contributing guide](CONTRIBUTING.md)
- ☕ Support the project: [docs/support](docs/support/README.md)

Stress tests are opt-in: supervise them, keep cooling in mind, and stop on abnormal behaviour. Review exported files before sharing them.

---

<div align="center">

**Monitor Hub** — free, open-source, local-first hardware monitoring and verified stability testing.

[MIT License](LICENSE) · [Third-party notices](assets/pawnio/README.md) · [github.com/loktoto/MonitorHub](https://github.com/loktoto/MonitorHub)

</div>
