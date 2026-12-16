# Release delta exercise

`scripts/release_delta.py` uses Git's binary patch format to compare local packages and reconstruct a target. It requires Python 3.11+ and Git. Run from the repository root with the inputs and outputs in a scratch directory.

```sh
git archive --format=tar --prefix=fastdesk/ --output=/tmp/fastdesk-base.tar v0.3.12
git archive --format=tar --prefix=fastdesk/ --output=/tmp/fastdesk-target.tar v0.3.13
python scripts/release_delta.py create /tmp/fastdesk-base.tar /tmp/fastdesk-target.tar /tmp/fastdesk.patch
python scripts/release_delta.py restore /tmp/fastdesk-base.tar /tmp/fastdesk.patch \
  /tmp/fastdesk-target.tar /tmp/fastdesk-rebuilt.tar \
  --base-sha256 BASE_SHA256 --target-sha256 TARGET_SHA256 --target-size TARGET_BYTES
python -B -m unittest discover -s scripts -p test_release_delta.py -v
```

For this local exercise, use the hashes and size from `create`. For separately sourced packages, get those values from trusted release metadata. `restore` reports `source` as `delta` after a hash-verified reconstruction or `full` after a hash-verified fallback. The fallback includes a reason such as an incorrect baseline, rejected patch or patch that is at least as large as the target. If both paths fail, the command exits nonzero and preserves any previous output.

Git binary patches include forward and reverse data. Compare the entire patch with the exact package bytes for each installer format and version pair before estimating download savings. The exercise operates on local files and has no updater integration.

| Local version pair | Full target | Patch | Percent of full target |
| --- | ---: | ---: | ---: |
| v0.3.12 to v0.3.13 source tar | 10,352,640 B | 2,310,505 B | 22.32% |
| P1 to P2 clipboard arm64-v8a Android debug APK | 97,278,980 B | 25,029,239 B | 25.73% |

Both reconstructions matched the original target SHA-256. A wrong baseline and a corrupt patch each fell back to the full source tar with the same hash. The tests also exercise an oversized patch and a damaged full package.
