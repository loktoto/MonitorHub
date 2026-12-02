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

def main():
    if len(sys.argv) != 2 or sys.argv[1] not in PLATFORMS:
        raise SystemExit("Specify a supported platform")
    platform = sys.argv[1]
    windows = platform.startswith("windows-")
    name = "hardware-hub.exe" if windows else "hardware-hub"
    binary = Path("target/release") / name
    files = {name: binary, "LICENSE": Path("LICENSE"),
             "README.md": Path("README.md")}
    for path in files.values():
        if not path.is_file() or path.stat().st_size == 0:
            raise SystemExit(f"Missing input: {path}")
    if not windows:
        binary.chmod(binary.stat().st_mode | 0o111)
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
                archive.add(path, arcname=member, recursive=False)
        with tarfile.open(output, "r:gz") as archive:
            assert set(archive.getnames()) == set(files)
            assert archive.getmember(name).mode & 0o111
            for member, path in files.items():
                with archive.extractfile(member) as source:
                    assert source.read() == path.read_bytes()
    print(f"{output}: {hashlib.sha256(output.read_bytes()).hexdigest()}")

if __name__ == "__main__":
    main()
