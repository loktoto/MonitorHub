from pathlib import Path
from runpy import run_path
import tempfile
import unittest


binary_platform = run_path(str(Path(__file__).with_name("package-preview.py")))["binary_platform"]


class BinaryPlatformTest(unittest.TestCase):
    def test_six_native_platform_headers(self):
        cases = [
            ("windows-x64", b"MZ" + bytes(58) + b"\x40\0\0\0PE\0\0\x64\x86"),
            ("windows-arm64", b"MZ" + bytes(58) + b"\x40\0\0\0PE\0\0\x64\xaa"),
            ("linux-x64", b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\0"),
            ("linux-arm64", b"\x7fELF\x02\x01" + bytes(12) + b"\xb7\0"),
            ("macos-x64", b"\xcf\xfa\xed\xfe\x07\0\0\x01"),
            ("macos-arm64", b"\xcf\xfa\xed\xfe\x0c\0\0\x01"),
        ]
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "hardware-hub"
            for platform, header in cases:
                with self.subTest(platform=platform):
                    path.write_bytes(header)
                    self.assertEqual(binary_platform(path), platform)
            for invalid in (b"MZ", b"\x7fELF\x02\x01" + bytes(14), b"not a binary"):
                path.write_bytes(invalid)
                self.assertIsNone(binary_platform(path))
