"""Check the metadata that ships in the unsigned app before packaging it."""

import plistlib
import re
import sys
from pathlib import Path

root = Path(__file__).resolve().parent
project = (root / "project.yml").read_text(encoding="utf-8")
template = plistlib.loads((root / "FastDeskMobile/Info.plist").read_bytes())
bundle = plistlib.loads((Path(sys.argv[1]) / "Info.plist").read_bytes())

# Check resolved values too. All keys can be present even with XcodeGen defaults.
for key, setting in [
    ("CFBundleShortVersionString", "MARKETING_VERSION"),
    ("CFBundleVersion", "CURRENT_PROJECT_VERSION"),
]:
    match = re.search(rf'^\s*{setting}:\s*"([^"]+)"', project, re.MULTILINE)
    if not match or bundle.get(key) != match.group(1):
        sys.exit(f"{key} is {bundle.get(key)!r}, expected {setting} from project.yml")

missing = template.keys() - bundle.keys()
if missing:
    sys.exit(f"Built app is missing Info.plist keys {sorted(missing)}")

for key in (
    "NSMicrophoneUsageDescription",
    "NSSpeechRecognitionUsageDescription",
    "NSCameraUsageDescription",
    "NSLocalNetworkUsageDescription",
    "NSPhotoLibraryUsageDescription",
    "NSBonjourServices",
    "CFBundleURLTypes",
):
    if not bundle.get(key) or bundle[key] != template.get(key):
        sys.exit(f"Built app has a missing or unexpected {key}")
