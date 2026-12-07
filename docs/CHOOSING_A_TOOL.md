# Where Monitor Hub wins

[Project home](../README.md) · [Documentation](README.md) · [Platform compatibility](COMPATIBILITY.md)

Monitor Hub is built for **local troubleshooting and a report you can hand to someone else**. The comparison below is based on documented features and licensing, not speed, accuracy or sensor-count benchmarks.

| Compared with | Choose Monitor Hub when | Choose the other tool when |
| --- | --- | --- |
| [HWiNFO](https://www.hwinfo.com/about-software/) | You want to automate redacted Windows Text/JSON support snapshots without buying a Pro tier. [HWiNFO’s Windows 64/ARM64 license matrix](https://www.hwinfo.com/licenses/) lists automatic command-line reports under Pro. | You want deep Windows hardware inventory or manual report formats and detailed sensor views. |
| [Libre Hardware Monitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor#readme) | You want a ready-made troubleshooting path: Compact readout, Full sensor history, optional checks, and a shareable report. | You primarily want an open-source sensor monitor or a reusable .NET sensor library. |
| [OCCT](https://www.ocbase.com/occt-personal-use) | You want to troubleshoot in a native Intel macOS app; [OCCT Personal lists Windows and Linux downloads](https://www.ocbase.com/download-personal). Monitor Hub’s Intel macOS interface is [shown in real captures](SCREENSHOTS.md#v100-intel-macos-app-captures); check [platform availability](reference/README.md) before looking for a binary. | You need a dedicated stability and benchmark suite, or [enterprise test automation and reporting](https://www.ocbase.com/occt/enterprise). |
| [MangoHud](https://github.com/flightlessmango/MangoHud#readme) | You want a system-level diagnostic report outside a game and the option to inspect a recorded frame-time CSV. | You need a live Linux FPS overlay in a Vulkan or OpenGL game. Monitor Hub does not capture FPS in-game. |

## Try the difference

From a terminal on a supported build:

```sh
monitor-hub --export-system support-snapshot.json
monitor-hub --export-system support-snapshot.txt
```

No window, account or paid tier is required. The CLI does not overwrite an existing file. A support snapshot is not a recording of past activity: use sensor history in the app and export CSV for a time series. Report coverage depends on hardware, OS, drivers and permissions.

[Install or build Monitor Hub](../README.md#get-started) · [View testing evidence](TESTING.md)
