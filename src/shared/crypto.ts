import { createCipheriv, createDecipheriv, createHash, createPrivateKey, createPublicKey, diffieHellman, generateKeyPairSync, hkdfSync, randomBytes } from "node:crypto";

export const sha256 = (data: Buffer | string) => createHash("sha256").update(data).digest("hex");
export const randomToken = () => randomBytes(24).toString("base64url");

export function newKeyPair() {
  const { publicKey, privateKey } = generateKeyPairSync("x25519");
  return {
    publicKey: publicKey.export({ type: "spki", format: "der" }).toString("base64"),
    privateKey: privateKey.export({ type: "pkcs8", format: "der" }).toString("base64"),
  };
}

const importPublic = (b64: string) => createPublicKey({ key: Buffer.from(b64, "base64"), type: "spki", format: "der" });
const importPrivate = (b64: string) => createPrivateKey({ key: Buffer.from(b64, "base64"), type: "pkcs8", format: "der" });

function deriveKey(secret: Buffer, ephemeral: string, recipient: string) {
  return Buffer.from(hkdfSync("sha256", secret, Buffer.from(ephemeral + recipient), "counterpart-secret-v1", 32));
}

/** Encrypts for one teammate. The hub only ever stores the result. `label` ties it to a secret's name. */
export function seal(text: string, recipient: string, label: string): string {
  const eph = newKeyPair();
  const key = deriveKey(diffieHellman({ privateKey: importPrivate(eph.privateKey), publicKey: importPublic(recipient) }), eph.publicKey, recipient);
  const iv = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", key, iv).setAAD(Buffer.from(label));
  const body = Buffer.concat([cipher.update(text, "utf8"), cipher.final()]);
  return JSON.stringify({ e: eph.publicKey, iv: iv.toString("base64"), t: cipher.getAuthTag().toString("base64"), b: body.toString("base64") });
}

export function unseal(sealed: string, publicKey: string, privateKey: string, label: string): string {
  const { e, iv, t, b } = JSON.parse(sealed);
  const key = deriveKey(diffieHellman({ privateKey: importPrivate(privateKey), publicKey: importPublic(e) }), e, publicKey);
  const d = createDecipheriv("aes-256-gcm", key, Buffer.from(iv, "base64"), { authTagLength: 16 }).setAAD(Buffer.from(label)).setAuthTag(Buffer.from(t, "base64"));
  return Buffer.concat([d.update(Buffer.from(b, "base64")), d.final()]).toString("utf8");
}

/** The fingerprint of a server's certificate, for telling it apart from an impostor. */
export const certFingerprint = (raw: Buffer) => createHash("sha256").update(raw).digest("hex");
