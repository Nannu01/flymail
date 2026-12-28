#!/usr/bin/env bash
# Builds, signs and checks the Mac app (Apple Silicon) here, without waiting for GitHub.
#   scripts/release-mac.sh           only builds, to try the result
#   scripts/release-mac.sh --push    also builds the Android app (release-android.sh), uploads
#                                    both, then pushes main: GitHub builds the Windows
#                                    installer and publishes everything (release.yml)
# The keys are those of scripts/create-signing-keys.sh. They are used in a keychain of their
# own, deleted at the end: the user's one is not read or changed.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
keys="$HOME/.flymail-signing"
target=aarch64-apple-darwin
version="$(node -p 'require("./src-tauri/tauri.conf.json").version')"
tag="v$version"
push=false
[ "${1:-}" = "--push" ] && push=true

fail() { echo "✗ $*" >&2; exit 1; }
step() { echo "→ $*"; }

for f in macos-signing.p12 macos-signing.p12.password macos-signing.cert.pem updater.key updater.key.password updater.key.pub; do
  [ -s "$keys/$f" ] || fail "manca $keys/$f"
done
if $push; then
  scripts/release-notes.sh "$version" > /dev/null || fail "scrivi le novità della $version"
  # What is published must be what is in the history.
  [ "$(git branch --show-current)" = main ] || fail "non sei su main"
  [ -z "$(git status --porcelain --untracked-files=no)" ] || fail "ci sono modifiche non salvate in un commit"
  git fetch --quiet origin main
  git merge-base --is-ancestor origin/main HEAD || fail "origin/main ha commit che qui non ci sono"
  [ -z "$(git ls-remote origin "refs/tags/$tag")" ] || fail "$tag è già pubblicata"
fi

work="$(mktemp -d)"
keychain="$work/signing.keychain-db"
check_service="dev.flymail.release-check-$$"
cleanup() {
  security delete-keychain "$keychain" 2>/dev/null || true
  while security delete-generic-password -s "$check_service" >/dev/null 2>&1; do :; done
  rm -rf "$work"
}
trap cleanup EXIT

step "Compilo Flymail $version"
pnpm install --frozen-lockfile --silent
# Signed below, and the update package is made from the signed app.
pnpm tauri build --target "$target" --bundles app --no-sign \
  --config '{"bundle":{"createUpdaterArtifacts":false}}' -- --locked
app="$root/src-tauri/target/$target/release/bundle/macos/Flymail.app"
[ -d "$app" ] || fail "l'app non c'è"

step "Firmo l'app"
password="$(openssl rand -hex 24)"
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 3600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$keys/macos-signing.p12" -k "$keychain" -f pkcs12 \
  -P "$(cat "$keys/macos-signing.p12.password")" -T /usr/bin/codesign > /dev/null
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" > /dev/null
# codesign looks for identities only in the list of the user's keychains, which is a file in
# the home folder: with another home, the real list stays as it is.
mkdir -p "$work/home/Library/Preferences"
HOME="$work/home" security list-keychains -d user -s "$keychain"
identity="$(openssl x509 -in "$keys/macos-signing.cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
for path in "$app/Contents/MacOS/flymail-mcp" "$app"; do
  HOME="$work/home" codesign --force --options runtime --sign "$identity" --keychain "$keychain" "$path"
done
security delete-keychain "$keychain"

step "Controllo la firma"
codesign --verify --strict --deep "$app"
# D21: with any other requirement macOS would ask for the keychain password after the update.
requirement="$(codesign -d -r - "$app" 2>&1 | grep designated)"
expected="designated => identifier \"dev.flymail.desktop\" and certificate leaf = H\"$(echo "$identity" | tr 'A-F' 'a-f')\""
[ "$requirement" = "$expected" ] || fail "requisito inatteso: $requirement"

step "Avvio l'app con dati vuoti"
FLYMAIL_DATA_DIR="$work/data" FLYMAIL_KEYCHAIN_SERVICE="$check_service" \
  perl -e 'alarm 60; exec @ARGV' "$app/Contents/MacOS/flymail" --smoke-test > "$work/smoke.log" 2>&1 \
  || { tail -20 "$work/smoke.log" >&2; fail "l'app non parte"; }

step "Preparo i pacchetti"
out="$root/src-tauri/target/release-mac/$tag"
mkdir -p "$out"
package="$out/Flymail_aarch64.app.tar.gz"
dmg="$out/Flymail_${version}_aarch64.dmg"
rm -f "$package" "$package.sig" "$dmg"
COPYFILE_DISABLE=1 tar -czf "$package" -C "$(dirname "$app")" Flymail.app
TAURI_SIGNING_PRIVATE_KEY_PATH="$keys/updater.key" \
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$keys/updater.key.password")" \
  pnpm --silent tauri signer sign "$package" > /dev/null
node scripts/verify-update.mjs "$package"
mkdir "$work/dmg"
ditto "$app" "$work/dmg/Flymail.app"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -quiet -volname Flymail -srcfolder "$work/dmg" -format UDZO -ov "$dmg"
hdiutil verify -quiet "$dmg"
ls -lh "$out" | awk 'NR > 1 { print "  " $5, $9 }'

if ! $push; then
  echo "✓ Pronta in ${out#"$root"/}"
  exit 0
fi

scripts/release-android.sh
apk="$root/src-tauri/target/release-android/$tag/Flymail_${version}_android.apk"
[ -s "$apk" ] && [ -s "$apk.sig" ] || fail "manca il pacchetto Android"
# What was built is what is in the history.
[ -z "$(git status --porcelain --untracked-files=no)" ] || fail "la compilazione ha cambiato dei file"

# The files travel with git, which is already signed in, on a reference of their own: it is
# not a branch, nobody downloads it with the project, and release.yml deletes it.
step "Carico i pacchetti per $tag"
tree="$(for f in "$dmg" "$package" "$package.sig" "$apk" "$apk.sig"; do
  printf '100644 blob %s\t%s\n' "$(git hash-object -w "$f")" "$(basename "$f")"
done | git mktree)"
commit="$(git commit-tree "$tree" -m "$(git rev-parse HEAD)")"
git push --force --quiet origin "$commit:refs/release-assets/$tag"
step "Pubblico main"
git push origin main
echo "✓ GitHub compila Windows e pubblica $tag"
