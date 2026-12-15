#!/usr/bin/env bash
# Sign an AGP-aligned unsigned APK. Only publish after checking the pinned signer.
set -euo pipefail
umask 077
if [[ $# != 2 || ! -f "$1" || -e "$2" ]]; then
  echo 'Usage: sign-android-apk.sh INPUT-UNSIGNED.apk NEW-OUTPUT.apk' >&2
  exit 2
fi
: "${ANDROID_HOME:?Android SDK required}"
: "${ANDROID_KEYSTORE_BASE64:?Missing Android keystore}"
: "${ANDROID_KEYSTORE_PASSWORD:?Missing keystore password}"
: "${ANDROID_KEY_ALIAS:?Missing signing alias}"
: "${ANDROID_KEY_PASSWORD:?Missing key password}"
: "${ANDROID_RELEASE_CERT_SHA256:?Missing expected signing certificate digest}"
expected=$(printf '%s' "$ANDROID_RELEASE_CERT_SHA256" | tr -d ':' | tr 'A-F' 'a-f')
[[ "$expected" =~ ^[a-f0-9]{64}$ ]] || { echo 'Invalid signing certificate digest' >&2; exit 1; }
signer=$(find "$ANDROID_HOME/build-tools" -name apksigner.jar -path '*/lib/apksigner.jar' | sort -V | tail -n 1)
[[ -f "$signer" ]] || { echo 'Install Android SDK Build Tools first' >&2; exit 1; }
scratch=$(mktemp -d)
trap 'rm -f "$scratch/keystore" "$scratch/signed.apk"; rmdir "$scratch"' EXIT
printf '%s' "$ANDROID_KEYSTORE_BASE64" | base64 --decode > "$scratch/keystore"
unset ANDROID_KEYSTORE_BASE64
java -jar "$signer" sign --ks "$scratch/keystore" --ks-key-alias "$ANDROID_KEY_ALIAS" \
  --ks-pass env:ANDROID_KEYSTORE_PASSWORD --key-pass env:ANDROID_KEY_PASSWORD \
  --v4-signing-enabled false --out "$scratch/signed.apk" "$1"
unset ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_PASSWORD
report=$(java -jar "$signer" verify --print-certs-pem "$scratch/signed.apk")
# Build Tools can qualify signer labels with SDK ranges. Hash the certificate
# bytes and require a single identity even if several schemes report it.
certificate=$(awk '
  /-----BEGIN CERTIFICATE-----/ { collecting=1; encoded=""; next }
  /-----END CERTIFICATE-----/ { if (collecting) print encoded; collecting=0; next }
  collecting { gsub(/[[:space:]]/, ""); encoded=encoded $0 }
' <<< "$report" | sort -u)
if [[ -z "$certificate" || "$certificate" == *$'\n'* ]]; then
  echo 'Expected exactly one distinct APK signing certificate' >&2
  exit 1
fi
actual=$(printf '%s' "$certificate" | base64 --decode | sha256sum | cut -d' ' -f1)
if [[ "$actual" != "$expected" ]]; then
  echo 'APK signer does not match ANDROID_RELEASE_CERT_SHA256' >&2
  exit 1
fi
printf 'Verified Android release certificate SHA-256 %s\n' "$actual"
cp "$scratch/signed.apk" "$2"
