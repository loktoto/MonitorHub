# Platform compatibility

This describes the [pinned V2 preview](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62), not universal hardware validation.

| Area | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Native graphics discovery | DX12 | Metal | Vulkan |
| CPU/RAM/volume telemetry | OS-reported | OS-reported | OS-reported |
| Temperature sources | ACPI; optional local LHM / HWiNFO feed | AppleSMC where available | readable hwmon/sysfs |
| NVIDIA NVML | Optional driver | Not loaded | Optional driver |
| SMART | Optional smartctl, device/permission dependent | Optional smartctl, device/permission dependent | Optional smartctl, device/permission dependent |
| Preview distribution | x64 / ARM64 CI artifacts | Intel / Apple silicon CI artifacts | Build from source |

No in-game overlay or live PresentMon capture; saved compatible CSV analysis only. No guaranteed AMD/Intel GPU thermal coverage, full RAM/VRAM certification, driver updating or hardware fan/clock control. OS inventory can be incomplete. See [full manual](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/README.md) and [capability inventory](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/docs/capabilities.md); some historical inventory limits predate later changes, so check source when evaluating exact resource ceilings.
