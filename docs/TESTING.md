# Testing and release status

## Current public release: v1.2.0

[Release v1.2.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.2.0) lists six native portable archives (Windows, macOS and Linux, x64/ARM64), a standalone Windows x64 executable (`monitor-hub-windows-x64.exe`, download-and-double-click), [checksums](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/SHA256SUMS.txt) and [manifest](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/release-manifest.json). The release manifest records source commit [04ceb57](https://github.com/loktoto/MonitorHub/commit/04ceb570a656e799e781669ff429b69ec13af46f). Automated lint, unit tests (148 library + 74 binary tests passed, 2 hardware-gated ignored) and six-platform package verification passed in [release workflow run 51890065234](https://github.com/loktoto/MonitorHub/actions/runs/51890065234); the standalone exe is byte-compared with the binary inside the verified Windows x64 ZIP before publishing. Packages remain unsigned and unnotarized.

**macOS Intel physical-device verification on this release source:** before tagging/publishing, source commit `04ceb57` was built locally with the release profile (`lto = "fat"`) on an Intel MacBookPro15,2 (i7-8565U, macOS 15.8.3) and tested on real hardware using isolated background (`LSUIElement`) windows: native always-on-top HUD creation/open/close/resize, toolbar Show/Hide HUD buttons, clean exit with HUD open (`EXIT_CODE=0`), `Cmd`/`Ctrl`+`Shift`+1 navigation to Motherboard, Quick Jump `Motherboard` search, and 10-locale rendering. After publication, the published `macos-x64` archive was downloaded without GitHub login and its SHA-256 verified against `SHA256SUMS.txt`. Apple silicon (`macos-arm64`) packages are built and architecture-verified on native CI runners; they were not executed on this Intel Mac. Heavy stress tests and disk benchmarks are not run unattended on physical hardware; their start/completion/cancel paths are covered by headless tests.

### Previous public release: v1.1.1 (historical)

## Current public release: v1.1.1

[Release v1.1.1](https://github.com/loktoto/MonitorHub/releases/tag/v1.1.1) lists six native portable archives (Windows, macOS and Linux, x64/ARM64), a standalone Windows x64 executable (`monitor-hub-windows-x64.exe`, download-and-double-click), [checksums](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/SHA256SUMS.txt) and [manifest](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/release-manifest.json). The release manifest records source commit [bd10dd7](https://github.com/loktoto/MonitorHub/commit/bd10dd709f416ab528e9fc4cc6be5ee530669cbb). Automated lint, unit tests (146 library + 52 binary tests, 3 hardware-gated ignored) and six-platform package verification passed; the standalone exe is byte-compared with the binary inside the verified Windows x64 ZIP before publishing. This is release metadata, not independent fresh physical-device validation. Packages remain unsigned and unnotarized.

**Native Windows v1.1.1 interface evidence:** the [current main captures](SCREENSHOTS.md#current-main-build-december-2026) document Overview (full and compact), Thermals, idle Stress Lab, CPU and GPU pages on a Ryzen 7 3700X + RTX 2080 Ti desktop. The [standalone-exe UAT](images/monitor-hub/uat-standalone-exe.png) was captured from the published `monitor-hub-windows-x64.exe` downloaded into an otherwise empty folder with a fresh settings profile. They demonstrate visible interface states, not a completed stress test or full platform UAT.

Earlier [v1.0.1 captures](SCREENSHOTS.md#v101-windows-x64-app-captures) on a Ryzen 7 8745HS laptop remain historical. The v1.1.0 tag was created on 2026-12-16 but never published; its changes shipped in v1.1.1.


Use the [CI runs](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml) and [native package runs](https://github.com/loktoto/MonitorHub/actions/workflows/release-preview.yml) for the exact source revision under review. The tested V2 baseline below is historical.

## Scheduled safe UAT scope

Monitor Hub is a native Rust/egui desktop app. The [Scheduled Safe UI UAT workflow](../.github/workflows/scheduled-uat.yml) therefore runs only headless egui checks: it does not create or pretend to control a real desktop window, and it is not desktop E2E or mobile E2E. Compact and expanded layout states are rendered as egui contexts at representative sizes, but that is not phone coverage. Every five minutes at minutes 5 through 55, core selects one group from the finite six-group matrix in [`scripts/scheduled_safe_ui.py`](../scripts/scheduled_safe_ui.py). Each group contains different real page, layout or interaction test selectors; it is not a fixed five-selector run and does not merely vary fixture payloads. At the top of each hour, full selects two adjacent groups; three hourly slots cover all six groups, while the script verifies that the complete core cycle includes the original baseline safe checks. It is also available through `workflow_dispatch` with `core` and `full` choices. GitHub schedules run only from the default branch and may be delayed or dropped during high load, so this schedule starts only after merge; see [GitHub's schedule-event documentation](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#schedule).

The rotation matrix intentionally contains only safe UI selectors and rejects names containing `stress`, `diskbench`, or `smart`; it is **not full test coverage**. It does not run real CPU/GPU/RAM stress, disk benchmarks, SMART checks, or physical GPU-adapter hardware tests. The egui checks are headless UI tests, not desktop or mobile end-to-end tests. This repository has no Android or iOS builds, so these workflows cannot claim real-phone Android/iOS E2E coverage. Workflow artifacts retain logs only and do not represent full-feature E2E validation.

Baseline: [V2 commit 2e0561494d2a2db54f7778e580d30acca67b5a62](https://github.com/loktoto/MonitorHub/commit/2e0561494d2a2db54f7778e580d30acca67b5a62). The following historical GitHub Actions runs completed successfully:

| Evidence | Status |
| --- | --- |
| [CI run 45977142220](https://github.com/loktoto/MonitorHub/actions/runs/45977142220) | fmt + clippy, Ubuntu x64/ARM64 and Windows tests passed |
| [Windows build 45977142237](https://github.com/loktoto/MonitorHub/actions/runs/45977142237) | x64 and ARM64 artifacts published |
| [macOS build 45977142323](https://github.com/loktoto/MonitorHub/actions/runs/45977142323) | Intel and Apple silicon artifacts published |

[Existing screenshots](https://github.com/loktoto/MonitorHub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final) · [V2 PR and its reported verification](https://github.com/loktoto/MonitorHub/pull/10).

This is historical CI evidence, not a fresh physical-device test. Build success does not prove every sensor, driver, UI action or stress workload on every device. This snapshot predates [v1.0.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0); it is not a release availability statement. CI binaries expire on 2027-02-25. PRs that have not been merged into a release are not shipped.

## Source, CI, physical-device results and downloads

Verification snapshot **2026-12-05 18:57 HKT**. These are separate claims; recheck the revision and artifact before use.

| Evidence | How to read it |
| --- | --- |
| Earlier default source [`e2def33`](https://github.com/loktoto/MonitorHub/commit/e2def33628ef379f54e1d6033f806ad75009181d) | Format passed; the locked build stopped on E0282 on Debian x64 and a physical Intel Mac. No sensor tests were run on that revision. |
| [Fix PR #46](https://github.com/loktoto/MonitorHub/pull/46) | Its Linux and Windows tests, Intel and Apple silicon build jobs, and six preview package checks passed. The fix is present on default at [`74d2a80`](https://github.com/loktoto/MonitorHub/commit/74d2a80f83b6e1a1ed177365f13c5ba066076e5c); use [post-merge CI](https://github.com/loktoto/MonitorHub/actions/runs/47511734348) and the matching [package run](https://github.com/loktoto/MonitorHub/actions/runs/47511734354) for that revision. |
| Package versus physical test | An Actions artifact is expiring and is not a tagged release or proof of sensor behavior. Test the actual model, OS, drivers and release artifact separately; label unavailable sensors and unrun physical tests. |

For a download, use [Releases](https://github.com/loktoto/MonitorHub/releases) or, for in-development builds, the [Preview packages workflow](https://github.com/loktoto/MonitorHub/actions/workflows/release-preview.yml); match OS and architecture, verify the checksum file actually provided with that release (v1.0.0: `SHA256SUMS-windows-x64.txt`), and note that current portable builds are unsigned and unnotarized.

## Historical production release verification (`v1.0.0`, 2026-12-07)

- **Windows x64 physical PC (Windows 11 build 26300, AMD Ryzen 7 8745HS / Radeon 780M):** `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked --all-targets` (`174` passed: `122` library + `52` binary, `3` hardware/tool-dependent ignored), Python packaging tests (`12/12`, as recorded in the release notes), locked release build, `smoke --gpu --gpu-worker-exe`, CLI `--export-system` (Text/JSON redacted, `--no-redact`, overwrite protection), and extracted `monitor-hub-windows-x64.zip` package startup/CLI verified after fixing Session CSV stop status ([#57](https://github.com/loktoto/MonitorHub/issues/57)) and Linux userland thread filtering ([#55](https://github.com/loktoto/MonitorHub/issues/55)).
- **Public download:** The Windows x64 archive for [release commit `5b2897e`](https://github.com/loktoto/MonitorHub/commit/5b2897ec6cf1b5a202cb5a7e5a58048a52b50086) downloaded without sign-in and matched `SHA256SUMS-windows-x64.txt`. The extracted executable reported version 1.0.0 and exported a valid JSON system report.
- **Intel macOS and Linux:** The [Intel macOS captures](SCREENSHOTS.md#v100-intel-macos-app-captures) show live readings and the idle Stress Lab on one native machine running the exact v1.0.0 source. The Linux interface renders used sample data offscreen. See [#53](https://github.com/loktoto/MonitorHub/issues/53) for earlier candidate testing.
- **Remaining packages:** GitHub Actions stopped the [production release jobs](https://github.com/loktoto/MonitorHub/actions/runs/47758780882) before any build steps because of a billing restriction. Windows ARM64, macOS Intel and Apple silicon, and Linux x64 and ARM64 portable archives and their production qualification are deferred.

## Release quality evidence

Record the exact commit, operating system, architecture, hardware and driver for each result. Link CI jobs for automated checks and record real-device checks separately. A missing result leaves the corresponding release claim unverified.

| Area | Evidence for sign-off |
| --- | --- |
| Feature coverage | Exercise each documented workflow from its normal entry point. Cover sensor discovery and filtering, thermal comparisons, CSV capture and export, reports, HUD, and starting, stopping and recovering each supported manual check. |
| Architecture | Run lint and locked builds. Check that telemetry remains responsive during slow provider queries, that stopping or closing cleans up workers and scratch files, and that settings from previous versions still load. |
| Data accuracy | Compare readings and hardware identities with an independent platform or vendor reference on the same device. Record units, sampling time, source and device identity. Check multi-GPU and multi-drive attribution, distinct samples for thermal alerts, and missing data. |
| Cross-platform stability | Pass native tests and package validation for all six targets. On each target, open an extracted package on a graphical desktop, verify sensor availability and exercise start, stop, close and restart. Record OS, graphics backend and driver versions. |
| UI and UX | Walk compact and expanded layouts using keyboard and pointer at representative DPI settings and window sizes. Verify focus order, dialogs, long labels, shortcut discovery and available assistive-technology support. |
| Tests and CI/CD | Pass format, Clippy, the documented minimum Rust compile check, native test jobs and bundle verification for the same source tree. Exercise rejected package and tag cases. |
| Documentation and open-source governance | Verify public setup steps, compatibility claims, licenses, issue and security reporting links, and package documentation against the exact version. |
| Downloads and release | Verify the archive platform and SHA-256, check the source revision and declared signing status, and verify access as the intended user (for a public release, also test guest access). See the [release process](RELEASING.md). |
| Globalization | Test locale selection and persistence, translated navigation and search, text rendering at narrow widths, and localized setup instructions. Track untranslated screens and locale-specific formats. |
| Commercial readiness | Document the support model, product terms and any paid offering the maintainer has approved. Verify the published support channels and, if payments are offered, the applicable customer and payment flows before claiming they are ready. |

## Follow-up audit (2026-12-02)

The cross-platform probing PR #23 and the original desktop redesign branch had a Linux compile failure because the DRM graphics inventory omitted required fields. The integrated source includes the corrective commit [ccbdff1](https://github.com/loktoto/MonitorHub/commit/ccbdff1873c620ce28121a0ce2187a6e28e64649).
