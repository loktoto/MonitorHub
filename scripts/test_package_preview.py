from pathlib import Path
from runpy import run_path
import hashlib
import json
import subprocess
import tempfile
import unittest
from unittest.mock import patch


packager = run_path(str(Path(__file__).with_name("package-preview.py")))
binary_platform = packager["binary_platform"]
PLATFORM_HEADERS = {
    "windows-x64": b"MZ" + bytes(58) + b"\x40\0\0\0PE\0\0\x64\x86",
    "windows-arm64": b"MZ" + bytes(58) + b"\x40\0\0\0PE\0\0\x64\xaa",
    "linux-x64": b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\0",
    "linux-arm64": b"\x7fELF\x02\x01" + bytes(12) + b"\xb7\0",
    "macos-x64": b"\xcf\xfa\xed\xfe\x07\0\0\x01",
    "macos-arm64": b"\xcf\xfa\xed\xfe\x0c\0\0\x01",
}
COMMIT = "1" * 40
OTHER_COMMIT = "2" * 40
TAG = "v1.0.0-preview.2"
TAG_REF = f"refs/tags/{TAG}"


class BinaryPlatformTest(unittest.TestCase):
    def test_six_native_platform_headers(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "monitor-hub"
            for platform, header in PLATFORM_HEADERS.items():
                with self.subTest(platform=platform):
                    path.write_bytes(header)
                    self.assertEqual(binary_platform(path), platform)
            for invalid in (b"MZ", b"\x7fELF\x02\x01" + bytes(14), b"not a binary"):
                path.write_bytes(invalid)
                self.assertIsNone(binary_platform(path))


class PreviewBundleTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.dist = self.root / "dist"
        (self.root / "Cargo.toml").write_text('[package]\nversion = "1.0.0"\n')
        for name in packager["DOCUMENTATION"]:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(f"Documentation for {name}\r\n".encode())
        for name in packager["SCREENSHOTS"]:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"Screenshot bytes\r\n")
        for member, rel in packager["WINDOWS_X64_PAWNIO_FILES"].items():
            path = self.root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(f"PawnIO module {member}\r\n".encode())
        for platform, header in PLATFORM_HEADERS.items():
            binary = self.root / "target/release" / packager["binary_name"](platform)
            binary.parent.mkdir(parents=True, exist_ok=True)
            binary.write_bytes(header)
            with patch("builtins.print"):
                packager["package_native"](platform, self.root)

    def test_portable_zip_contains_latest_gallery_and_navigation(self):
        import zipfile

        archive = self.dist / packager["package_name"]("windows-x64")
        with zipfile.ZipFile(archive) as package:
            names = set(package.namelist())
        for member in (
            "docs/CHOOSING_A_TOOL.md",
            "docs/use/README.md",
            "docs/reference/README.md",
            "docs/development/README.md",
            "docs/project/README.md",
            "docs/images/monitor-hub/v1.0.0/macos-intel/full-overview.png",
        ):
            with self.subTest(member=member):
                self.assertIn(member, names)

    def test_records_and_revalidates_exact_bundle(self):
        for name in packager["DOCUMENTATION"]:
            path = self.root / name
            path.write_bytes(path.read_bytes().replace(b"\r\n", b"\n"))
        packager["verify_bundle"](self.dist, COMMIT, root=self.root)
        manifest = self.dist / packager["MANIFEST"]
        metadata = json.loads(manifest.read_bytes())
        self.assertEqual(metadata["version"], "1.0.0")
        self.assertEqual(metadata["source_commit"], COMMIT)
        self.assertEqual({package["target"] for package in metadata["packages"]}, set(PLATFORM_HEADERS))
        checksums = (self.dist / packager["CHECKSUMS"]).read_text().splitlines()
        expected = {
            f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}"
            for path in self.dist.iterdir() if path.name != packager["CHECKSUMS"]
        }
        self.assertEqual(len(checksums), 7)
        self.assertEqual(set(checksums), expected)
        with patch("subprocess.run", return_value=subprocess.CompletedProcess([], 0, stdout="")):
            packager["verify_bundle"](self.dist, COMMIT, TAG, self.root)

    def test_records_and_revalidates_release_bundle(self):
        for name in packager["DOCUMENTATION"]:
            path = self.root / name
            path.write_bytes(path.read_bytes().replace(b"\r\n", b"\n"))
        packager["verify_bundle"](self.dist, COMMIT, root=self.root, release=True)
        manifest = self.dist / packager["RELEASE_MANIFEST"]
        metadata = json.loads(manifest.read_bytes())
        self.assertEqual(metadata["version"], "1.0.0")
        self.assertEqual(metadata["source_commit"], COMMIT)
        with patch(
            "subprocess.run",
            return_value=subprocess.CompletedProcess([], 0, stdout=f"{COMMIT}\trefs/tags/v1.0.0\n"),
        ):
            packager["verify_bundle"](self.dist, COMMIT, "v1.0.0", self.root, release=True)

    def test_verifies_screenshot_bytes_without_line_ending_conversion(self):
        screenshot = packager["SCREENSHOTS"][0]
        (self.root / screenshot).write_bytes(b"Screenshot bytes\n")
        with self.assertRaisesRegex(ValueError, f"incorrect contents for {screenshot}"):
            packager["verify_bundle"](self.dist, COMMIT, root=self.root)

    def test_rejects_missing_or_extra_packages(self):
        archive = self.dist / packager["package_name"]("windows-x64")
        archive.rename(self.dist / "unexpected.zip")
        with self.assertRaisesRegex(ValueError, "six architecture-specific packages"):
            packager["verify_bundle"](self.dist, COMMIT, root=self.root)

    def test_rejects_mislabeled_architecture(self):
        x64 = self.dist / packager["package_name"]("windows-x64")
        arm64 = self.dist / packager["package_name"]("windows-arm64")
        arm64.write_bytes(x64.read_bytes())
        with self.assertRaisesRegex(ValueError, "expected windows-arm64, found windows-x64"):
            packager["verify_bundle"](self.dist, COMMIT, root=self.root)

    def test_rejects_truncated_gzip_trailer(self):
        archive = self.dist / packager["package_name"]("linux-x64")
        archive.write_bytes(archive.read_bytes()[:-4])
        with self.assertRaises(EOFError):
            packager["verify_bundle"](self.dist, COMMIT, root=self.root)

    def test_rejects_changed_archive_or_source_at_draft_stage(self):
        packager["verify_bundle"](self.dist, COMMIT, root=self.root)
        with self.assertRaisesRegex(ValueError, "manifest or checksums"):
            packager["verify_bundle"](self.dist, OTHER_COMMIT, TAG, self.root)
        archive = self.dist / packager["package_name"]("linux-x64")
        archive.write_bytes(archive.read_bytes() + b"changed")
        with self.assertRaisesRegex(ValueError, "manifest or checksums"):
            packager["verify_bundle"](self.dist, COMMIT, TAG, self.root)


class PreviewTagTest(unittest.TestCase):
    def test_tag_must_match_cargo_version_and_preview_shape(self):
        with patch("subprocess.run") as run:
            for tag in ("v9.9.9-preview.2", "v1.0.0", "v1x0x0-preview.2", "v1.0.0-preview.2\n"):
                with self.subTest(tag=tag), self.assertRaisesRegex(ValueError, "must match"):
                    packager["verify_tag_target"](Path("."), tag, "1.0.0", COMMIT)
            run.assert_not_called()

    def test_release_tag_must_match_exact_cargo_version(self):
        with patch("subprocess.run") as run:
            for tag in ("v1.0.0-preview.1", "v9.9.9", "1.0.0", "v1.0.0\n"):
                with self.subTest(tag=tag), self.assertRaisesRegex(ValueError, "must match"):
                    packager["verify_tag_target"](Path("."), tag, "1.0.0", COMMIT, release=True)
            run.assert_not_called()

    def test_accepts_new_and_matching_lightweight_or_annotated_tag(self):
        for response in ("", f"{COMMIT}\t{TAG_REF}\n", f"{OTHER_COMMIT}\t{TAG_REF}\n{COMMIT}\t{TAG_REF}^{{}}\n"):
            with self.subTest(response=response), patch(
                "subprocess.run", return_value=subprocess.CompletedProcess([], 0, stdout=response)
            ) as run:
                packager["verify_tag_target"](Path("."), TAG, "1.0.0", COMMIT)
                self.assertEqual(run.call_args.args[0], ["git", "ls-remote", "--tags", "origin", TAG_REF, f"{TAG_REF}^{{}}"])
                self.assertTrue(run.call_args.kwargs["check"])

    def test_rejects_conflicting_tag_and_fails_closed_on_network_error(self):
        response = f"{COMMIT}\t{TAG_REF}\n{OTHER_COMMIT}\t{TAG_REF}^{{}}\n"
        with patch("subprocess.run", return_value=subprocess.CompletedProcess([], 0, stdout=response)):
            with self.assertRaisesRegex(ValueError, "does not point to"):
                packager["verify_tag_target"](Path("."), TAG, "1.0.0", COMMIT)
        with patch("subprocess.run", side_effect=subprocess.CalledProcessError(128, ["git", "ls-remote"])):
            with self.assertRaises(subprocess.CalledProcessError):
                packager["verify_tag_target"](Path("."), TAG, "1.0.0", COMMIT)
