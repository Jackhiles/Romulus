#!/usr/bin/env bash
# Make the Android release key, once, and store it as the repository secrets the release
# workflow signs with (see build.sh). Needs openssl, and gh signed in to GitHub.
#
# The key stays in ~/.config/romulus-android-key (or $1). Back that folder up somewhere
# private: if it and the secrets are lost, no installed copy can ever be updated again.
# An existing key is reused, never replaced; run this again to set the secrets again.
set -euo pipefail
cd "$(dirname "$0")/../.."

dir="${1:-$HOME/.config/romulus-android-key}"
key="$dir/release.jks"
pass="$dir/password"
umask 077
mkdir -p "$dir"

if [ -e "$key" ] && [ -s "$pass" ]; then
  echo "Using the key already in $dir"
elif [ -e "$key" ] || [ -e "$pass" ]; then
  echo "$dir holds only half of a key; not touching it" >&2
  exit 1
else
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  openssl rand -hex 24 > "$work/password"
  openssl req -x509 -newkey rsa:4096 -sha256 -days 10000 -nodes -subj "/CN=Romulus" \
    -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
  # PKCS #12, which Java reads as a keystore.
  openssl pkcs12 -export -name romulus -inkey "$work/key.pem" -in "$work/cert.pem" \
    -passout "file:$work/password" -out "$work/release.jks"
  cp "$work/password" "$pass"
  cp "$work/release.jks" "$key"
  echo "Made a new key in $dir"
fi

base64 -w0 "$key" | gh secret set ANDROID_KEYSTORE
tr -d '\n' < "$pass" | gh secret set ANDROID_KEYSTORE_PASS
printf romulus | gh secret set ANDROID_KEY_ALIAS

echo "The secrets are set. Back up $dir somewhere private."
