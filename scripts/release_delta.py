#!/usr/bin/env python3
"""Measure Git binary deltas and exercise verified local full-package fallback."""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory


ARTIFACT = "artifact"


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def git(work, *arguments, **options):
    return subprocess.run(
        ["git", "-c", "core.autocrlf=false", *arguments], cwd=work,
        stderr=subprocess.PIPE, check=False, **options,
    )


def check_output(output, *inputs):
    if any(output.resolve() == source.resolve() for source in inputs):
        raise ValueError("use a separate output path to preserve the input files")


def create(base, target, patch):
    check_output(patch, base, target)
    with TemporaryDirectory(dir=patch.parent) as temp:
        work = Path(temp)
        before = work / "old" / ARTIFACT
        after = work / "new" / ARTIFACT
        for source, copy in ((base, before), (target, after)):
            copy.parent.mkdir()
            shutil.copyfile(source, copy)
        candidate = work / "delta.patch"
        with candidate.open("wb") as output:
            result = git(
                work, "diff", "--no-index", "--binary", "--full-index", "--no-color",
                "--no-renames", "--no-ext-diff", "--no-textconv", "--default-prefix",
                "--", f"old/{ARTIFACT}", f"new/{ARTIFACT}", stdout=output,
            )
        if result.returncode not in (0, 1) or result.stderr:
            raise ValueError(f"git diff failed: {result.stderr.decode(errors='replace').strip()}")
        size = after.stat().st_size
        patch_size = candidate.stat().st_size
        report = {
            "base_sha256": sha256(before),
            "target_sha256": sha256(after),
            "target_bytes": size,
            "patch_bytes": patch_size,
            "smaller": 0 < patch_size < size,
        }
        os.replace(candidate, patch)
    return report


def matches(path, expected_sha, expected_size):
    return path.stat().st_size == expected_size and sha256(path) == expected_sha


def try_patch(work, base, patch, base_sha, target_sha, target_size):
    artifact = work / ARTIFACT
    try:
        patch_size = patch.stat().st_size
        if not 0 < patch_size < target_size:
            return "patch_not_smaller" if patch_size else "empty_patch"
        shutil.copyfile(base, artifact)
        if sha256(artifact) != base_sha:
            return "base_sha256_mismatch"
        result = git(work, "init", "--quiet", "--object-format=sha1", stdout=subprocess.DEVNULL)
        if result.returncode:
            return "git_init_failed"
        result = git(
            work, "apply", "--binary", "--whitespace=nowarn", "-p2", f"--include={ARTIFACT}",
            "--", patch.resolve(), stdout=subprocess.DEVNULL,
        )
        if result.returncode:
            return "patch_rejected"
        if not matches(artifact, target_sha, target_size):
            return "reconstruction_mismatch"
    except OSError:
        return "delta_input_unavailable"
    return None


def restore(base, patch, full, output, base_sha, target_sha, target_size):
    check_output(output, base, patch, full)
    with TemporaryDirectory(dir=output.parent) as temp:
        work = Path(temp)
        reason = try_patch(work, base, patch, base_sha, target_sha, target_size)
        artifact = work / ARTIFACT
        if reason:
            artifact = work / "full"
            shutil.copyfile(full, artifact)
            if not matches(artifact, target_sha, target_size):
                raise ValueError("full package failed size or SHA-256 verification")
        os.replace(artifact, output)
    return {"source": "full" if reason else "delta", "reason": reason, "target_sha256": target_sha}


def digest_arg(value):
    if not re.fullmatch(r"[0-9a-fA-F]{64}", value):
        raise argparse.ArgumentTypeError("expected a SHA-256 hex digest")
    return value.lower()


def size_arg(value):
    size = int(value)
    if size < 0:
        raise argparse.ArgumentTypeError("expected a nonnegative package size")
    return size


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    make = commands.add_parser("create", help="build a patch and print size and hash measurements")
    for name in ("base", "target", "patch"):
        make.add_argument(name, type=Path)
    apply = commands.add_parser("restore", help="rebuild from a patch or verify a local full package")
    for name in ("base", "patch", "full", "output"):
        apply.add_argument(name, type=Path)
    apply.add_argument("--base-sha256", dest="base_sha", type=digest_arg, required=True)
    apply.add_argument("--target-sha256", dest="target_sha", type=digest_arg, required=True)
    apply.add_argument("--target-size", type=size_arg, required=True)
    args = vars(parser.parse_args())
    command = args.pop("command")
    try:
        report = create(**args) if command == "create" else restore(**args)
    except (OSError, ValueError) as exc:
        print(f"{command}: {exc}", file=sys.stderr)
        return 1
    print(json.dumps(report))
    return 0


if __name__ == "__main__":
    sys.exit(main())
