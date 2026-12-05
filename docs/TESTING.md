# Testing and release status

Use the [CI runs](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml) and [native package runs](https://github.com/loktoto/MonitorHub/actions/workflows/release-preview.yml) for the exact source revision under review. The tested V2 baseline below is historical.

Baseline: [V2 commit 2e0561494d2a2db54f7778e580d30acca67b5a62](https://github.com/loktoto/MonitorHub/commit/2e0561494d2a2db54f7778e580d30acca67b5a62). The following historical GitHub Actions runs completed successfully:

| Evidence | Status |
| --- | --- |
| [CI run 45977142220](https://github.com/loktoto/MonitorHub/actions/runs/45977142220) | fmt + clippy, Ubuntu x64/ARM64 and Windows tests passed |
| [Windows build 45977142237](https://github.com/loktoto/MonitorHub/actions/runs/45977142237) | x64 and ARM64 artifacts published |
| [macOS build 45977142323](https://github.com/loktoto/MonitorHub/actions/runs/45977142323) | Intel and Apple silicon artifacts published |

[Existing screenshots](https://github.com/loktoto/MonitorHub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final) · [V2 PR and its reported verification](https://github.com/loktoto/MonitorHub/pull/10).

This is historical CI evidence, not a fresh physical-device test. Build success does not prove every sensor, driver, UI action or stress workload on every device. No tagged release exists as of 2026-12-02. CI binaries expire on 2027-02-25. Open PRs (including the draft MVP) are not shipped.

## Current source, CI and physical-device evidence

Snapshot: **2026-12-05 18:00 HKT**. These are separate claims; recheck the chosen revision before use.

| Evidence | Result | Boundaries |
| --- | --- | --- |
| Default source, [`e2def33`](https://github.com/loktoto/MonitorHub/commit/e2def33628ef379f54e1d6033f806ad75009181d) | Format check passed; locked builds stopped on E0282 on Debian x64 and on a physical Intel Mac. | Regression tests could not run. No product screenshot or fresh sensor verification on this revision. |
| [Fix PR #46](https://github.com/loktoto/MonitorHub/pull/46), `ab9febd` | [Linux and Windows tests](https://github.com/loktoto/MonitorHub/actions/runs/47503627807), [macOS Intel and Apple silicon build jobs](https://github.com/loktoto/MonitorHub/actions/runs/47503627783), and [six preview package checks](https://github.com/loktoto/MonitorHub/actions/runs/47503627864) passed in CI. | Not a published build or a new physical-device result. |
| Binary downloads | Check [Releases](https://github.com/loktoto/MonitorHub/releases) for tagged packages or the exact [Preview packages run](https://github.com/loktoto/MonitorHub/actions/workflows/release-preview.yml) for expiring artifacts. | Match OS and CPU architecture; use the checksum and signing status supplied with that exact package. Access to this private repo is required. |

Missing hardware checks are **not verified**. A passing build on a runner is not evidence for fan, power or temperature readings on a specific device.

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

The cross-platform probing PR #23 and the original Carbon branch had a Linux compile failure because the DRM graphics inventory omitted required fields. The integrated Carbon source includes the corrective commit [ccbdff1](https://github.com/loktoto/MonitorHub/commit/ccbdff1873c620ce28121a0ce2187a6e28e64649).
