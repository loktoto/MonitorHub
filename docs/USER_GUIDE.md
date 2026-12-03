# User guide

[Home](../README.md) · [Full V2 application manual](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/README.md)

## Monitor
Open Overview. Use **Expand** or **Compact** to switch layouts. Compact groups tools into Monitor, Hardware, Stress, and Tools tabs. Expanded lists the pages in one sidebar. Use **Copy Summary** or the View menu to copy hardware and live readings. The summary omits serial numbers and file paths. Reset min/max to begin a new observation period.

## Inspect
Select a temperature sensor for recent history. Use **Compare sensors** to add up to three more sensors on the same temperature scale. Hover over the graph to read values at a sample time. Optional local feeds on Windows require separately installed LibreHardwareMonitor (loopback HTTP) or HWiNFO Gadget reporting. Optional SMART checks require smartmontools and suitable device permissions. See [compatibility](COMPATIBILITY.md).

## Test
Start with a short, manually supervised CPU or memory check. Choose resource limits and duration, enable thermal auto-stop only after confirming valid readings, then start. Stop using the UI or Esc. Do not run unattended. Disk verification uses scratch files, consumes storage writes and may leave files after abnormal termination. The isolated GPU worker is not a full VRAM or graphics certification.

## Export
Use Reports for text/JSON results, compare compatible runs, or export sensor CSV. A file must not already exist. Review identifiers, device names and paths before sharing; enable redaction where offered.

## Troubleshooting
| Symptom | Action |
| --- | --- |
| Sensor missing | Check platform support, driver and permissions; do not interpret missing data as zero. |
| GPU unavailable | Verify a supported native graphics backend and drivers. |
| SMART unavailable | Install smartmontools if appropriate; consult OS permissions and controller support. |
| CI download inaccessible | Sign in or build from source. Preview artifacts expire. |
| App unsigned | Verify the source/build provenance; consult OS security prompts rather than disabling system protection. |
| Test hangs or temperature rises | Request stop; some device operations may delay cancellation. Follow hardware safety procedures. |

[Report a reproducible problem](https://github.com/loktoto/All-in-one-monitor-testing-hub/issues/new/choose).
