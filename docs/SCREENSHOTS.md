# Monitor Hub screenshots

[Home](../README.md) · [User guide](USER_GUIDE.md) · [Compatibility](COMPATIBILITY.md)

These examples show the interface, not a guarantee that every sensor is available on every device. The stability-check screens are idle unless explicitly labeled otherwise.

## v1.0.1 Windows x64 app captures

Captured from the [published v1.0.1 portable build](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.1) running natively on a Windows Ryzen 7 8745HS laptop. These are live readings on one machine, not a benchmark or a complete Windows UAT. No stability check was started.

| Full Overview | Compact Overview |
| --- | --- |
| ![Native Windows Full Overview with processor, graphics, memory and temperature readings](https://raw.githubusercontent.com/loktoto/MonitorHub/main/docs/images/monitor-hub/v1.0.1/windows-ryzen/full-overview.jpg) | ![Native Windows Compact Overview](https://raw.githubusercontent.com/loktoto/MonitorHub/main/docs/images/monitor-hub/v1.0.1/windows-ryzen/compact-overview.jpg) |

| Thermals & Alerts | Stress Lab (idle) |
| --- | --- |
| ![Native Windows Thermals page and sensor history](https://raw.githubusercontent.com/loktoto/MonitorHub/main/docs/images/monitor-hub/v1.0.1/windows-ryzen/thermals.jpg) | ![Native Windows Stress Lab before starting a check](https://raw.githubusercontent.com/loktoto/MonitorHub/main/docs/images/monitor-hub/v1.0.1/windows-ryzen/stress-lab-idle.jpg) |

## v1.0.0 Intel macOS app captures

Captured from the native app window on Intel macOS 15.8.3, built from [v1.0.0 source `5b2897e`](https://github.com/loktoto/MonitorHub/commit/5b2897ec6cf1b5a202cb5a7e5a58048a52b50086). These are actual readings on one machine, not platform-wide sensor, benchmark or compatibility results. No stability workload was started.

### Full Overview

See component readings and drill into a sensor with the inspector.

![Native Full Overview with live component readings and a temperature inspector](images/monitor-hub/v1.0.0/macos-intel/full-overview.png)

### Compact Overview

Keep a smaller monitor window for the readings you check most.

![Native Compact view with live CPU, graphics, RAM and temperature cards](images/monitor-hub/v1.0.0/macos-intel/compact-overview.png)

### Thermals & Alerts

Inspect sensor history. Channels the OS does not expose are marked unavailable.

![Native Thermals & Alerts page with temperature history and an advisory threshold](images/monitor-hub/v1.0.0/macos-intel/thermal.png)

### Stress Lab (idle)

Choose a workload and a stopping condition. This screenshot shows the configuration screen before starting; its displayed settings are not recommendations.

![Native Stress Lab configuration with the Start stability check button visible](images/monitor-hub/v1.0.0/macos-intel/stability-idle.png)

## v1.0.0 interface renders

The application rendered these images from [source `5b2897e`](https://github.com/loktoto/MonitorHub/commit/5b2897ec6cf1b5a202cb5a7e5a58048a52b50086), using synthetic sensor data in an offscreen test on Linux. No native window, real sensor capture or stress workload was involved.

### Rendered Compact Overview

A condensed layout for tracking your main hardware readings.

![Compact Overview with processor, graphics, memory and storage readings from a synthetic fixture](images/monitor-hub/v1.0.0/compact-overview.png)

### Rendered Full Overview

The expanded view groups readings by component and leaves room for a sensor inspector.

![Full Overview with a per-component sensor list and inspector rendered from synthetic data](images/monitor-hub/v1.0.0/full-overview.png)

### Memory check setup (idle)

Review the available memory budget and the Safe Max preset. This image shows configuration only, not a running memory test.

![Idle Memory check page with the Safe Max preset selected](images/monitor-hub/v1.0.0/full-ram-safe-max.png)

## Earlier Intel macOS app captures

These are real captures from Monitor Hub running on Intel macOS. The capture build is not separately recorded; do not use them as release-version verification.

### Overview

Start with utilization and the list of available component readings.

![Monitor Hub Overview and hardware sensor list on Intel macOS](images/monitor-hub/overview.jpg)

### Thermals

Review active sensors and session readings. Compare trends before investigating an outlier.

![Thermals view with sensor entries and history on Intel macOS](images/monitor-hub/thermals.jpg)

### Stability Checks (idle)

Choose a supervised check and review its limits before starting. No check ran to produce this screenshot.

![Stability Checks workspace before a test starts on Intel macOS](images/monitor-hub/stability.jpg)

## Historical V2 captures

The following development captures predate the Monitor Hub rename and do not represent the current interface.

| View | Historical capture |
| --- | --- |
| Hardware specifications | [Details](https://github.com/loktoto/MonitorHub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/details.png) |
| Combined check setup | [Combined check](https://github.com/loktoto/MonitorHub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/stress-combined-idle.png) |
| Software test in progress | [Running check](https://github.com/loktoto/MonitorHub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/stress-running.png) |
| Post-check diagnostics | [Results](https://github.com/loktoto/MonitorHub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/stress-result.png) |
| Windows CPU information | [Windows CPU](https://github.com/loktoto/MonitorHub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/win-cpu.png) |
