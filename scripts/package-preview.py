"""Package native release binaries and verify the six-platform bundle."""
from pathlib import Path
import argparse
import gzip
import hashlib
import json
import re
import stat
import subprocess
import tarfile
import tomllib
import zipfile

PLATFORMS = {
    "windows-x64", "windows-arm64", "macos-x64", "macos-arm64",
    "linux-x64", "linux-arm64",
}

MACHINES = {
    "windows": {0x8664: "x64", 0xAA64: "arm64"},
    "linux": {62: "x64", 183: "arm64"},
    "macos": {0x01000007: "x64", 0x0100000C: "arm64"},
}

DOCUMENTATION = (
    "LICENSE",
    "assets/inter/OFL.txt",
    "README.md",
    "README.zh-Hant.md",
    "README.zh-Hans.md",
    "CODE_OF_CONDUCT.md",
    "CONTRIBUTING.md",
    "CHANGELOG.md",
    "SECURITY.md",
    ".github/workflows/release.yml",
    ".github/workflows/release-preview.yml",
    "docs/README.md",
    "docs/CHOOSING_A_TOOL.md",
    "docs/use/README.md",
    "docs/reference/README.md",
    "docs/development/README.md",
    "docs/project/README.md",
    "assets/pawnio/README.md",
    "docs/COMPATIBILITY.md",
    "docs/DEVELOPMENT.md",
    "docs/RELEASING.md",
    "docs/ROADMAP.md",
    "docs/SCREENSHOTS.md",
    "docs/TESTING.md",
    "docs/USER_GUIDE.md",
    "docs/support/README.md",
    "docs/support/binance-pay.svg",
    *(f"docs/i18n/{language}.md" for language in ("de", "es", "fr", "ja", "ko", "pt-BR", "ru")),
)
SCREENSHOTS = tuple(
    f"docs/images/monitor-hub/{page}.jpg" for page in ("overview", "stability", "thermals")
) + tuple(
    f"docs/images/monitor-hub/v1.0.0/{page}.png"
    for page in ("compact-overview", "full-overview", "full-ram-safe-max")
) + tuple(
    f"docs/images/monitor-hub/v1.0.0/macos-intel/{page}.png"
    for page in ("compact-overview", "full-overview", "stability-idle", "thermal")
)
PACKAGE_FILES = (*DOCUMENTATION, *SCREENSHOTS)
WINDOWS_X64_PAWNIO_FILES = {
    "pawnio/AMDFamily17.bin": "assets/pawnio/AMDFamily17.bin",
    "pawnio/IntelMSR.bin": "assets/pawnio/IntelMSR.bin",
    "pawnio/LpcIO.bin": "assets/pawnio/LpcIO.bin",
    "pawnio/COPYING": "assets/pawnio/COPYING",
    "pawnio/README.md": "assets/pawnio/README.md",
}
WINDOWS_X64_TEXT_EXTRAS = ("pawnio/COPYING", "pawnio/README.md")


def platform_extra_files(platform):
    return WINDOWS_X64_PAWNIO_FILES if platform == "windows-x64" else {}

MANIFEST = "preview-manifest.json"
RELEASE_MANIFEST = "release-manifest.json"
CHECKSUMS = "SHA256SUMS.txt"


def binary_platform(path):
    with path.open("rb") as source:
        return detect_binary_platform(source)


def detect_binary_platform(source):
    header = source.read(64)
    if header.startswith(b"MZ") and len(header) == 64:
        source.seek(int.from_bytes(header[60:64], "little"))
        pe_header = source.read(6)
        if len(pe_header) != 6 or pe_header[:4] != b"PE\0\0":
            return None
        os_name, machine = "windows", int.from_bytes(pe_header[4:6], "little")
    elif len(header) >= 20 and header.startswith(b"\x7fELF\x02\x01"):
        os_name, machine = "linux", int.from_bytes(header[18:20], "little")
    elif len(header) >= 8 and header.startswith(b"\xcf\xfa\xed\xfe"):
        os_name, machine = "macos", int.from_bytes(header[4:8], "little")
    else:
        return None
    arch = MACHINES[os_name].get(machine)
    return f"{os_name}-{arch}" if arch else None


def binary_name(platform):
    return "monitor-hub.exe" if platform.startswith("windows-") else "monitor-hub"


def package_name(platform):
    extension = ".zip" if platform.startswith("windows-") else ".tar.gz"
    return f"monitor-hub-{platform}{extension}"


def file_sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def verify_archive(path, platform, root, expected_binary_sha=None):
    executable = binary_name(platform)
    extras = platform_extra_files(platform)

    def verify_members(names, open_member):
        if executable in names:
            with open_member(executable) as source:
                detected = detect_binary_platform(source)
                if detected != platform:
                    raise ValueError(f"{path.name}: expected {platform}, found {detected}")
        if sorted(names) != sorted((executable, *PACKAGE_FILES, *extras.keys())):
            raise ValueError(f"{path.name}: unexpected archive members")
        for name in names:
            with open_member(name) as source:
                if name == executable:
                    detected = detect_binary_platform(source)
                    if detected != platform:
                        raise ValueError(f"{path.name}: expected {platform}, found {detected}")
                    source.seek(0)
                    digest = hashlib.file_digest(source, "sha256").hexdigest()
                    if expected_binary_sha is not None and digest != expected_binary_sha:
                        raise ValueError(f"{path.name}: packaged binary differs from build")
                else:
                    rel_source = extras.get(name, name)
                    expected = (root / rel_source).read_bytes()
                    actual = source.read()
                    # Windows and Linux checkouts may use different line endings.
                    if name in DOCUMENTATION or name in WINDOWS_X64_TEXT_EXTRAS:
                        expected = expected.replace(b"\r\n", b"\n")
                        actual = actual.replace(b"\r\n", b"\n")
                    if not expected or actual != expected:
                        raise ValueError(f"{path.name}: incorrect contents for {name}")

    if platform.startswith("windows-"):
        with zipfile.ZipFile(path) as archive:
            for member in archive.infolist():
                if member.is_dir() or stat.S_IFMT(member.external_attr >> 16) not in (0, stat.S_IFREG):
                    raise ValueError(f"{path.name}: {member.filename} is not a regular file")
            verify_members(archive.namelist(), archive.open)
    else:
        with gzip.open(path, "rb") as compressed:
            with tarfile.open(fileobj=compressed, mode="r:") as archive:
                members = archive.getmembers()
                for member in members:
                    if not member.isfile():
                        raise ValueError(f"{path.name}: {member.name} is not a regular file")
                verify_members(archive.getnames(), archive.extractfile)
                if not archive.getmember(executable).mode & 0o111:
                    raise ValueError(f"{path.name}: missing executable permissions")
            # Tar readers can stop at the end markers without checking the gzip trailer.
            while compressed.read(1024 * 1024):
                pass


def package_native(platform, root=Path(".")):
    name = binary_name(platform)
    binary = root / "target/release" / name
    files = {
        name: binary,
        **{member: root / member for member in PACKAGE_FILES},
        **{member: root / rel for member, rel in platform_extra_files(platform).items()},
    }
    for path in files.values():
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"Missing input: {path}")
    detected = binary_platform(binary)
    if detected != platform:
        raise ValueError(f"Expected {platform} binary, found {detected or 'unrecognized format'}")
    dist = root / "dist"
    dist.mkdir(exist_ok=True)
    output = dist / package_name(platform)
    if platform.startswith("windows-"):
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for member, path in files.items():
                archive.write(path, member)
    else:
        with tarfile.open(output, "w:gz") as archive:
            for member, path in files.items():
                info = archive.gettarinfo(path, arcname=member)
                if member == name:
                    info.mode |= 0o111
                with path.open("rb") as source:
                    archive.addfile(info, source)
    verify_archive(output, platform, root, file_sha256(binary))
    print(f"{output}: {file_sha256(output)}")


def cargo_version(root):
    with (root / "Cargo.toml").open("rb") as source:
        return tomllib.load(source)["package"]["version"]


def verify_tag_target(root, tag, version, commit, release=False):
    pattern = rf"v{re.escape(version)}" if release else rf"v{re.escape(version)}-preview\.[0-9]+"
    if not re.fullmatch(pattern, tag):
        expected = f"v{version}" if release else f"v{version}-preview.<number>"
        raise ValueError(f"Tag must match {expected}")
    ref = f"refs/tags/{tag}"
    peeled_ref = f"{ref}^{{}}"
    output = subprocess.run(
        ["git", "ls-remote", "--tags", "origin", ref, peeled_ref],
        cwd=root,
        check=True,
        stdout=subprocess.PIPE,
        text=True,
        timeout=30,
    ).stdout
    refs = {}
    for line in output.splitlines():
        sha, name = line.split("\t")
        if name not in (ref, peeled_ref) or name in refs or not re.fullmatch(r"[0-9a-f]{40}", sha):
            raise ValueError(f"Unexpected Git response for tag {tag}")
        refs[name] = sha
    if refs and (ref not in refs or refs.get(peeled_ref, refs[ref]) != commit):
        raise ValueError(f"Tag {tag} already exists and does not point to {commit}")


def verify_bundle(dist, commit, tag=None, root=Path("."), release=False):
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("Expected a full source commit SHA")
    version = cargo_version(root)
    manifest_name = RELEASE_MANIFEST if release else MANIFEST
    names = {package_name(platform) for platform in PLATFORMS}
    if tag is not None:
        names.update((manifest_name, CHECKSUMS))
    if {path.name for path in dist.iterdir()} != names:
        raise ValueError("Expected exactly six architecture-specific packages and requested metadata")

    packages = []
    for platform in sorted(PLATFORMS):
        package = dist / package_name(platform)
        packages.append({"target": platform, "file": package.name, "sha256": file_sha256(package)})
    manifest = json.dumps({"source_commit": commit, "version": version, "packages": packages}, indent=2) + "\n"
    checksums = "".join(f"{package['sha256']}  {package['file']}\n" for package in packages)
    checksums += f"{hashlib.sha256(manifest.encode()).hexdigest()}  {manifest_name}\n"
    if tag is None:
        for platform in sorted(PLATFORMS):
            verify_archive(dist / package_name(platform), platform, root)
        (dist / manifest_name).write_bytes(manifest.encode())
        (dist / CHECKSUMS).write_bytes(checksums.encode())
    else:
        if (dist / manifest_name).read_bytes() != manifest.encode() or (dist / CHECKSUMS).read_bytes() != checksums.encode():
            raise ValueError("Bundle manifest or checksums do not match the packages and source revision")
        # Hashes alone do not prove an archive holds the right binary or
        # files, so inspect contents/headers in tag mode too.
        for platform in sorted(PLATFORMS):
            verify_archive(dist / package_name(platform), platform, root)
        verify_tag_target(root, tag, version, commit, release=release)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", nargs="?", choices=sorted(PLATFORMS))
    parser.add_argument("--verify-bundle", metavar="DIRECTORY", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--draft-tag")
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--release-tag")
    arguments = parser.parse_args()
    if arguments.draft_tag and arguments.release_tag:
        parser.error("use only one of --draft-tag or --release-tag")
    if arguments.platform:
        package_native(arguments.platform)
    elif arguments.verify_bundle and arguments.commit:
        tag = arguments.release_tag or arguments.draft_tag
        release = arguments.release or bool(arguments.release_tag)
        verify_bundle(arguments.verify_bundle, arguments.commit, tag, release=release)
    else:
        parser.error("specify a platform or --verify-bundle and --commit")

if __name__ == "__main__":
    main()
