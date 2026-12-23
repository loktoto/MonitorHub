# Why choose Monitor Hub?

[Project home](../README.md) · [Documentation](README.md) · [Platform compatibility](COMPATIBILITY.md)

Monitor Hub combines hardware telemetry, component inventory, thermal comparison, bounded manual checks and local diagnostic exports in one native desktop workspace.

## Practical advantages

| If you need… | Monitor Hub provides… |
| --- | --- |
| A single workflow for troubleshooting | Compact monitoring, Full component views, thermal charts, supervised stability checks and shareable reports. |
| Consistency across computers | Six published portable packages for Windows, macOS and Linux on x64 and ARM64. |
| Automation without a paid tier | Local CLI Text/JSON reporting, default redaction and overwrite protection; no GUI launch required. |
| Data control | Local collection and exports, no telemetry upload, read-only monitoring, and explicit unavailable sensor values. |
| A compact native deployment | Rust/egui with platform-specific backends and a speed-optimized release profile (`opt-level = 3`, fat LTO); v1.1.1 downloads are a few MB, including a standalone Windows x64 executable that runs on double-click without extraction. |

## How this differs from familiar tools

These are scoped differences in product design, not a benchmark ranking or a claim that every competing product lacks these functions.

- Compared with terminal-first monitoring workflows such as [btop](https://github.com/aristocratos/btop) and [Glances](https://github.com/nicolargo/glances), Monitor Hub brings a native graphical hardware inspection and manual test bench together with local reports.
- Compared with the macOS-specific [Stats](https://github.com/exelban/stats) workflow, Monitor Hub offers one desktop diagnostic application across Windows, macOS and Linux.
- Compared with the paid automatic command-line reporting option documented in [HWiNFO's license matrix](https://www.hwinfo.com/licenses/), Monitor Hub offers its own free CLI Text/JSON export with default redaction.
- Compared with the Windows/Linux downloads listed for [OCCT Personal](https://www.ocbase.com/download-personal), Monitor Hub also distributes macOS portable packages for its own bounded manual checks. These are not equivalent test suites.
- Monitor Hub uses a native Rust/egui interface without a browser wrapper, unlike the Rust/Tauri/Svelte stack documented by [NeoHtop](https://github.com/Abdenasser/neohtop). This is an architectural distinction, not a measured speed or memory advantage.

## Try it

```sh
monitor-hub --export-system support-snapshot.json
```

No account or paid tier is required. A snapshot is not a recording of previous activity: use sensor history and telemetry CSV for time-series information.

[Download](../README.md#get-started) · [Architecture](architecture.md) · [Testing evidence](TESTING.md)
