#!/usr/bin/env bash
# Builds, signs and checks the Android app here (docs/ANDROID.md).
#   scripts/release-android.sh       leaves the package in src-tauri/target/release-android
# `scripts/release-mac.sh --push` runs it and uploads the result with that of the Mac.
# The keys are those of scripts/create-signing-keys.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
keys="$HOME/.flymail-signing"
version="$(node -p 'require("./src-tauri/tauri.conf.json").version')"

fail() { echo "✗ $*" >&2; exit 1; }
step() { echo "→ $*"; }

for f in android.keystore android.keystore.password updater.key updater.key.password; do
  [ -s "$keys/$f" ] || fail "manca $keys/$f"
done
# shellcheck source=scripts/android-env.sh
source scripts/android-env.sh
tools="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)"

step "Compilo Flymail $version per Android"
pnpm install --frozen-lockfile --silent
export FLYMAIL_ANDROID_KEYSTORE="$keys/android.keystore"
FLYMAIL_ANDROID_KEYSTORE_PASSWORD="$(cat "$keys/android.keystore.password")"
export FLYMAIL_ANDROID_KEYSTORE_PASSWORD
built="$root/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk"
rm -f "$built"
pnpm tauri android build --apk --target aarch64 -- --locked
[ -s "$built" ] || fail "il pacchetto non c'è"

step "Controllo il pacchetto"
"$tools/apksigner" verify --min-sdk-version 29 "$built" || fail "la firma non è valida"
signer="$("$tools/apksigner" verify --print-certs "$built" | sed -n 's/.*SHA-256 digest: //p' | head -1)"
expected="$("$JAVA_HOME/bin/keytool" -exportcert -keystore "$FLYMAIL_ANDROID_KEYSTORE" -alias flymail \
  -storepass:env FLYMAIL_ANDROID_KEYSTORE_PASSWORD 2> /dev/null | shasum -a 256 | cut -d' ' -f1)"
[ "$signer" = "$expected" ] || fail "firmato con un'altra chiave"
badging="$("$tools/aapt2" dump badging "$built")"
grep -q "package: name='dev.flymail.android' .*versionName='$version'" <<< "$badging" || fail "versione inattesa"
grep -q "application-debuggable" <<< "$badging" && fail "è una versione di prova"
"$tools/zipalign" -c -P 16 4 "$built" || fail "non allineato alle pagine da 16 KB"

step "Firmo l'aggiornamento"
out="$root/src-tauri/target/release-android/v$version"
mkdir -p "$out"
package="$out/Flymail_${version}_android.apk"
rm -f "$package" "$package.sig"
cp "$built" "$package"
TAURI_SIGNING_PRIVATE_KEY_PATH="$keys/updater.key" \
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$keys/updater.key.password")" \
  pnpm --silent tauri signer sign "$package" > /dev/null
node scripts/verify-update.mjs "$package"
ls -lh "$out" | awk 'NR > 1 { print "  " $5, $9 }'
echo "✓ Pronta in ${out#"$root"/}"
