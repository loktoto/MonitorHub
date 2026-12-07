# Choosing a hardware monitoring tool

[Project home](../README.md) · [Documentation](README.md) · [Platform compatibility](COMPATIBILITY.md)

**Choose Monitor Hub when monitoring is the first step in a local troubleshooting workflow.** Go from a compact readout to component details and sensor history, optionally run a supervised check, and export a redacted Text or JSON report, including from a terminal without opening the GUI.

## Pick the tool that fits the job

| Your priority | A good fit | Why |
| --- | --- | --- |
| A single desktop workflow from live readings to a shareable diagnostic report | **Monitor Hub** | Compact and Full views, component history, optional checks and default-redacted CLI reporting work together. |
| Detailed Windows hardware inventory and sensor coverage | [HWiNFO](https://www.hwinfo.com/about-software/) | Its documented focus is Windows hardware identification, monitoring, alerts and multiple report formats. |
| Open-source Windows sensor readings or a reusable .NET library | [Libre Hardware Monitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor#readme) | It publishes both a desktop sensor monitor and a library that other apps can use. |
| Dedicated stability testing and benchmarking | [OCCT](https://www.ocbase.com/occt-personal-use) | It focuses on PC stability workloads and benchmarks, alongside monitoring. See its [Windows and Linux downloads](https://www.ocbase.com/download-personal). |
| Live FPS in a Linux game | [MangoHud](https://github.com/flightlessmango/MangoHud#readme) | A Vulkan/OpenGL overlay for live metrics. Monitor Hub analyzes an existing frame-time CSV; it does not hook into a running game. |

This is a workflow comparison, not a benchmark or a sensor-count ranking. What you can read depends on your OS, hardware, drivers and permissions. A stability check does not certify hardware.

[Get started with Monitor Hub](../README.md#get-started) · [Testing and release evidence](TESTING.md)
