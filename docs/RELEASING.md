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

No permanent release asset or signing evidence is claimed. Existing CI artifacts expire and require sign-in. [Release page](https://github.com/loktoto/All-in-one-monitor-testing-hub/releases) · [CI evidence](TESTING.md).

References: [GitHub releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases), [GitHub CLI release creation](https://cli.github.com/manual/gh_release_create), [GitHub release integrity](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity).

## Automated preview packaging

The [Preview packages workflow](../.github/workflows/release-preview.yml) builds six native packages and verifies archive contents on PRs touching the packaging or application source. After integration, a maintainer can manually run it on main using a tag such as `v1.0.0-preview.1`. All six packages must pass before the workflow creates an unpublished draft prerelease with SHA-256 checksums. No automatic public publication is configured. Verify the workflow output and real hardware before publishing.
