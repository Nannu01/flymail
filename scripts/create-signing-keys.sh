#!/usr/bin/env bash
# Creates the three signing identities used by release builds (docs/SECURITY.md §7):
#   1. the minisign key that signs update packages (the app only installs what it verifies);
#   2. a code-signing certificate for macOS, so the keychain keeps trusting the app after
#      every update;
#   3. the key of the Android app: Android accepts an update only from who signed the first.
# Everything goes to ~/.flymail-signing (mode 700). Passwords are random and never printed.
# Existing keys are never overwritten: losing the update key means users must reinstall.
set -euo pipefail
umask 077

DIR="${FLYMAIL_SIGNING_DIR:-$HOME/.flymail-signing}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OPENSSL=/usr/bin/openssl
mkdir -p "$DIR"
chmod 700 "$DIR"

if [[ -f "$DIR/updater.key" ]]; then
  echo "• Chiave degli aggiornamenti già presente: non la tocco."
else
  pass="$($OPENSSL rand -base64 32 | tr -d '\n')"
  printf '%s' "$pass" > "$DIR/updater.key.password"
  (cd "$ROOT" && pnpm -s tauri signer generate --ci -p "$pass" -w "$DIR/updater.key" > /dev/null)
  unset pass
  echo "• Creata la chiave degli aggiornamenti."
fi

if [[ -f "$DIR/macos-signing.p12" ]]; then
  echo "• Certificato di firma macOS già presente: non lo tocco."
else
  cat > "$DIR/codesign.cnf" <<'EOF'
[req]
distinguished_name = dn
prompt = no
[dn]
CN = Flymail Code Signing
[codesign]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF
  $OPENSSL req -x509 -newkey rsa:2048 -nodes -days 3650 \
    -config "$DIR/codesign.cnf" -extensions codesign \
    -keyout "$DIR/macos-signing.key.pem" -out "$DIR/macos-signing.cert.pem" 2> /dev/null
  P12_PASSWORD="$($OPENSSL rand -base64 24 | tr -d '\n')"
  export P12_PASSWORD
  $OPENSSL pkcs12 -export -name "Flymail Code Signing" \
    -inkey "$DIR/macos-signing.key.pem" -in "$DIR/macos-signing.cert.pem" \
    -out "$DIR/macos-signing.p12" -passout env:P12_PASSWORD
  printf '%s' "$P12_PASSWORD" > "$DIR/macos-signing.p12.password"
  unset P12_PASSWORD
  base64 -i "$DIR/macos-signing.p12" | tr -d '\n' > "$DIR/macos-signing.p12.base64"
  rm -f "$DIR/macos-signing.key.pem" "$DIR/codesign.cnf"
  echo "• Creato il certificato di firma macOS \"Flymail Code Signing\" (valido 10 anni)."
fi

# Any Java will do: that of Android Studio is there if the app can be built.
KEYTOOL="${FLYMAIL_JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}/bin/keytool"
if [[ -f "$DIR/android.keystore" ]]; then
  echo "• Chiave dell'app Android già presente: non la tocco."
elif [[ -x "$KEYTOOL" ]]; then
  ANDROID_PASSWORD="$($OPENSSL rand -base64 32 | tr -d '\n')"
  export ANDROID_PASSWORD
  "$KEYTOOL" -genkeypair -storetype PKCS12 -keystore "$DIR/android.keystore" -alias flymail \
    -keyalg RSA -keysize 4096 -validity 18250 -dname "CN=Flymail" \
    -storepass:env ANDROID_PASSWORD > /dev/null 2>&1
  printf '%s' "$ANDROID_PASSWORD" > "$DIR/android.keystore.password"
  unset ANDROID_PASSWORD
  echo "• Creata la chiave dell'app Android (valida 50 anni)."
else
  echo "• Senza Android Studio non creo la chiave dell'app Android."
fi

chmod 600 "$DIR"/*
cat <<EOF

Chiave pubblica degli aggiornamenti (va in src-tauri/tauri.conf.json → plugins.updater.pubkey):
$(cat "$DIR/updater.key.pub")

Segreti da creare su GitHub (repo → Settings → Secrets and variables → Actions):
  TAURI_SIGNING_PRIVATE_KEY           contenuto di $DIR/updater.key
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD  contenuto di $DIR/updater.key.password
  MACOS_CERTIFICATE                   contenuto di $DIR/macos-signing.p12.base64
  MACOS_CERTIFICATE_PASSWORD          contenuto di $DIR/macos-signing.p12.password

Conserva una copia della cartella $DIR anche nel tuo gestore di password:
senza la chiave degli aggiornamenti le versioni installate non accettano più aggiornamenti,
e senza android.keystore il telefono non accetta più nuove versioni dell'app.
EOF
