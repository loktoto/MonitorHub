# Release engineering

## Release gate

1. Integrate reviewed application changes into the intended release branch. Resolve conflicts without discarding existing manuals. Verify the exact source SHA and version.
2. Run locked builds, unit tests, format and Clippy. Cover Windows x64/ARM64, macOS Intel/Apple silicon, and Linux x64/ARM64. Record job URLs and failures.
3. On real supported hardware, verify UI navigation, monitoring, missing sensors, bounded CPU/RAM/GPU checks, cancellation, scratch-file cleanup and report redaction. Record platform and hardware limitations.
4. Package each architecture separately with license and documentation. Produce SHA-256 checksums; identify unsigned/unnotarized packages explicitly. Do not claim signing or an installer if only a portable binary exists.
5. Create a **draft prerelease** with a versioned tag pointing to the exact tested commit. Attach packages and checksums. Review filenames, architecture, extraction and startup before publication. Never overwrite published version assets silently.
6. Publish only after approval. Confirm public download without GitHub login and update the README; retain previous versions. Stable release requires a separate readiness review.

## Verify a downloaded package

Compare the SHA-256 digest with the corresponding release checksum. On Windows use PowerShell `Get-FileHash -Algorithm SHA256 <file>`; on macOS use `shasum -a 256 <file>`; on Linux use `sha256sum <file>`. A checksum alone does not prove publisher identity. Obtain it from the official repository. Do not bypass OS protection for an untrusted binary.

## Current state

The public [v1.2.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.2.0) release contains all six native portable archives, a standalone Windows x64 executable (`monitor-hub-windows-x64.exe`, byte-identical to the binary inside the Windows x64 ZIP — download and double-click, no extraction), [SHA256SUMS.txt](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/SHA256SUMS.txt) and [release-manifest.json](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/release-manifest.json). Packages are unsigned and unnotarized. The earlier v1.1.1 release also shipped all six native portable archives and the standalone Windows x64 executable; the historical v1.0.1 release contains six native portable archives; v1.0.0 was Windows x64 only and used `SHA256SUMS-windows-x64.txt`. The v1.1.0 tag was created but never published and has been removed; its changes shipped in v1.1.1. Check the actual assets rather than assuming every target is attached. CI artifacts expire; use [Releases](https://github.com/loktoto/MonitorHub/releases) for published downloads. See [testing evidence](TESTING.md).

References: [GitHub releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases), [GitHub CLI release creation](https://cli.github.com/manual/gh_release_create), [GitHub release integrity](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity).

## Automated release and preview packaging

The [Production release workflow](../.github/workflows/release.yml) runs on matching `vX.Y.Z` tags (and manual `workflow_dispatch` on `main`). It builds and tests all six targets, verifies the bundle against `Cargo.toml` and `origin/main` via `scripts/package-preview.py --release-tag`, writes `release-manifest.json` and `SHA256SUMS.txt`, and publishes the GitHub release.

The [Preview packages workflow](../.github/workflows/release-preview.yml) runs on pushes to `main`, relevant pull requests and manual dispatches. Download `verified-preview-bundle` from the Actions run once all six native jobs and bundle verification pass. It contains the six portable archives, `preview-manifest.json` with the tested commit, Cargo version, target names and per-archive digests, and `SHA256SUMS.txt` covering the archives and manifest. The archive names include the OS and architecture.

A maintainer can manually run the workflow on `main` to prepare an unpublished draft prerelease. Use a tag such as `v1.0.0-preview.1` whose base version matches `Cargo.toml`. The workflow verifies the copied bundle before creating the draft and refuses to reuse a tag pointing at a different commit. At publication, confirm the tag resolves to the manifest commit and review the draft and the [real-device evidence](TESTING.md).
