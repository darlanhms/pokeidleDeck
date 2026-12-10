import { test } from "node:test";
import assert from "node:assert/strict";
import nodeCrypto from "node:crypto";
import {
  b64uEncode,
  b64uDecode,
  aleatorio,
  gerarChaves,
  exportarPublica,
  importarPublica,
  prova,
  derivarSessao,
  cifrar,
  decifrar,
} from "../public/crypto.js";

test("b64u ida e volta, sem padding", () => {
  for (const n of [0, 1, 2, 3, 16, 32, 65, 100000]) {
    const b = nodeCrypto.randomBytes(n);
    const t = b64uEncode(b);
    assert.ok(!/[=+/]/.test(t));
    assert.equal(t, b.toString("base64url"));
    assert.deepEqual(Buffer.from(b64uDecode(t)), b);
  }
  assert.equal(aleatorio(16).length, 22);
  assert.throws(() => b64uDecode("a+b="));
});

test("chave pública exporta 65 bytes não comprimidos e volta", async () => {
  const par = await gerarChaves();
  const pub = await exportarPublica(par.publicKey);
  const raw = b64uDecode(pub);
  assert.equal(raw.length, 65);
  assert.equal(raw[0], 0x04);
  assert.equal(await exportarPublica(await importarPublica(pub)), pub);
  await assert.rejects(importarPublica(b64uEncode(raw.subarray(0, 33))));
});

test("prova é HMAC-SHA256(p, pub do celular)", async () => {
  const p = aleatorio(16);
  const pub = b64uDecode(await exportarPublica((await gerarChaves()).publicKey));
  const esperado = nodeCrypto.createHmac("sha256", b64uDecode(p)).update(pub).digest("base64url");
  assert.equal(await prova(p, pub), esperado);
});

test("deck e celular derivam a mesma sessão e trocam mensagens", async () => {
  const deck = await gerarChaves();
  const cel = await gerarChaves();
  const sala = aleatorio(16);
  const nDeck = aleatorio(16);
  const nCelular = aleatorio(16);
  const kCel = await derivarSessao({
    privada: cel.privateKey,
    pubDeck: await exportarPublica(deck.publicKey),
    sala,
    nDeck,
    nCelular,
  });
  const kDeck = await derivarSessao({ privada: deck.privateKey, pubDeck: cel.publicKey, sala, nDeck, nCelular });

  const msg = { t: "estado", seq: 1, contas: [{ nome: "Conta ção", ouro: 123 }] };
  const c = await cifrar(kDeck, msg, "d2p");
  assert.deepEqual(await decifrar(kCel, c, "d2p"), msg);
  await assert.rejects(decifrar(kCel, c, "p2d"));

  const kOutra = await derivarSessao({ privada: deck.privateKey, pubDeck: cel.publicKey, sala, nDeck: aleatorio(16), nCelular });
  await assert.rejects(decifrar(kOutra, c, "d2p"));
});

test("formato bate com uma implementação independente (node:crypto)", async () => {
  const deckEcdh = nodeCrypto.createECDH("prime256v1");
  deckEcdh.generateKeys();
  const cel = await gerarChaves();
  const celPub = b64uDecode(await exportarPublica(cel.publicKey));
  const sala = nodeCrypto.randomBytes(16);
  const nDeck = nodeCrypto.randomBytes(16);
  const nCelular = nodeCrypto.randomBytes(16);

  const segredo = deckEcdh.computeSecret(celPub);
  assert.equal(segredo.length, 32);
  const info = Buffer.concat([Buffer.from("pokeidle-companion/1"), nDeck, nCelular]);
  const chave = Buffer.from(nodeCrypto.hkdfSync("sha256", segredo, sala, info, 32));

  const kCel = await derivarSessao({
    privada: cel.privateKey,
    pubDeck: deckEcdh.getPublicKey().toString("base64url"),
    sala: sala.toString("base64url"),
    nDeck: nDeck.toString("base64url"),
    nCelular,
  });

  const iv = nodeCrypto.randomBytes(12);
  const cipher = nodeCrypto.createCipheriv("aes-256-gcm", chave, iv);
  cipher.setAAD(Buffer.from("d2p"));
  const corpo = Buffer.concat([cipher.update(JSON.stringify({ t: "config", seq: 1 })), cipher.final()]);
  const c = Buffer.concat([iv, corpo, cipher.getAuthTag()]).toString("base64url");
  assert.deepEqual(await decifrar(kCel, c, "d2p"), { t: "config", seq: 1 });

  const daPwa = Buffer.from(b64uDecode(await cifrar(kCel, { t: "teste", seq: 7 }, "p2d")));
  const decipher = nodeCrypto.createDecipheriv("aes-256-gcm", chave, daPwa.subarray(0, 12));
  decipher.setAAD(Buffer.from("p2d"));
  decipher.setAuthTag(daPwa.subarray(daPwa.length - 16));
  const aberto = Buffer.concat([decipher.update(daPwa.subarray(12, daPwa.length - 16)), decipher.final()]);
  assert.deepEqual(JSON.parse(aberto), { t: "teste", seq: 7 });
});
