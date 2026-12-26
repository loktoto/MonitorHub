# Changelog

## Unreleased

## v1.2.0 — 2026-12-26

- Add 7 more interface languages for 10 total: English, 繁體中文, 简体中文, plus **Español, Français, Deutsch, 日本語, 한국어, Português (Brasil) and Русский** (View → Language or `HH_LOCALE`). Each new language translates all 334 locale keys (navigation, page titles/subtitles, toolbar, Stress Lab, Overview, Thermals, common controls and labels); hardware names and dynamic OS strings stay in their original form or English.
- Load a secondary Hangul font fallback alongside the primary CJK font so Korean UI text renders cleanly on Windows where Microsoft JhengHei lacks Hangul syllables.
- Make disk-related tests deterministic on slow disks (fixes #65): the Storage benchmark UI test waits up to 300 s for the real 16 MiB five-pass run instead of failing at 30 s, and the two 1 MiB disk stress tests use pass-count mode instead of 10 s wall-clock deadlines.

### Fixes and verification added before publication

- Render the Floating monitor (HUD) as a native, always-on-top OpenGL window via egui immediate viewports instead of embedding it in the dashboard (#71, #79). Closing the HUD window closes only the HUD, window resizing and moving work, and quitting with HUD open exits cleanly. Also prevent fast `v` keypresses after `Cmd`/`Ctrl` shortcuts from triggering clipboard paste with stale modifier state (#89).
- Preserve duplicate-labeled rows (volumes, interfaces, memory modules, sensor sources) in JSON system reports and redact volume mount paths in sensor labels/keys in redacted mode (#75, #76).
- Match physical keys for `Ctrl`/`Cmd` + `Shift` + digit page shortcuts so `Shift+1` navigates to Motherboard on real macOS keyboards (#77, #78).
- Match `Motherboard` and `mainboard` keywords in Quick Jump for the Motherboard page (#80, #82).
- Keep `HH_LOCALE`, `HH_COMPACT` and `HH_START_PAGE` environment overrides session-only so they are not written back to `settings.json` on exit (#85, #87).
- Do not clamp saved Stress Lab worker count or memory size to 1 while telemetry is not ready yet (#84, #86).
- Only rewrite the trailing `.json`/`.txt` suffix when switching report format, and reject option-like arguments as `--export-system` file paths (#81, #83).
- Fix Rust 1.101.0 Clippy `unnecessary_lazy_evaluations` lint failures on CI (#73, #74) and add regression and button/panel coverage tests (#88).

## v1.1.1 — 2026-12-21

- Fix GPU compute/VRAM-sweep on Metal/Vulkan backends: split dispatches at the backend workgroup-width limit (a flat 16 MiB dispatch needs 65,536 workgroups, over the typical 65,535 cap) and reject zero-size sweeps like the D3D11 path.
- Seed each wgpu compute chunk by its global word offset and round VRAM sweep chunks down to a power of two, so chunked dispatches compute the same verified sequence and common sweep sizes divide into whole chunks.

## v1.1.0 — 2026-12-16

> Tagged on 2026-12-16 but never published as a GitHub Release; no v1.1.0 binaries were published. Fixes landed after the v1.1.0 tag are not part of v1.1.0 and are included in v1.1.1 above.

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
