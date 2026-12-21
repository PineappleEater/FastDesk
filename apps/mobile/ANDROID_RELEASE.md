# Android release signing and upgrades

## Upgrading an installed app

In FastDesk, tap the up arrow on either the pairing screen or the device list.
When a newer stable release is available, choose **Download update**. The app
downloads the official universal APK to its private cache. You can cancel while
it downloads. The app checks the byte count and SHA-256 from the release
manifest, then checks the APK package name, signing certificate, version name
and increasing version code against the installed app. The installer receives
temporary read access to the verified file.

On the first update, allow installs from FastDesk if prompted, return to
FastDesk and confirm the update in the system installer. If the download
finishes in the background, tap **Install** on return. The independent preview
app has a separate package name and keeps its own pairings.

Use an APK from a trusted FastDesk release. Android can update the existing installation when the package name and signing identity match and the version code is compatible. A debug build from another runner may have a different certificate even if the filename is unchanged.

If Android reports a signature conflict, first confirm that you can recover your workspace from a trusted desktop or your saved pairing information. Uninstalling clears the phone's local app data. Install the verified new APK and pair again. Do not post pairing links, passphrases or keystores in bug reports.

## Release configuration

The [release workflow](../../.github/workflows/release.yml) keeps the existing debug-signed artifact until the maintainer pins a certificate. Before the first signed release, store a durable keystore and its passwords in a backed-up secret store. Configure four GitHub Actions secrets on the repository.

| Secret | Value |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Base64-encoded contents of the release keystore |
| `ANDROID_KEYSTORE_PASSWORD` | Password to open the keystore |
| `ANDROID_KEY_ALIAS` | Private key alias |
| `ANDROID_KEY_PASSWORD` | Password for the selected key |

Set the repository **variable** `ANDROID_RELEASE_CERT_SHA256` to the public certificate's SHA-256 fingerprint from `keytool -list -v -keystore <path> -alias <alias>`. Hex with or without colons is accepted. Keep this variable set after rollout. With a pin configured, missing credentials, an invalid signature or a different signer fail the job. Only the signing step receives the keystore. Increment `versionCode` for each upgrade and verify the published APK with `apksigner verify --verbose --print-certs`.

The [v0.3.13 run](https://github.com/PineappleEater/FastDesk/actions/runs/49140340052) assembled Android Debug and skipped TestFlight upload and macOS notarization because the corresponding Apple credentials were incomplete. Those optional steps have separate configuration. Inspect the individual step logs when checking a new release.

## Disposable upgrade check

Build the [Android native libraries](README.md#3-android-android) first. From the repository root, use a Bash environment with JDK 17, Gradle 8.10.2, Android SDK Build Tools, OpenSSL and GNU coreutils. Connect a single test device and confirm that `adb shell pm path com.fastdesk.mobile.upgradetest` reports no existing package. Stop if it already exists.

```bash
set -eu
out=$(mktemp -d)
for code in 1 2; do
  gradle -p apps/mobile/android -PfastdeskUpgradeTestCode="$code" assembleRelease
  cp apps/mobile/android/app/build/outputs/apk/release/app-release-unsigned.apk "$out/$code.apk"
done
bash scripts/test-android-signing.sh "$out" "$out/1.apk" "$out/2.apk"
adb install "$out/test-signed-1.apk"
adb shell dumpsys package com.fastdesk.mobile.upgradetest | grep -E 'versionCode=|firstInstallTime='
adb install -r "$out/test-signed-2.apk"
adb shell dumpsys package com.fastdesk.mobile.upgradetest | grep -E 'versionCode=|firstInstallTime='
adb uninstall com.fastdesk.mobile.upgradetest
```

Expect the same certificate fingerprint twice, a rejected incorrect fingerprint, version code 1 followed by 2, and an unchanged first installation time. The script deletes the temporary key on exit. Test packages use a separate application ID. Never distribute them as an update.
