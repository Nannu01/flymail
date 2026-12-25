// Checks an update package as the app will: with the public key in tauri.conf.json.
//   node scripts/verify-update.mjs path/to/package   (its signature is package.sig)
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

const file = process.argv[2];
const config = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
/** The base64 line of a minisign file: algorithm (2 bytes), key id (8), then the data. */
const parse = (encoded) => {
  const bytes = Buffer.from(
    Buffer.from(encoded, "base64").toString("utf8").split("\n")[1],
    "base64",
  );
  return { id: bytes.subarray(2, 10), data: bytes.subarray(10) };
};
const key = parse(config.plugins.updater.pubkey);
const signature = parse(readFileSync(`${file}.sig`, "utf8"));
const publicKey = createPublicKey({
  // An Ed25519 key in the format OpenSSL reads.
  key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.data]),
  format: "der",
  type: "spki",
});
const digest = createHash("blake2b512").update(readFileSync(file)).digest();
if (!key.id.equals(signature.id) || !verify(null, digest, publicKey, signature.data)) {
  console.error("✗ la firma dell'aggiornamento non è valida per la chiave dell'app");
  process.exit(1);
}
