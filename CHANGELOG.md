# Changelog

## Unreleased

## v1.1.0 — 2026-12-16

- Fix GPU compute/VRAM-sweep on Metal/Vulkan backends: split dispatches at the backend workgroup-width limit (a flat 16 MiB dispatch needs 65,536 workgroups, over the typical 65,535 cap) and reject zero-size sweeps like the D3D11 path.

- Refresh the GitHub presentation: new README with current-build screenshots (Ryzen 7 3700X + RTX 2080 Ti, December 2026), a project logo and a social-preview image.
- Extend Stress Lab with verified workloads: adaptive 3D render readback, full-VRAM sweeps, 16 memory patterns with custom sequences, arbitrary CPU/RAM/GPU/VRAM combinations, multi-GPU runs, scheduled starts, per-core pinning, PNG chart export and HTML certificates.
- Speed up collectors and workloads (native WMI/SetupAPI inventory, AVX2/AVX-512 vector kernels, `opt-level = 3` release profile).
- Merge scheduled safe UI UAT workflows (PR #64).
- Document Monitor Hub’s no-paid-tier Windows CLI report workflow and its tradeoffs next to the alternatives.
- Group navigation for usage, reference, development and release evidence without breaking existing links.
- Include the new navigation pages, real macOS screenshots and separately labeled example renders in portable packages.
- Remove PayMe and FPS from the bundled support instructions; other support options are unchanged.

## v1.0.0

The published baseline includes a [Windows x64 portable package and checksum](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0).
