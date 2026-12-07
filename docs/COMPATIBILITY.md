# Platform compatibility

Platform coverage varies by device, driver, and user permissions. Every sensor is classified under its owning hardware subsystem, and unavailable readings stay visibly omitted rather than estimated. See the [testing record](TESTING.md) for validation across platforms.

| Area | Windows | macOS | Linux |
| --- | --- | --- | --- |
| GPU discovery and diagnostics backend | DXGI / Direct3D 11 compute | Metal / wgpu | Vulkan or GL via wgpu |
| CPU identity, caches & instructions | Direct CPUID + OS CIM/WMI + PDH live boost clocks | Direct CPUID (Intel) / sysctl (Apple silicon) | Direct CPUID (x86_64) + `/proc/cpuinfo` & sysfs |
| GPU telemetry (Core, Hot Spot, Fans, Voltage, VRAM) | Native NVAPI + NVML (NVIDIA) + DXGI and OS counters | IORegistry + Metal/wgpu | NVML (NVIDIA) + `hwmon` (`amdgpu`/`i915`/`xe`) + Vulkan/wgpu |
| Memory DIMM specs (Brand, Model, Rank, Speed, Voltage) | SMBIOS via CIM/WMI + JEDEC vendor decode | `system_profiler` / unified memory | `dmidecode` / sysfs + `hwmon` (`spd5118`/`jc42`) |
| Storage health & live drive temperature | Zero-admin native Storage IOCTL (NVMe S.M.A.R.T. Log + temperature + TRIM) + optional `smartctl` | `diskutil` + `system_profiler` + optional `smartctl` | sysfs + `hwmon` (`nvme`/`drivetemp`) + optional `smartctl` |
| Platform temperatures & fans | ACPI board zones + native GPU/NVMe + optional local sensor bus / JSON telemetry feed | Direct AppleSMC via IOKit | Direct `/sys/class/hwmon` (no root required) |
| Release targets | x64 / ARM64 | Intel / Apple silicon | x64 / ARM64 |

GPU diagnostic compute is separate from the desktop renderer. See the [architecture](architecture.md#stack-and-source-map) for source links.

Monitor Hub performs offline frame-time CSV analysis only (no in-game hook or overlay) and strictly read-only telemetry (no fan curve writes, voltage writes, or overclocking).
