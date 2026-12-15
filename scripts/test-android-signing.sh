#!/usr/bin/env bash
# Use one temporary identity for all input APKs. Never reads release credentials.
set -euo pipefail
umask 077
if [[ $# -lt 2 || ! -d "$1" ]]; then
  echo 'Usage: test-android-signing.sh OUTPUT-DIR UNSIGNED.apk [NEXT-UNSIGNED.apk ...]' >&2
  exit 2
fi
out=$1
shift
scratch=$(mktemp -d)
trap 'rm -f "$scratch/test.p12" "$scratch/test.der" "$scratch/rejected.apk"; rmdir "$scratch"' EXIT
export ANDROID_KEY_ALIAS=upgrade-test
ANDROID_KEYSTORE_PASSWORD=$(openssl rand -hex 24)
export ANDROID_KEYSTORE_PASSWORD
export ANDROID_KEY_PASSWORD="$ANDROID_KEYSTORE_PASSWORD"
keytool -genkeypair -alias "$ANDROID_KEY_ALIAS" -keyalg RSA -keysize 2048 -validity 2 \
  -keystore "$scratch/test.p12" -storetype PKCS12 -storepass:env ANDROID_KEYSTORE_PASSWORD \
  -dname 'CN=FastDesk disposable upgrade check'
ANDROID_KEYSTORE_BASE64=$(base64 < "$scratch/test.p12" | tr -d '\r\n')
keytool -exportcert -alias "$ANDROID_KEY_ALIAS" -file "$scratch/test.der" \
  -keystore "$scratch/test.p12" -storepass:env ANDROID_KEYSTORE_PASSWORD
ANDROID_RELEASE_CERT_SHA256=$(sha256sum "$scratch/test.der" | cut -d' ' -f1)
export ANDROID_KEYSTORE_BASE64 ANDROID_RELEASE_CERT_SHA256
script="$(dirname "$0")/sign-android-apk.sh"
index=0
for apk in "$@"; do
  index=$((index+1))
  bash "$script" "$apk" "$out/test-signed-$index.apk"
done
if ANDROID_RELEASE_CERT_SHA256=$(printf '%064d' 0) bash "$script" "$1" "$scratch/rejected.apk"; then
  echo 'Signing should fail for a different expected certificate' >&2
  exit 1
fi
[[ ! -e "$scratch/rejected.apk" ]]
echo 'Mismatched certificate correctly rejected.'
