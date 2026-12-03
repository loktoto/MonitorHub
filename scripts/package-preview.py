"""Package a native preview binary, with license, and check archive contents."""
from pathlib import Path
import hashlib
import sys
import tarfile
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


def binary_platform(path):
    with path.open("rb") as source:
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


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in PLATFORMS:
        raise SystemExit("Specify a supported platform")
    platform = sys.argv[1]
    windows = platform.startswith("windows-")
    name = "hardware-hub.exe" if windows else "hardware-hub"
    binary = Path("target/release") / name
    documentation = [
        Path("LICENSE"),
        Path("assets/inter/OFL.txt"),
        Path("README.md"),
        Path("README.zh-Hant.md"),
        Path("README.zh-Hans.md"),
        Path("CODE_OF_CONDUCT.md"),
        Path("CONTRIBUTING.md"),
        Path("SECURITY.md"),
        Path(".github/workflows/release-preview.yml"),
        Path("docs/README.md"),
        Path("docs/COMPATIBILITY.md"),
        Path("docs/DEVELOPMENT.md"),
        Path("docs/RELEASING.md"),
        Path("docs/ROADMAP.md"),
        Path("docs/SCREENSHOTS.md"),
        Path("docs/TESTING.md"),
        Path("docs/USER_GUIDE.md"),
        Path("docs/support/README.md"),
        Path("docs/support/binance-pay.svg"),
        *(Path(f"docs/i18n/{language}.md") for language in ("de", "es", "fr", "ja", "ko", "pt-BR")),
    ]
    files = {name: binary, **{path.as_posix(): path for path in documentation}}
    for path in files.values():
        if not path.is_file() or path.stat().st_size == 0:
            raise SystemExit(f"Missing input: {path}")
    detected = binary_platform(binary)
    if detected != platform:
        raise SystemExit(f"Expected {platform} binary, found {detected or 'unrecognized format'}")
    dist = Path("dist")
    dist.mkdir(exist_ok=True)
    output = dist / f"hardware-hub-{platform}{'.zip' if windows else '.tar.gz'}"
    if windows:
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for member, path in files.items():
                archive.write(path, member)
        with zipfile.ZipFile(output) as archive:
            assert set(archive.namelist()) == set(files)
            assert archive.testzip() is None
            for member, path in files.items():
                assert archive.read(member) == path.read_bytes()
    else:
        with tarfile.open(output, "w:gz") as archive:
            for member, path in files.items():
                info = archive.gettarinfo(path, arcname=member)
                if member == name:
                    info.mode |= 0o111
                with path.open("rb") as source:
                    archive.addfile(info, source)
        with tarfile.open(output, "r:gz") as archive:
            assert set(archive.getnames()) == set(files)
            assert archive.getmember(name).mode & 0o111
            for member, path in files.items():
                with archive.extractfile(member) as source:
                    assert source.read() == path.read_bytes()
    print(f"{output}: {hashlib.sha256(output.read_bytes()).hexdigest()}")

if __name__ == "__main__":
    main()
