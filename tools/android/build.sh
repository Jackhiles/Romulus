#!/usr/bin/env bash
# Build the signed Android APK: Romulus-android.apk (+ .sha256) in the repository root.
#
# Needs: the Android SDK (ANDROID_HOME) with an NDK (NDK_HOME, or the newest under
# $ANDROID_HOME/ndk), Java 17+, Rust, Node, and `npm ci` done in ui/. GitHub's Ubuntu
# runners have all of these.
#
# Signing: set ANDROID_KEYSTORE (base64 of a .jks), ANDROID_KEYSTORE_PASS and
# ANDROID_KEY_ALIAS to sign with the release key. Android only installs an update over an
# existing install when both are signed with the same key, so releases must always use
# it. Without them a throwaway key is made (fine for testing, not for releases), or, with
# RELEASE=1, the build fails. tools/android/make-key.sh makes the key and sets the secrets.
#
# src-tauri/gen/android is generated here every time (`tauri android init`); everything
# Romulus adds to the Android app lives in src-tauri/plugins/android-host.
set -euo pipefail
cd "$(dirname "$0")/../.."

if [ -n "${RELEASE:-}" ] && [ -z "${ANDROID_KEYSTORE:-}" ]; then
  echo "::error::No ANDROID_KEYSTORE secret, so this APK could not update an installed Romulus. Run tools/android/make-key.sh once."
  exit 1
fi

# Gradle builds the Rust library by running `node tauri android android-studio-script`
# in src-tauri (what `android init` records), so a `tauri` script there loads the CLI
# from ui/. Removed again when the build ends.
echo "require('../ui/node_modules/@tauri-apps/cli/tauri.js')" > src-tauri/tauri
trap 'rm -f src-tauri/tauri' EXIT
tauri() { (cd src-tauri && node tauri "$@"); }
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
if [ -z "${NDK_HOME:-}" ]; then
  NDK_HOME="${ANDROID_NDK_LATEST_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}"
  export NDK_HOME
fi
echo "SDK: $ANDROID_HOME, NDK: $NDK_HOME"

rustup target add aarch64-linux-android

rm -rf src-tauri/gen/android
tauri android init --ci --skip-targets-install

# The app icon in every Android density (`tauri icon` writes them under android/).
icons=$(mktemp -d)
tauri icon icons/icon.png --output "$icons"
if [ -d "$icons/android" ]; then
  cp -r "$icons"/android/* src-tauri/gen/android/app/src/main/res/
else
  echo "::warning::tauri icon wrote no Android icons; the APK keeps Tauri's default icon"
fi
rm -rf "$icons"

# The UI is built here: the CLI runs beforeBuildCommand from the wrong folder when
# started in src-tauri.
npm --prefix ui run build
tauri android build --ci --apk --target aarch64 --config '{"build":{"beforeBuildCommand":""}}'

unsigned=$(find src-tauri/gen/android/app/build/outputs/apk -name '*release*.apk' | head -1)
[ -n "$unsigned" ] || { echo "no release APK was built"; exit 1; }
echo "built $unsigned"

tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
work=$(mktemp -d)
if [ -n "${ANDROID_KEYSTORE:-}" ]; then
  echo "$ANDROID_KEYSTORE" | base64 -d > "$work/release.jks"
  pass="${ANDROID_KEYSTORE_PASS:?set ANDROID_KEYSTORE_PASS}"
  alias="${ANDROID_KEY_ALIAS:?set ANDROID_KEY_ALIAS}"
else
  echo "::warning::No ANDROID_KEYSTORE secret: signing with a throwaway key. Installs of this APK can't be updated by a later one."
  pass=throwaway
  alias=romulus
  keytool -genkeypair -keystore "$work/release.jks" -storepass "$pass" -keypass "$pass" \
    -alias "$alias" -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Romulus test" >/dev/null
fi

"$tools/zipalign" -f -p 4 "$unsigned" "$work/aligned.apk"
"$tools/apksigner" sign --ks "$work/release.jks" --ks-pass "pass:$pass" --key-pass "pass:$pass" \
  --ks-key-alias "$alias" --out Romulus-android.apk "$work/aligned.apk"
"$tools/apksigner" verify --print-certs Romulus-android.apk | head -3
rm -rf "$work"
sha256sum Romulus-android.apk > Romulus-android.apk.sha256
ls -l Romulus-android.apk
