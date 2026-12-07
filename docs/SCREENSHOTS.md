# Monitor Hub screenshots

[Home](../README.md) · [User guide](USER_GUIDE.md) · [Compatibility](COMPATIBILITY.md)

These examples show the interface, not a guarantee that every sensor is available on every device. The stability-check screens are idle unless explicitly labeled otherwise.

## v1.0.0 interface renders

The application rendered these images from [source `5b2897e`](https://github.com/loktoto/MonitorHub/commit/5b2897ec6cf1b5a202cb5a7e5a58048a52b50086), using synthetic sensor data in an offscreen test on Linux. No native window, real sensor capture or stress workload was involved.

### Compact Overview

A condensed layout for tracking your main hardware readings.

![Compact Overview with processor, graphics, memory and storage readings from a synthetic fixture](images/monitor-hub/v1.0.0/compact-overview.png)

### Full Overview

The expanded view groups readings by component and leaves room for a sensor inspector.

![Full Overview with a per-component sensor list and inspector rendered from synthetic data](images/monitor-hub/v1.0.0/full-overview.png)

### Memory check setup (idle)

Review the available memory budget and the Safe Max preset. This image shows configuration only, not a running memory test.

![Idle Memory check page with the Safe Max preset selected](images/monitor-hub/v1.0.0/full-ram-safe-max.png)

## Intel macOS app captures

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
