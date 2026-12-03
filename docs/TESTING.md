# Testing and release status

Use the [CI runs](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/workflows/ci.yml) and [native package runs](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/workflows/release-preview.yml) for the exact source revision under review. The tested V2 baseline below is historical.

Baseline: [V2 commit 2e0561494d2a2db54f7778e580d30acca67b5a62](https://github.com/loktoto/All-in-one-monitor-testing-hub/commit/2e0561494d2a2db54f7778e580d30acca67b5a62). The following historical GitHub Actions runs completed successfully:

| Evidence | Status |
| --- | --- |
| [CI run 45977142220](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142220) | fmt + clippy, Ubuntu x64/ARM64 and Windows tests passed |
| [Windows build 45977142237](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142237) | x64 and ARM64 artifacts published |
| [macOS build 45977142323](https://github.com/loktoto/All-in-one-monitor-testing-hub/actions/runs/45977142323) | Intel and Apple silicon artifacts published |

[Existing screenshots](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final) · [V2 PR and its reported verification](https://github.com/loktoto/All-in-one-monitor-testing-hub/pull/10).

This is historical CI evidence, not a fresh physical-device test. Build success does not prove every sensor, driver, UI action or stress workload on every device. No tagged release exists as of 2026-12-02. CI binaries expire on 2027-02-25. Open PRs (including the draft MVP) are not shipped.

Release gate: review pending PRs; run format/lint/tests, build for supported architectures, supervise manual GUI and hardware checks, verify stop/cleanup/redaction, publish versioned packages and checksums, document signing status and limitations. Do not mark untested combinations as passing.

## Follow-up audit (2026-12-02)

The cross-platform probing PR #23 and the original Carbon branch had a Linux compile failure because the DRM graphics inventory omitted required fields. The integrated Carbon source includes the corrective commit [ccbdff1](https://github.com/loktoto/All-in-one-monitor-testing-hub/commit/ccbdff1873c620ce28121a0ce2187a6e28e64649).
