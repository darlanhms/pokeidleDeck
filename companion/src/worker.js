import { DurableObject } from "cloudflare:workers";

const SALA_RE = /^[A-Za-z0-9_-]{22}$/;
const MAX_CELULARES = 8;
const MAX_BYTES = 64 * 1024;
const ID_CHARS = "abcdefghijklmnopqrstuvwxyz0123456789";

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const m = url.pathname.match(/^\/relay\/([^/]+)$/);
    if (!m) return env.ASSETS.fetch(request);

    const sala = m[1];
    const role = url.searchParams.get("role");
    if (!SALA_RE.test(sala)) return new Response("sala inválida", { status: 400 });
    if (role !== "deck" && role !== "phone") return new Response("role inválido", { status: 400 });
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return new Response("esperado websocket", { status: 426, headers: { Upgrade: "websocket" } });
    }
    return env.SALA.get(env.SALA.idFromName(sala)).fetch(request);
  },
};

function novoId() {
  const bytes = crypto.getRandomValues(new Uint8Array(8));
  let id = "";
  for (const b of bytes) id += ID_CHARS[b % ID_CHARS.length];
  return id;
}

function enviar(ws, obj) {
  enviarTexto(ws, JSON.stringify(obj));
}

function enviarTexto(ws, texto) {
  try {
    ws.send(texto);
  } catch {}
}

function fechar(ws, code, motivo) {
  try {
    ws.close(code, motivo);
  } catch {}
}

export class Sala extends DurableObject {
  async fetch(request) {
    const role = new URL(request.url).searchParams.get("role");
    const { 0: cliente, 1: servidor } = new WebSocketPair();

    if (role === "deck") {
      for (const antigo of this.vivos("deck")) {
        antigo.serializeAttachment({ role: "deck", substituido: true });
        fechar(antigo, 4001, "outro deck conectou");
      }
      this.ctx.acceptWebSocket(servidor, ["deck"]);
      servidor.serializeAttachment({ role: "deck" });
      for (const cel of this.vivos("phone")) {
        const { id } = cel.deserializeAttachment();
        enviar(servidor, { from: id, ev: "join" });
        enviar(cel, { ev: "deck-on" });
      }
    } else {
      const celulares = this.vivos("phone");
      if (celulares.length >= MAX_CELULARES) return new Response("sala cheia", { status: 429 });
      const usados = new Set(celulares.map((w) => w.deserializeAttachment().id));
      let id;
      do id = novoId();
      while (usados.has(id));
      this.ctx.acceptWebSocket(servidor, ["phone"]);
      servidor.serializeAttachment({ role: "phone", id });
      const deck = this.deckAtivo();
      enviar(servidor, { ev: deck ? "deck-on" : "deck-off" });
      if (deck) enviar(deck, { from: id, ev: "join" });
    }

    return new Response(null, { status: 101, webSocket: cliente });
  }

  // getWebSockets() ainda devolve sockets que estão fechando; o attachment marca quem já saiu.
  vivos(tag) {
    return this.ctx.getWebSockets(tag).filter((w) => {
      const info = w.deserializeAttachment();
      return info && !info.saiu && !info.substituido;
    });
  }

  deckAtivo() {
    return this.vivos("deck")[0] ?? null;
  }

  celular(id) {
    return this.vivos("phone").find((w) => w.deserializeAttachment().id === id) ?? null;
  }

  async webSocketMessage(ws, mensagem) {
    if (typeof mensagem !== "string") return fechar(ws, 1003, "só texto");
    if (mensagem.length > MAX_BYTES || new TextEncoder().encode(mensagem).length > MAX_BYTES) {
      return fechar(ws, 1009, "mensagem grande demais");
    }
    let quadro;
    try {
      quadro = JSON.parse(mensagem);
    } catch {
      return fechar(ws, 1007, "JSON inválido");
    }
    if (quadro === null || typeof quadro !== "object" || Array.isArray(quadro)) {
      return fechar(ws, 1007, "esperado objeto JSON");
    }

    const info = ws.deserializeAttachment();
    if (info.role === "deck") {
      if (info.substituido || !("d" in quadro)) return;
      const saida = JSON.stringify({ d: quadro.d });
      if (quadro.to === "*") {
        for (const cel of this.vivos("phone")) enviarTexto(cel, saida);
      } else if (typeof quadro.to === "string") {
        const cel = this.celular(quadro.to);
        if (cel) enviarTexto(cel, saida);
      }
    } else {
      const deck = this.deckAtivo();
      if (deck) enviar(deck, { from: info.id, d: quadro });
    }
  }

  async webSocketClose(ws, code, motivo) {
    this.saiu(ws);
    fechar(ws, code === 1005 || code === 1006 ? 1000 : code, motivo);
  }

  async webSocketError(ws) {
    this.saiu(ws);
  }

  saiu(ws) {
    const info = ws.deserializeAttachment();
    if (!info || info.saiu) return;
    ws.serializeAttachment({ ...info, saiu: true });
    if (info.role === "deck") {
      if (info.substituido || this.deckAtivo()) return;
      for (const cel of this.vivos("phone")) enviar(cel, { ev: "deck-off" });
    } else {
      const deck = this.deckAtivo();
      if (deck) enviar(deck, { from: info.id, ev: "leave" });
    }
  }
}
