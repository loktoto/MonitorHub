# User guide

[Home](../README.md) · [Platform compatibility](COMPATIBILITY.md)

## Display language

Choose from 10 interface languages under **Language** in the **View** menu: **English, 繁體中文, 简体中文, Español, Français, Deutsch, 日本語, 한국어, Português (Brasil) and Русский**. Monitor Hub saves the selection when you close the window normally, or you can override it for a session with `HH_LOCALE` (`en`, `zh-Hant`, `zh-Hans`, `es`, `fr`, `de`, `ja`, `ko`, `pt-BR`, `ru`). It applies to both layouts (Compact and expanded), workspace tabs, page names and subtitles, toolbar menus, status indicators, keyboard help, Quick Jump, Stress Lab controls, Overview, Thermals and common labels — every string routed through the locale dictionary is translated (334 keys per language). Hardware model names, sensor names from vendors, and dynamic OS/driver strings stay in their original form or English.

Hardware and sensor names come from their providers. Detailed page controls, workload results, reports, and export formats use English. For Chinese text on Linux, install the regular Noto Sans CJK font collection in a system font directory. Monitor Hub uses the operating system's Chinese fonts on Windows and macOS.

## Monitor
Open **Overview**. Use **Expand** or **Compact** to switch layouts. Compact groups pages into Monitor, Hardware, Stress, and Tools tabs; Expanded shows every page in the left sidebar. The sensor tree groups every temperature, fan, voltage, power, and clock reading strictly under its owning hardware subsystem (**CPU**, **GPU**, **Memory**, **Storage**, **Motherboard**, **Battery**, **Network**). Use **Copy Summary** or the View menu to copy hardware specs and live readings without serial numbers or file paths. Click **Reset statistics** to clear session min/max/average extremes.

## Hardware Inspection
- **CPU**: View architecture codename, lithography, socket, stepping, live per-core boost clocks, L1I/L1D/L2/L3 caches, instruction sets, liquid logical-core load tiles, and CPU core/die temperatures. On Windows, optional read-only bridges can also ingest per-core MSR/SMU readings from a local shared-memory/registry sensor bus or a loopback JSON telemetry feed (`127.0.0.1`).
- **GPU**: Inspect live die temperature, **Hot Spot** temperature, fan tachometer RPM & duty %, core voltage (mV), power draw & limits, clocks, VRAM usage/type/bus width/vendor/bandwidth, CUDA cores, PCIe Gen/Width, VBIOS, and graphics API limits.
- **Memory**: Inspect physical RAM and swap usage, channel mode, visual DIMM slots, brand/manufacturer, model/part number, rank (`1R`/`2R`), rated vs. configured speed (MT/s and real bus MHz), voltage, and ECC status.
- **Storage**: Inspect every physical drive's brand, model, protocol, NAND flash architecture (`SLC`/`MLC`/`3D TLC`/`3D QLC`), controller, DRAM cache, form factor, TRIM state, live drive temperature, zero-admin NVMe S.M.A.R.T. health counters (remaining life %, wear, spare, TBW, power-on hours, power cycles, unsafe shutdowns, media errors), mounted volumes, QD1 benchmark, and optional `smartctl` attribute dump.
- **Board, Network, Bluetooth & Drivers**: View mainboard vendor/model/chipset, BIOS/UEFI, EDID attached displays with physical screen diagonal, audio devices, motherboard cooling sensors, physical network adapters with live RX/TX throughput and TCP reachability checks, Bluetooth status, and installed OS drivers.

## Thermals & Alerts
Select any temperature sensor to inspect its recent history. Use **+ Compare sensors** to overlay up to three additional sensors on the same chart. Configure an advisory temperature alert (threshold, hold duration, severity) and adjust the sampling interval (`250 ms`–`5000 ms`). Alert activation and recovery advance when the app receives a new telemetry snapshot. A gap in sampling resets the temperature streak.

## Stress Lab
Start with a short, manually supervised CPU, Memory, GPU, File I/O, or Combined check. Configure threads, duration or pass count, and enable thermal auto-stop only after confirming live temperature readings. Stop anytime with **Stop Check** or `Esc`. Do not run stress checks unattended.

## Frame Analysis

Import an offline frame-time CSV for one process and swap chain. If a recognized column name appears more than once, the import is rejected rather than choosing one quietly. Re-export one copy of each column. No in-game FPS capture is provided.

## Reports & Exports
Use **Reports** to export text or JSON system reports and test results, compare session runs side by side, or export telemetry CSVs. Existing files are never overwritten. Keep redaction enabled to omit serial numbers, file paths, and host identifiers before sharing. Run summaries distinguish manual stop, thermal auto-stop, window close, and cancellations without a recorded cause.

## Troubleshooting
| Symptom | Action |
| --- | --- |
| Per-core CPU temps missing on Windows | Standard Windows APIs expose motherboard ACPI zones. Enable one of the read-only local sensor bridges on the CPU or Thermals page if you run a local telemetry provider. Bridge readings appear under the provider's sensor labels. Logical CPU tiles show temperatures only when the platform supplies a topology mapping. |
| Intel Mac CPU (G) or (J) is unavailable | When those AppleSMC channels return a zero placeholder alongside a warm CPU reading, Monitor Hub retains their names but excludes the unverified reading from the chart and alerts. It does not manufacture a replacement temperature. |
| GPU telemetry limited | Ensure current vendor graphics drivers are installed; native Hot Spot / RPM / voltage probes load automatically when supported by the installed driver. |
| SMART attributes unavailable for SATA/USB | Monitor Hub queries Windows for drive temperatures and NVMe S.M.A.R.T. using a read-only device handle. Results depend on the drive, driver and access permissions. For additional SATA/USB attributes, install `smartmontools` or import a JSON report. |
| Test hangs or temperature rises | Click **Stop Check** or press `Esc`; follow normal hardware cooling safety practices. |

[Report a reproducible problem](https://github.com/loktoto/MonitorHub/issues/new/choose).
