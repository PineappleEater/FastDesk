#!/usr/bin/env python3
"""Sign FastDesk release manifests and verify local release assets offline."""

import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory


ED25519_PUBLIC_KEY_PREFIX = bytes.fromhex("302a300506032b6570032100")
SIGNATURE_SIZE = 64
MANIFEST_FIELDS = ("version", "release_url", "notes", "published_at")
ASSET_NAME = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9._+-]*")
WINDOWS_DEVICE_NAME = re.compile(r"(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)", re.IGNORECASE)
SHA256 = re.compile(r"[a-fA-F0-9]{64}")


def unique_object(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError(f"duplicate JSON field: {name}")
        result[name] = value
    return result


def asset_entries(manifest_bytes):
    manifest = json.loads(manifest_bytes.decode("utf-8"), object_pairs_hook=unique_object)
    if not isinstance(manifest, dict) or any(
        not isinstance(manifest.get(field), str) for field in MANIFEST_FIELDS
    ):
        raise ValueError("invalid latest.json manifest fields")
    assets = manifest.get("assets")
    if not isinstance(assets, list) or not assets:
        raise ValueError("latest.json must declare at least one asset")
    names = set()
    for asset in assets:
        if not isinstance(asset, dict):
            raise ValueError("invalid manifest asset entry")
        name = asset.get("name")
        size = asset.get("size")
        digest = asset.get("sha256")
        if (
            not isinstance(name, str) or not ASSET_NAME.fullmatch(name)
            or name.endswith(".") or WINDOWS_DEVICE_NAME.match(name)
        ):
            raise ValueError(f"invalid asset filename: {name!r}")
        if name.casefold() in names:
            raise ValueError(f"duplicate asset filename: {name}")
        if (
            type(size) is not int or size < 0
            or not isinstance(digest, str) or not SHA256.fullmatch(digest)
            or not isinstance(asset.get("url"), str)
        ):
            raise ValueError(f"invalid asset size, SHA-256 or URL: {name}")
        names.add(name.casefold())
    return assets


def openssl(executable, *args):
    result = subprocess.run([executable, *args], capture_output=True, check=False)
    if result.returncode:
        detail = (result.stderr or result.stdout).decode(errors="replace").strip()
        raise ValueError(detail or f"OpenSSL failed ({result.returncode})")
    return result.stdout


def public_key_der(executable, key, *, private=False):
    mode = () if private else ("-pubin",)
    der = openssl(executable, "pkey", *mode, "-in", key, "-pubout", "-outform", "DER")
    if not der.startswith(ED25519_PUBLIC_KEY_PREFIX) or len(der) != len(ED25519_PUBLIC_KEY_PREFIX) + 32:
        raise ValueError("key must be Ed25519")
    return der


def verify_signature(executable, snapshot, signature_file, verification_key):
    try:
        openssl(
            executable, "pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER",
            "-inkey", verification_key, "-in", snapshot, "-sigfile", signature_file,
        )
    except ValueError as exc:
        raise ValueError("manifest signature verification failed") from exc


def sign(manifest, signature, private_key, executable):
    manifest_bytes = manifest.read_bytes()
    assets = asset_entries(manifest_bytes)
    der = public_key_der(executable, private_key, private=True)
    with TemporaryDirectory() as temp:
        snapshot = Path(temp) / "latest.json"
        snapshot.write_bytes(manifest_bytes)
        signed = openssl(executable, "pkeyutl", "-sign", "-rawin", "-inkey", private_key, "-in", snapshot)
        if len(signed) != SIGNATURE_SIZE:
            raise ValueError("unexpected Ed25519 signature size")
        verification_key = Path(temp) / "public.der"
        verification_key.write_bytes(der)
        signature_file = Path(temp) / "latest.json.sig"
        signature_file.write_bytes(signed)
        verify_signature(executable, snapshot, signature_file, verification_key)
    with signature.open("xb") as output:
        output.write(signed)
    return len(assets)


def verify(manifest, signature, public_key, assets_dir, executable):
    manifest_bytes = manifest.read_bytes()
    with signature.open("rb") as signature_input:
        signed = signature_input.read(SIGNATURE_SIZE + 1)
    if len(signed) != SIGNATURE_SIZE:
        raise ValueError("Ed25519 signature must be 64 bytes")
    der = public_key_der(executable, public_key)
    with TemporaryDirectory() as temp:
        snapshot = Path(temp) / "latest.json"
        snapshot.write_bytes(manifest_bytes)
        signature_file = Path(temp) / "latest.json.sig"
        signature_file.write_bytes(signed)
        verification_key = Path(temp) / "public.der"
        verification_key.write_bytes(der)
        verify_signature(executable, snapshot, signature_file, verification_key)

    assets = asset_entries(manifest_bytes)
    for asset in assets:
        path = assets_dir / asset["name"]
        if not path.is_file():
            raise ValueError(f"missing asset: {asset['name']}")
        with path.open("rb") as source:
            digest = hashlib.sha256()
            size = 0
            for chunk in iter(lambda: source.read(1024 * 1024), b""):
                size += len(chunk)
                digest.update(chunk)
            if size != asset["size"]:
                raise ValueError(f"asset size mismatch: {asset['name']}")
            if digest.hexdigest() != asset["sha256"].lower():
                raise ValueError(f"asset SHA-256 mismatch: {asset['name']}")
    return len(assets)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--openssl", default="openssl", help="path to OpenSSL 3 executable")
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("sign", "verify"):
        sub = commands.add_parser(command)
        sub.add_argument("manifest", type=Path)
        sub.add_argument("signature", type=Path)
        sub.add_argument("key", type=Path, help=f"Ed25519 {'private' if command == 'sign' else 'public'} key PEM")
        if command == "verify":
            sub.add_argument("assets_dir", type=Path)
    args = parser.parse_args()

    try:
        if args.command == "sign":
            count = sign(args.manifest, args.signature, args.key, args.openssl)
            print(f"Signed manifest containing {count} asset(s)")
        else:
            count = verify(args.manifest, args.signature, args.key, args.assets_dir, args.openssl)
            print(f"Verified manifest signature and {count} asset(s)")
    except (OSError, ValueError) as exc:
        print(f"{args.command}: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
