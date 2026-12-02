<div align="center">

# Hardware Hub

**One desktop workspace for hardware monitoring, diagnostics and supervised stability checks.**

A local, MIT-licensed Rust desktop hardware monitor and manual diagnostic toolkit for Windows, macOS and Linux.

[![Preview](https://img.shields.io/badge/Status-Development%20preview-orange)](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62)
[![License](https://img.shields.io/badge/License-MIT-blue)](LICENSE)
[![Baseline CI](https://img.shields.io/badge/Verified%20baseline-CI%20passed-brightgreen)](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142220)

[Get started](#get-started) · [Features](#what-you-can-do) · [Screenshots](#screenshots) · [繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [Support](#support-the-project)

[Español](docs/i18n/es.md) · [Français](docs/i18n/fr.md) · [Deutsch](docs/i18n/de.md) · [日本語](docs/i18n/ja.md) · [한국어](docs/i18n/ko.md) · [Português (Brasil)](docs/i18n/pt-BR.md)

[![Source ZIP](https://img.shields.io/badge/Download-Source%20ZIP-2563eb)](https://codeload.github.com/loktoto/All-in-one-monitor-testing-hub/zip/2e0561494d2a2db54f7778e580d30acca67b5a62) [![Preview binaries](https://img.shields.io/badge/Preview-Windows%20%2F%20macOS-475569)](#get-started)

</div>

> **Development preview:** the default branch contains the integrated V2 application source. The guide below refers to commit [`2e05614`](https://github.com/loktoto/All-in-one-monitor-testing-hub/commit/2e0561494d2a2db54f7778e580d30acca67b5a62), with successful CI and desktop builds. There is no tagged release yet. Open feature PRs are not represented as shipped features.

## Choose your path

| I want to... | Start here |
| --- | --- |
| Try the desktop application | [Preview builds](#get-started) |
| Download the full source without a GitHub account | [Source ZIP](https://codeload.github.com/loktoto/All-in-one-monitor-testing-hub/zip/2e0561494d2a2db54f7778e580d30acca67b5a62) |
| Learn the interface | [Visual walkthrough](docs/SCREENSHOTS.md) |
| Build or contribute | [Developer guide](docs/DEVELOPMENT.md) |
| Check what is not released yet | [Roadmap](docs/ROADMAP.md) |

## Screenshots

![Hardware Hub overview screenshot from the V2 source tree](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/overview.png?raw=true)

| Thermal monitoring | Manual checks |
| --- | --- |
| ![Thermals and sensor history](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/thermals.png?raw=true) | ![Stress Lab result](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/stress-result.png?raw=true) |

[Visual walkthrough](docs/SCREENSHOTS.md) · [More existing project screenshots](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final) · [Windows CPU view](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/win-cpu.png)

These are images already stored in the development tree, not new captures of a released build.

## What you can do

| Feature | What it does |
| --- | --- |
| Live monitor | CPU load, logical-core activity, memory, disk capacity, available GPU and temperature readings |
| Hardware inspector | CPU, GPU, RAM, storage, motherboard, drivers, network and Bluetooth inventory where exposed by the OS |
| Thermals and fans | Current and session min/max/average readings, history, thresholds and optional software-check cancellation |
| Stress Lab | Manual CPU, memory, GPU and combined CPU + memory correctness checks with configurable workload and stop control |
| Storage | Scratch-file verification, sequential/random/mixed benchmarks and optional read-only smartctl health diagnostics |
| Frame analysis | Import compatible PresentMon CSV; displayed FPS, slowest 1% FPS and frame-time statistics |
| Reports | Text/JSON exports, session comparison, redaction options and CSV logging |
| Desktop HUD | Optional floating CPU/memory monitor, compact and expanded window layouts |

Hardware coverage depends on OS, drivers, permissions and physical sensors. Missing readings are not estimated. See the [detailed application manual](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/README.md).

## Get started

The complete source is available in this checkout. Existing preview binaries below still refer to the separately verified historical baseline; they are not builds of this integrated commit.

No account or cloud service is required for the desktop application. No stress check starts automatically.

| Platform | Preview build / source |
| --- | --- |
| Windows x64 | [CI artifact](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142237/artifacts/15188012124) |
| Windows ARM64 | [CI artifact](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142237/artifacts/15188361452) |
| macOS Intel | [CI artifact](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142323/artifacts/15188701000) |
| macOS Apple silicon | [CI artifact](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142323/artifacts/15187637353) |
| Linux | [Build from source](docs/DEVELOPMENT.md) |

CI artifacts require GitHub sign-in, expire on **2027-02-25** and are not signed installers. Use only trusted builds; inspect the source if in doubt. [Official release page](https://github.com/loktoto/All-in-one-monitor-testing-hub/releases) (no release published at the time of writing).

### Build from source

Install stable Rust and platform prerequisites in the [developer guide](docs/DEVELOPMENT.md).

```sh
git clone https://github.com/loktoto/All-in-one-monitor-testing-hub.git
cd All-in-one-monitor-testing-hub
git checkout 2e0561494d2a2db54f7778e580d30acca67b5a62
cargo run --release --locked
```

### First session

1. Open Overview and let the readings update; check for unavailable or stale values.
2. Explore CPU, GPU, Memory, Storage and Thermals. Set a sampling interval.
3. If needed, run a short manual check in Stress Lab, supervise it and stop if the system behaves abnormally.
4. Export a report or CSV; redact private identifiers before sharing.

[Full user guide](docs/USER_GUIDE.md) · [Platform limitations](docs/COMPATIBILITY.md)

## How it works

```mermaid
flowchart LR
 A[Local OS and hardware providers] --> B[Telemetry and inventory]
 B --> C[Desktop UI / history / alerts]
 D[User-selected manual check] --> E[Bounded test worker]
 E --> C
 C --> F[Local reports and CSV]
```

The native Rust/egui desktop app reads supported OS and driver interfaces, keeps telemetry snapshots and session history, and runs user-selected checks separately from monitoring. No online account or cloud upload is required. Optional local sensor feeds and explicitly requested TCP checks are documented in the manual.

## Documentation

| I want to... | Start here |
| --- | --- |
| Learn the app | [User guide](docs/USER_GUIDE.md) |
| Check platform support | [Compatibility](docs/COMPATIBILITY.md) |
| Build or contribute | [Development](docs/DEVELOPMENT.md) · [Contributing](CONTRIBUTING.md) |
| Understand validation | [Testing and release status](docs/TESTING.md) |
| Browse the actual code | [V2 source](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62) · [Architecture](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/docs/architecture.md) |
| Read the research | [Reference study](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/docs/reference-study.md) · [Competitor coverage](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/docs/research/06-competitor-coverage.md) |
| Report a bug or request a feature | [Issues](https://github.com/loktoto/All-in-one-monitor-testing-hub/issues/new/choose) |
| Report a security concern | [Security](SECURITY.md) |

## Support the project

If Hardware Hub helps you, consider a star, feedback, translation, code contribution or voluntary donation.

☕ **[Buy me a coffee](docs/support/README.md)** — PayMe, FPS, Binance Pay and network-specific cryptocurrency. Donations do not unlock features.

[Star on GitHub](https://github.com/loktoto/All-in-one-monitor-testing-hub) · [Contribute](CONTRIBUTING.md)

## Safety and privacy

Stress tests can generate heat, increase power usage or cause instability; storage workloads consume write endurance. Supervise checks and stop if necessary. Optional thermal auto-stop depends on available readings and is not hardware protection. A passing check is not a certification. Reports may contain hardware IDs, paths or device names; review and redact before publishing. No raw-disk writes are part of the owned-file check.

[MIT License](LICENSE) · [Project status](docs/TESTING.md) · [Community conduct](CODE_OF_CONDUCT.md) · [Release process](docs/RELEASING.md) · [Documentation index](docs/README.md)
