import json
import random
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from release_delta import create, restore, sha256


@unittest.skipUnless(shutil.which("git"), "Git is required")
class ReleaseDeltaTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        root = Path(self.temp.name)
        self.base = root / "old bundle.zip"
        self.target = root / "new bundle.zip"
        self.patch = root / "bundle.patch"
        self.output = root / "restored.zip"
        self.unavailable = root / "unavailable.zip"
        payload = random.Random(12).randbytes(64 * 1024)
        offset = 12 * 1024
        self.base.write_bytes(payload)
        self.target.write_bytes(payload[:offset] + b"update bits" + payload[offset + 11:])
        self.report = create(self.base, self.target, self.patch)

    def restore(self, full=None):
        return restore(
            self.base, self.patch, full or self.target, self.output,
            self.report["base_sha256"], self.report["target_sha256"], self.report["target_bytes"],
        )

    def assert_fallback(self, reason):
        self.assertEqual(self.restore(), {
            "source": "full", "reason": reason, "target_sha256": sha256(self.target),
        })
        self.assertEqual(self.output.read_bytes(), self.target.read_bytes())

    def test_smaller_patch_reconstructs_without_full_package(self):
        self.assertTrue(self.report["smaller"])
        self.assertLess(self.report["patch_bytes"], self.report["target_bytes"])
        script = Path(__file__).with_name("release_delta.py")
        result = subprocess.run([
            sys.executable, "-B", script, "restore", self.base, self.patch, self.unavailable, self.output,
            "--base-sha256", self.report["base_sha256"], "--target-sha256", self.report["target_sha256"],
            "--target-size", str(self.report["target_bytes"]),
        ], check=True, capture_output=True)
        self.assertEqual(json.loads(result.stdout)["source"], "delta")
        self.assertEqual(self.output.read_bytes(), self.target.read_bytes())

    def test_input_cannot_be_used_as_output(self):
        with self.assertRaisesRegex(ValueError, "separate output"):
            create(self.base, self.target, self.target)
        self.output = self.base
        with self.assertRaisesRegex(ValueError, "separate output"):
            self.restore()
        self.assertEqual(sha256(self.base), self.report["base_sha256"])
        self.assertEqual(sha256(self.target), self.report["target_sha256"])

    def test_wrong_base_falls_back(self):
        self.base.write_bytes(self.target.read_bytes())
        self.assert_fallback("base_sha256_mismatch")

    def test_corrupt_patch_falls_back(self):
        patch = self.patch.read_bytes()
        self.assertIn(b"GIT binary patch", patch)
        self.patch.write_bytes(patch.replace(b"GIT binary patch", b"broken payload!!"))
        self.assert_fallback("patch_rejected")

    def test_valid_patch_that_reconstructs_wrong_target_falls_back(self):
        replacement = self.target.with_name("replacement.zip")
        replacement.write_bytes(self.target.read_bytes()[:-1] + b"?")
        create(self.base, replacement, self.patch)
        self.assert_fallback("reconstruction_mismatch")

    def test_larger_patch_falls_back(self):
        self.target.write_bytes(random.Random(29).randbytes(self.target.stat().st_size))
        self.report = create(self.base, self.target, self.patch)
        self.assertGreaterEqual(self.report["patch_bytes"], self.report["target_bytes"])
        self.assert_fallback("patch_not_smaller")

    def test_corrupt_full_package_preserves_existing_output(self):
        self.patch.unlink()
        self.target.write_bytes(b"unverifiable full package")
        self.output.write_bytes(b"existing output")
        with self.assertRaisesRegex(ValueError, "full package failed"):
            self.restore()
        self.assertEqual(self.output.read_bytes(), b"existing output")


if __name__ == "__main__":
    unittest.main()
