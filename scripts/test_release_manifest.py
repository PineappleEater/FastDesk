import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("release_manifest.py")
OPENSSL = shutil.which(os.environ.get("FASTDESK_OPENSSL", "openssl"))


@unittest.skipUnless(OPENSSL, "OpenSSL 3 is required")
class ReleaseManifestTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.manifest = self.root / "latest.json"
        self.signature = self.root / "latest.json.sig"
        self.private = self.root / "test-private.pem"
        self.public = self.root / "test-public.pem"
        self.generate_pair(self.private, self.public)
        self.asset = self.root / "FastDesk-windows-x86_64.zip"
        payload = b"local sample release bytes"
        self.asset.write_bytes(payload)
        url = "https://github.com/example/FastDesk/releases"
        self.document = {
            "version": "0.3.13",
            "release_url": f"{url}/tag/v0.3.13",
            "notes": "离线验证",
            "published_at": "2026-12-15T00:00:00Z",
            "assets": [{
                "name": self.asset.name,
                "url": f"{url}/download/v0.3.13/{self.asset.name}",
                "size": len(payload),
                "sha256": hashlib.sha256(payload).hexdigest(),
            }],
        }
        self.write_manifest()

    def generate_pair(self, private, public):
        subprocess.run([OPENSSL, "genpkey", "-algorithm", "ED25519", "-out", private], check=True)
        subprocess.run([OPENSSL, "pkey", "-in", private, "-pubout", "-out", public], check=True)

    def write_manifest(self):
        self.manifest.write_bytes(json.dumps(self.document, ensure_ascii=False, indent=2).encode("utf-8"))

    def invoke(self, command, *args):
        return subprocess.run(
            [sys.executable, "-B", SCRIPT, "--openssl", OPENSSL, command, self.manifest, self.signature, *args],
            capture_output=True, check=False,
        )

    def sign(self):
        result = self.invoke("sign", self.private)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        self.assertEqual(self.signature.stat().st_size, 64)

    def assert_rejected(self, message, public=None):
        result = self.invoke("verify", public or self.public, self.root)
        self.assertEqual(result.returncode, 1)
        self.assertIn(message, result.stderr)

    def test_verifies_manifest_and_asset(self):
        self.sign()
        result = self.invoke("verify", self.public, self.root)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        self.assertIn(b"Verified manifest signature and 1 asset(s)", result.stdout)

    def test_manifest_edit_rejected(self):
        self.sign()
        self.manifest.write_bytes(self.manifest.read_bytes() + b"\n")
        self.assert_rejected(b"manifest signature verification failed")

    def test_corrupt_signature_rejected(self):
        self.sign()
        signature = bytearray(self.signature.read_bytes())
        signature[0] ^= 1
        self.signature.write_bytes(signature)
        self.assert_rejected(b"manifest signature verification failed")

    def test_wrong_public_key_rejected(self):
        self.sign()
        other_public = self.root / "other-public.pem"
        self.generate_pair(self.root / "other-private.pem", other_public)
        self.assert_rejected(b"manifest signature verification failed", other_public)

    def test_non_ed25519_key_rejected(self):
        self.sign()
        other_private = self.root / "x25519-private.pem"
        other_public = self.root / "x25519-public.pem"
        subprocess.run([OPENSSL, "genpkey", "-algorithm", "X25519", "-out", other_private], check=True)
        subprocess.run([OPENSSL, "pkey", "-in", other_private, "-pubout", "-out", other_public], check=True)
        self.assert_rejected(b"key must be Ed25519", other_public)

    def test_same_size_replacement_rejected(self):
        self.sign()
        self.asset.write_bytes(b"x" * self.asset.stat().st_size)
        self.assert_rejected(b"asset SHA-256 mismatch")

    def test_truncated_asset_rejected(self):
        self.sign()
        self.asset.write_bytes(self.asset.read_bytes()[:-1])
        self.assert_rejected(b"asset size mismatch")

    def test_duplicate_asset_name_rejected_before_signing(self):
        self.document["assets"].append(self.document["assets"][0])
        self.write_manifest()
        result = self.invoke("sign", self.private)
        self.assertEqual(result.returncode, 1)
        self.assertIn(b"duplicate asset filename", result.stderr)
        self.assertFalse(self.signature.exists())


if __name__ == "__main__":
    unittest.main()
