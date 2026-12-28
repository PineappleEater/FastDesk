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
    ("CFBundleIdentifier", "PRODUCT_BUNDLE_IDENTIFIER"),
    ("CFBundleShortVersionString", "MARKETING_VERSION"),
    ("CFBundleVersion", "CURRENT_PROJECT_VERSION"),
]:
    match = re.search(rf'^\s*{setting}:\s*"?([^\s"]+)"?', project, re.MULTILINE)
    if not match or bundle.get(key) != match.group(1):
        sys.exit(f"{key} is {bundle.get(key)!r}, expected {setting} from project.yml")

missing = template.keys() - bundle.keys()
if missing:
    sys.exit(f"Built app is missing Info.plist keys {sorted(missing)}")

for key in (
    "NSCameraUsageDescription",
    "NSMicrophoneUsageDescription",
    "NSLocalNetworkUsageDescription",
    "NSPhotoLibraryUsageDescription",
    "NSBonjourServices",
    "CFBundleURLTypes",
):
    if not bundle.get(key) or bundle[key] != template.get(key):
        sys.exit(f"Built app has a missing or unexpected {key}")

if "ITSAppUsesNonExemptEncryption" not in bundle:
    sys.exit("Built app is missing ITSAppUsesNonExemptEncryption")

app_path = Path(sys.argv[1])
if not (app_path / "PrivacyInfo.xcprivacy").is_file():
    sys.exit("Built app is missing PrivacyInfo.xcprivacy")

for locale in ("en.lproj", "zh-Hans.lproj"):
    strings_path = app_path / locale / "InfoPlist.strings"
    if not strings_path.is_file():
        sys.exit(f"Built app is missing {locale}/InfoPlist.strings")
    loc = plistlib.loads(strings_path.read_bytes())
    for key in (
        "NSCameraUsageDescription",
        "NSMicrophoneUsageDescription",
        "NSLocalNetworkUsageDescription",
        "NSPhotoLibraryUsageDescription",
    ):
        if not loc.get(key):
            sys.exit(f"{locale}/InfoPlist.strings is missing {key}")
