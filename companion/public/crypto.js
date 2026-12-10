const subtle = globalThis.crypto.subtle;
const ECDH = { name: "ECDH", namedCurve: "P-256" };
const INFO = new TextEncoder().encode("pokeidle-companion/1");

export function b64uEncode(bytes) {
  const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let bin = "";
  for (let i = 0; i < u8.length; i += 0x8000) bin += String.fromCharCode(...u8.subarray(i, i + 0x8000));
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function b64uDecode(texto) {
  if (typeof texto !== "string" || !/^[A-Za-z0-9_-]*$/.test(texto)) throw new TypeError("b64u inválido");
  const b64 = texto.replace(/-/g, "+").replace(/_/g, "/");
  const bin = atob(b64 + "=".repeat((4 - (b64.length % 4)) % 4));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function aleatorio(n = 16) {
  return b64uEncode(globalThis.crypto.getRandomValues(new Uint8Array(n)));
}

function bytes(valor) {
  return typeof valor === "string" ? b64uDecode(valor) : new Uint8Array(valor);
}

export async function gerarChaves(extraivel = false) {
  return subtle.generateKey(ECDH, extraivel, ["deriveBits"]);
}

export async function exportarPublica(key) {
  return b64uEncode(await subtle.exportKey("raw", key));
}

export async function importarPublica(b64u) {
  const raw = b64uDecode(b64u);
  if (raw.length !== 65 || raw[0] !== 0x04) throw new TypeError("chave pública P-256 inválida");
  return subtle.importKey("raw", raw, ECDH, true, []);
}

export async function prova(segredoB64u, pubRawBytes) {
  const chave = await subtle.importKey("raw", b64uDecode(segredoB64u), { name: "HMAC", hash: "SHA-256" }, false, [
    "sign",
  ]);
  return b64uEncode(await subtle.sign("HMAC", chave, bytes(pubRawBytes)));
}

export async function derivarSessao({ privada, pubDeck, sala, nDeck, nCelular }) {
  const pub = typeof pubDeck === "string" ? await importarPublica(pubDeck) : pubDeck;
  const segredo = await subtle.deriveBits({ name: "ECDH", public: pub }, privada, 256);
  const ikm = await subtle.importKey("raw", segredo, "HKDF", false, ["deriveKey"]);
  const nd = bytes(nDeck);
  const nc = bytes(nCelular);
  const info = new Uint8Array(INFO.length + nd.length + nc.length);
  info.set(INFO, 0);
  info.set(nd, INFO.length);
  info.set(nc, INFO.length + nd.length);
  return subtle.deriveKey(
    { name: "HKDF", hash: "SHA-256", salt: bytes(sala), info },
    ikm,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
}

export async function cifrar(key, objeto, aad) {
  const iv = globalThis.crypto.getRandomValues(new Uint8Array(12));
  const texto = new TextEncoder().encode(JSON.stringify(objeto));
  const ct = new Uint8Array(
    await subtle.encrypt({ name: "AES-GCM", iv, additionalData: new TextEncoder().encode(aad) }, key, texto),
  );
  const out = new Uint8Array(12 + ct.length);
  out.set(iv, 0);
  out.set(ct, 12);
  return b64uEncode(out);
}

export async function decifrar(key, c, aad) {
  const raw = b64uDecode(c);
  if (raw.length < 12 + 16) throw new TypeError("cifra curta demais");
  const texto = await subtle.decrypt(
    { name: "AES-GCM", iv: raw.subarray(0, 12), additionalData: new TextEncoder().encode(aad) },
    key,
    raw.subarray(12),
  );
  return JSON.parse(new TextDecoder().decode(texto));
}
